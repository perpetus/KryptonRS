//! Loads the Linux module and drives it through the exported C table.
#![expect(unsafe_code, reason = "dynamic loader and the C ABI function tables")]

use std::{
    cell::{Cell, RefCell},
    ffi::{CString, c_void},
    io::{self, Write as _},
    mem::size_of,
    os::unix::{ffi::OsStrExt, net::UnixStream},
    ptr,
    time::Instant,
};

use kr_abi_types::{
    KR_CREATE_LINUX_WINDOW, KR_UI_ABI_VERSION, KrBrowser, KrCreateParams, KrLinuxWindow, KrMenu,
    KrMenuItem, KrRect, KrResult, KrResult_KR_OK, KrShellUI, KrStr, KrTab, KrTheme, KrUiCreateFn,
    KrUiShutdownFn, KrWindowState,
};

#[derive(Default)]
pub struct State {
    pub content: Cell<Option<KrRect>>,
    pub generation: Cell<u64>,
    pub pending_commit: Cell<bool>,
    pub keyboard: Cell<u32>,
    pub shell: Cell<Option<KrShellUI>>,
    pub close_requested: Cell<bool>,
    pub detach_on_layout: Cell<bool>,
    pub wake: RefCell<Option<UnixStream>>,
    pub menu: Cell<Option<u32>>,
}

impl State {
    fn wake_host(&self) {
        if let Some(socket) = self.wake.borrow().as_ref() {
            let _written = (&*socket).write(&[1]);
        }
    }
}

pub struct Module {
    library: *mut c_void,
    shutdown: KrUiShutdownFn,
    pub state: Box<State>,
}

impl Module {
    pub fn open(parent: &KrLinuxWindow) -> anyhow::Result<Self> {
        let path = std::env::var_os("KR_PROBE_MODULE")
            .ok_or_else(|| io::Error::other("set KR_PROBE_MODULE to the built libui.so"))?;
        let path = CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: Load the explicitly selected local module. Its symbols are used only while this handle lives.
        let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if library.is_null() {
            return Err(io::Error::other("could not load probe module").into());
        }
        // SAFETY: Both exports have the documented Krypton UI ABI types.
        let (create, shutdown): (KrUiCreateFn, KrUiShutdownFn) = unsafe {
            let create = libc::dlsym(library, c"kr_ui_create".as_ptr());
            let shutdown = libc::dlsym(library, c"kr_ui_shutdown".as_ptr());
            if create.is_null() || shutdown.is_null() {
                libc::dlclose(library);
                return Err(io::Error::other("required module exports are absent").into());
            }
            (std::mem::transmute(create), std::mem::transmute(shutdown))
        };
        let state = Box::<State>::default();
        // SAFETY: The ABI host table contains nullable pointers, integers and callback slots.
        let mut browser: KrBrowser = unsafe { std::mem::zeroed() };
        browser.struct_size = size_of::<KrBrowser>();
        browser.self_ = ptr::from_ref(&*state).cast_mut().cast();
        browser.set_content_bounds = Some(content);
        browser.window_command = Some(window_command);
        browser.request_menu = Some(request_menu);
        browser.menu_closed = Some(menu_closed);
        browser.request_linux_parent_commit = Some(request_commit);
        browser.linux_keyboard_changed = Some(keyboard_changed);
        let theme = KrTheme {
            struct_size: size_of::<KrTheme>(),
            dark: true,
            incognito: false,
            high_contrast: false,
            accent: 0xff649be7,
        };
        let params = KrCreateParams {
            struct_size: size_of::<KrCreateParams>(),
            abi_version: KR_UI_ABI_VERSION,
            parent_window: ptr::from_ref(parent).cast_mut().cast(),
            browser: &browser,
            initial_theme: &theme,
            flags: KR_CREATE_LINUX_WINDOW,
        };
        // SAFETY: The zeroed output is a writable table with nullable pointers.
        let mut table: KrShellUI = unsafe { std::mem::zeroed() };
        table.struct_size = size_of::<KrShellUI>();
        // SAFETY: Borrowed input/output remain live through the call; callback state is boxed for the session.
        let result = unsafe { create.expect("resolved kr_ui_create")(&params, &mut table) };
        if let Err(error) = check(result) {
            // SAFETY: The failed create has no live shell.
            unsafe { libc::dlclose(library) };
            return Err(error);
        }
        state.shell.set(Some(table));
        if let Some(insert) = table.tab_inserted {
            for index in 0..25 {
                let title = format!("Page {}", index + 1);
                let url = "about:blank";
                let tab = KrTab {
                    struct_size: size_of::<KrTab>(),
                    id: index as u64 + 1,
                    space: kr_abi_types::KR_DEFAULT_SPACE as u64,
                    flags: 0,
                    title: KrStr {
                        data: title.as_ptr().cast(),
                        size: title.len(),
                    },
                    url: KrStr {
                        data: url.as_ptr().cast(),
                        size: url.len(),
                    },
                    favicon: 0,
                    folder: 0,
                };
                // SAFETY: Each tab and its strings are borrowed only during insertion.
                unsafe { insert(table.self_, index, &tab) };
            }
        }
        if let Some(activate) = table.set_active_tab {
            // SAFETY: Tab 1 is in the live shell.
            unsafe { activate(table.self_, 1) };
        }
        Ok(Self {
            library,
            shutdown,
            state,
        })
    }

    pub fn parent(&self, parent: Option<&KrLinuxWindow>) -> anyhow::Result<()> {
        let table = self.state.shell.get().expect("live shell");
        let callback = table
            .set_linux_window
            .ok_or_else(|| io::Error::other("set_linux_window is missing"))?;
        let pointer = parent.map_or(ptr::null(), ptr::from_ref);
        // SAFETY: Host-owned parent records and their proxies obey the module lifetime contract.
        let started = Instant::now();
        let result = unsafe { callback(table.self_, pointer) };
        log::info!(
            "ABI {} took {:.3} ms",
            if parent.is_none() { "detach" } else { "bind" },
            started.elapsed().as_secs_f64() * 1000.
        );
        check(result)?;
        self.state
            .generation
            .set(parent.map_or(0, |parent| parent.generation));
        Ok(())
    }

    pub fn layout(&self, window: &KrWindowState) {
        let table = self.state.shell.get().expect("live shell");
        if let Some(layout) = table.set_window_state {
            // SAFETY: The window state and shell are valid during the call.
            let started = Instant::now();
            unsafe { layout(table.self_, window) };
            log::info!(
                "ABI layout took {:.3} ms",
                started.elapsed().as_secs_f64() * 1000.
            );
        }
    }

    pub fn take_keyboard(&self) {
        self.state.keyboard.set(0);
        if let Some(table) = self.state.shell.get()
            && let Some(taken) = table.linux_keyboard_taken
        {
            // SAFETY: A live table on the creating thread; the page has already taken ownership.
            unsafe { taken(table.self_, self.state.generation.get()) };
        }
    }

    pub fn publish_menu(&self, id: u32) {
        let table = self.state.shell.get().expect("live shell");
        let Some(show) = table.show_menu else { return };
        let label = "Probe command";
        // SAFETY: All menu members permit zero, including the optional metadata and strings.
        let mut item: KrMenuItem = unsafe { std::mem::zeroed() };
        item.struct_size = size_of::<KrMenuItem>();
        item.command_id = 1;
        item.type_ = kr_abi_types::KrMenuItemType_KR_MENU_ITEM_COMMAND as u32;
        item.flags = kr_abi_types::KrMenuItemFlags_KR_MENU_ITEM_ENABLED as u32;
        item.submenu = -1;
        item.label = KrStr {
            data: label.as_ptr().cast(),
            size: label.len(),
        };
        let menu = KrMenu {
            struct_size: size_of::<KrMenu>(),
            items: &raw const item,
            count: 1,
            item_size: size_of::<KrMenuItem>(),
        };
        // SAFETY: The menu and its item live through this synchronous call.
        unsafe { show(table.self_, id, &menu, 1, size_of::<KrMenu>()) };
    }
    pub fn shutdown(&mut self) -> anyhow::Result<()> {
        if let Some(table) = self.state.shell.take()
            && let Some(destroy) = table.destroy
        {
            // SAFETY: Called once on the host UI thread while the native display is live.
            let started = Instant::now();
            unsafe { destroy(table.self_) };
            log::info!(
                "ABI destroy took {:.3} ms",
                started.elapsed().as_secs_f64() * 1000.
            );
        }
        if let Some(shutdown) = self.shutdown.take() {
            let started = Instant::now();
            // SAFETY: All shells have been destroyed and the display is still live.
            let result = unsafe { shutdown() };
            log::info!(
                "ABI shutdown returned {result} after {:.3} ms",
                started.elapsed().as_secs_f64() * 1000.
            );
            check(result)?;
        }
        Ok(())
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            log::error!("module shutdown failed: {error}");
        }
        // Keep the library mapped through process exit.
        let _library = self.library;
    }
}

#[derive(Debug)]
pub struct AbiError(pub KrResult);

impl std::fmt::Display for AbiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Krypton UI ABI result {}", self.0)
    }
}

impl std::error::Error for AbiError {}

fn check(result: KrResult) -> anyhow::Result<()> {
    if result == KrResult_KR_OK {
        Ok(())
    } else {
        Err(AbiError(result).into())
    }
}

unsafe extern "C" fn content(data: *mut c_void, bounds: KrRect, _corner_radius: f32) {
    // SAFETY: The browser table points into the live State owned by Module.
    let state = unsafe { &*data.cast::<State>() };
    state.content.set(Some(bounds));
    state.pending_commit.set(true);
    if state.detach_on_layout.replace(false) {
        detach_inside_callback(state);
    }
    state.wake_host();
}

unsafe extern "C" fn request_menu(
    data: *mut c_void,
    request: u32,
    _kind: u32,
    _target: u64,
    _anchor: KrRect,
) {
    // SAFETY: The browser table points into the live State owned by Module.
    let state = unsafe { &*data.cast::<State>() };
    state.menu.set(Some(request));
    state.wake_host();
    log::info!("probe received menu request {request}");
}

unsafe extern "C" fn menu_closed(_data: *mut c_void, request: u32) {
    log::info!("probe menu {request} closed");
}

unsafe extern "C" fn request_commit(data: *mut c_void, generation: u64) {
    // SAFETY: The browser table points into the live State owned by Module.
    let state = unsafe { &*data.cast::<State>() };
    if state.generation.get() == generation {
        state.pending_commit.set(true);
        state.wake_host();
    }
}

unsafe extern "C" fn keyboard_changed(data: *mut c_void, generation: u64, flags: u32) {
    // SAFETY: The browser table points into the live State owned by Module.
    let state = unsafe { &*data.cast::<State>() };
    if state.generation.get() == generation {
        state.keyboard.set(flags);
        log::info!("probe keyboard owner flags {flags}");
    }
}

unsafe extern "C" fn window_command(data: *mut c_void, command: u32) {
    // SAFETY: The browser table points into the live State owned by Module.
    let state = unsafe { &*data.cast::<State>() };
    if command == kr_abi_types::KrWindowCommand_KR_WINDOW_CLOSE as u32 {
        detach_inside_callback(state);
    }
}

fn detach_inside_callback(state: &State) {
    if let Some(table) = state.shell.get()
        && let Some(bind) = table.set_linux_window
    {
        // SAFETY: The ABI explicitly allows NULL here, during the module callback.
        let started = Instant::now();
        let result = unsafe { bind(table.self_, ptr::null()) };
        state.close_requested.set(result == KrResult_KR_OK);
        log::info!("detach from module callback returned {result}");
        log::info!(
            "ABI reentrant detach took {:.3} ms",
            started.elapsed().as_secs_f64() * 1000.
        );
        state.wake_host();
    }
}
