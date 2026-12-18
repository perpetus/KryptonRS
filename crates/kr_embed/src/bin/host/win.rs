//! A Win32 host that owns OLE, the frame and the message loop.

#![expect(
    unsafe_code,
    reason = "the standalone host interacts directly with the Win32 and C ABI"
)]

use std::{
    cell::RefCell, ffi::c_void, io, mem::size_of, os::windows::ffi::OsStrExt as _, path::Path, ptr,
};

use kr_abi_types::{
    KR_CREATE_HOSTED_SHELL, KR_UI_ABI_VERSION, KrBrowser, KrCreateParams, KrRect, KrResult,
    KrResult_KR_OK, KrShellUI, KrUiCreateFn, KrUiIsSupportedFn, KrUiPlatformNameFn, KrUiShutdownFn,
    KrWindowState,
};
use kr_i18n::t;
use windows::{
    Win32::{
        Foundation::{FALSE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{COLOR_WINDOW, GetSysColorBrush},
        System::{
            Com::{APTTYPE, APTTYPE_MAINSTA, APTTYPE_STA, APTTYPEQUALIFIER, CoGetApartmentType},
            LibraryLoader::{
                GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW,
            },
            Ole::{OleInitialize, OleUninitialize},
        },
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetProcessDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            WindowsAndMessaging::{
                CREATESTRUCTW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
                DispatchMessageW, ES_AUTOHSCROLL, GWLP_USERDATA, GetClientRect, GetMessageW,
                GetWindowLongPtrW, MSG, MoveWindow, PostQuitMessage, RegisterClassW, SW_SHOW,
                SetWindowLongPtrW, ShowWindow, TranslateMessage, USER_DEFAULT_SCREEN_DPI,
                WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_NCCREATE, WM_SETFOCUS,
                WM_SIZE, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DISABLED,
                WS_EX_CLIENTEDGE, WS_EX_NOREDIRECTIONBITMAP, WS_OVERLAPPEDWINDOW, WS_TABSTOP,
                WS_VISIBLE,
            },
        },
    },
    core::{PCWSTR, s, w},
};

use super::page::Page;

const FRAME_CLASS: PCWSTR = w!("Krypton.EmbedSpike.Frame");
const PAGE_WIDTH_OFFSET: i32 = 224;
const EDIT_INSET: i32 = 24;
const EDIT_HEIGHT: i32 = 32;
const EDIT_BAND_HEIGHT: i32 = EDIT_HEIGHT + 2 * EDIT_INSET;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Sta;

impl Sta {
    fn enter() -> Result<Self> {
        // SAFETY: This fresh UI thread balances the successful initialization in Drop.
        unsafe { OleInitialize(None) }?;
        Ok(Self)
    }
}

impl Drop for Sta {
    fn drop(&mut self) {
        // SAFETY: The single successful OleInitialize happened on this thread.
        unsafe { OleUninitialize() };
    }
}

fn apartment(phase: &str) -> Result<()> {
    let mut kind = APTTYPE::default();
    let mut qualifier = APTTYPEQUALIFIER::default();
    // SAFETY: Both output slots are writable and the thread has created its OLE apartment.
    unsafe { CoGetApartmentType(&raw mut kind, &raw mut qualifier) }?;
    if !matches!(kind, APTTYPE_STA | APTTYPE_MAINSTA) {
        return Err(io::Error::other(format!("{phase}: expected an STA, got {kind:?}")).into());
    }
    println!("embed host: {phase}, STA {kind:?}, qualifier {qualifier:?}");
    Ok(())
}

struct Module {
    table: Option<KrShellUI>,
    shutdown: unsafe extern "C" fn() -> KrResult,
}

impl Module {
    fn load(frame: HWND) -> Result<Self> {
        let dll = std::env::current_exe()?.with_file_name("krypton_ui.dll");
        let path = wide(&dll);
        // SAFETY: The DLL is loaded from the executable's own directory by absolute path.
        // Keep it resident through process exit, as the real host does.
        let module = unsafe {
            LoadLibraryExW(
                PCWSTR(path.as_ptr()),
                None,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        }?;
        // SAFETY: The live DLL module owns the four named ABI exports.
        let supported = unsafe { GetProcAddress(module, s!("kr_ui_is_supported")) };
        // SAFETY: Resolve the create function from the live DLL.
        let create = unsafe { GetProcAddress(module, s!("kr_ui_create")) };
        // SAFETY: Resolve the terminal shutdown function from the live DLL.
        let shutdown = unsafe { GetProcAddress(module, s!("kr_ui_shutdown")) };
        // SAFETY: Resolve the developer-facing platform name from the live DLL.
        let name = unsafe { GetProcAddress(module, s!("kr_ui_platform_name")) };
        // SAFETY: The canonical C ABI header specifies the signatures of these exact export names.
        let supported: KrUiIsSupportedFn = unsafe { std::mem::transmute(supported) };
        // SAFETY: The name and type come from the same canonical C ABI header.
        let create: KrUiCreateFn = unsafe { std::mem::transmute(create) };
        // SAFETY: The name and type come from the same canonical C ABI header.
        let shutdown: KrUiShutdownFn = unsafe { std::mem::transmute(shutdown) };
        // SAFETY: The name and type come from the same canonical C ABI header.
        let name: KrUiPlatformNameFn = unsafe { std::mem::transmute(name) };
        let (Some(supported), Some(create), Some(shutdown), Some(_name)) =
            (supported, create, shutdown, name)
        else {
            return Err(io::Error::other("missing DLL ABI export").into());
        };
        // SAFETY: Support query takes a plain ABI version and needs no borrow of a host object.
        if !unsafe { supported(KR_UI_ABI_VERSION) } {
            return Err(io::Error::other("DLL does not support the current ABI").into());
        }
        // SAFETY: The browser table has only raw pointers, integers and nullable callbacks.
        let mut browser: KrBrowser = unsafe { std::mem::zeroed() };
        browser.struct_size = size_of::<KrBrowser>();
        let params = KrCreateParams {
            struct_size: size_of::<KrCreateParams>(),
            abi_version: KR_UI_ABI_VERSION,
            parent_window: frame.0,
            browser: &raw const browser,
            initial_theme: ptr::null(),
            flags: KR_CREATE_HOSTED_SHELL,
        };
        // SAFETY: Integers, raw pointers and nullable callbacks allow an all-zero representation.
        let mut table: KrShellUI = unsafe { std::mem::zeroed() };
        table.struct_size = size_of::<KrShellUI>();
        // SAFETY: The frame and size-tagged input and output structures are live during the call.
        let result = unsafe { create(&raw const params, &raw mut table) };
        if result != KrResult_KR_OK {
            return Err(io::Error::other(format!("kr_ui_create returned {result}")).into());
        }
        if let Some(present) = table.set_presented {
            // SAFETY: The completed shell is live on this UI thread.
            unsafe { present(table.self_, true) };
        }
        Ok(Self {
            table: Some(table),
            shutdown,
        })
    }

    fn window_state(&self, state: &KrWindowState) {
        if let Some(table) = &self.table
            && let Some(update) = table.set_window_state
        {
            // SAFETY: The table and size-tagged state are valid for this serial UI-thread call.
            unsafe { update(table.self_, state) };
        }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        if let Some(table) = self.table.take()
            && let Some(destroy) = table.destroy
        {
            // SAFETY: Consume the live shell on its creating thread exactly once.
            unsafe { destroy(table.self_) };
        }
        // SAFETY: Shutdown follows destruction of the only live shell.
        let result = unsafe { (self.shutdown)() };
        if result != KrResult_KR_OK {
            eprintln!("embed host: kr_ui_shutdown returned {result}");
        }
    }
}

struct Host {
    frame: HWND,
    page: HWND,
    edit: HWND,
    composition: Option<Page>,
    module: Option<Module>,
}

impl Host {
    fn layout(&mut self) -> Result<()> {
        let mut bounds = RECT::default();
        // SAFETY: Layout runs inside dispatch for this live frame.
        unsafe { GetClientRect(self.frame, &raw mut bounds) }?;
        let width = bounds.right.max(1);
        let height = bounds.bottom.max(1);
        let page_x = PAGE_WIDTH_OFFSET.min(width);
        let page_width = (width - page_x).max(1);
        // Reserve a host-painted band for the GDI edit above the composed page.
        let page_height = (height - EDIT_BAND_HEIGHT).max(1);
        // SAFETY: The page is a live child positioned in its frame's client coordinates.
        unsafe {
            MoveWindow(
                self.page,
                page_x,
                EDIT_BAND_HEIGHT,
                page_width,
                page_height,
                false,
            )
        }?;
        // SAFETY: The native edit is the stand-in for keyboard focus on the page.
        unsafe {
            MoveWindow(
                self.edit,
                page_x + EDIT_INSET,
                EDIT_INSET,
                (page_width - EDIT_INSET * 2).max(1),
                EDIT_HEIGHT,
                true,
            )
        }?;
        if let Some(page) = &mut self.composition {
            page.resize(page_width, page_height)?;
        }
        if let Some(module) = &self.module {
            // SAFETY: The top-level frame is alive throughout this call.
            let dpi = unsafe { GetDpiForWindow(self.frame) };
            let scale = dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32;
            module.window_state(&KrWindowState {
                struct_size: size_of::<KrWindowState>(),
                flags: 0,
                scale_factor: scale,
                client: KrRect {
                    x: 0.0,
                    y: 0.0,
                    width: width as f32 / scale,
                    height: height as f32 / scale,
                },
            });
        }
        Ok(())
    }

    fn close(&mut self) {
        drop(self.module.take());
        drop(self.composition.take());
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub(super) fn run() -> Result<()> {
    // SAFETY: Set the host's DPI policy before creating any HWND.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }?;
    let _sta = Sta::enter()?;
    apartment("before loading the module")?;
    // SAFETY: A null name asks for this host executable's module handle.
    let module = unsafe { GetModuleHandleW(None) }?;
    let instance = HINSTANCE(module.0);
    // SAFETY: The system owns the brush, which remains valid for the window class.
    let background = unsafe { GetSysColorBrush(COLOR_WINDOW) };
    let class = WNDCLASSW {
        hInstance: instance,
        lpszClassName: FRAME_CLASS,
        lpfnWndProc: Some(frame_proc),
        hbrBackground: background,
        ..Default::default()
    };
    // SAFETY: The class name and callback live for the entire host process.
    if unsafe { RegisterClassW(&raw const class) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let host = Box::new(RefCell::new(Host {
        frame: HWND::default(),
        page: HWND::default(),
        edit: HWND::default(),
        composition: None,
        module: None,
    }));
    let data = ptr::from_ref(host.as_ref()).cast::<c_void>();
    let title: Vec<u16> = t!("embed-spike-host-title")
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: Box allocates a stable address for userdata until the frame is destroyed.
    let frame = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            FRAME_CLASS,
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1000,
            650,
            None,
            None,
            Some(instance),
            Some(data),
        )
    }?;
    host.borrow_mut().frame = frame;
    let started = start(&mut host.borrow_mut(), instance);
    let result = started.and_then(|()| dispatch());
    host.borrow_mut().close();
    // SAFETY: On a startup or dispatch error the frame might still be live and own userdata.
    if unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(frame)) }.as_bool() {
        // SAFETY: Clear userdata before destroying the frame out of the normal WM_CLOSE path.
        unsafe { SetWindowLongPtrW(frame, GWLP_USERDATA, 0) };
        // SAFETY: The window is owned by this thread.
        unsafe { DestroyWindow(frame) }?;
    }
    result?;
    apartment("after module shutdown")
}

fn start(host: &mut Host, instance: HINSTANCE) -> Result<()> {
    // SAFETY: STATIC and EDIT are predefined classes in the current process.
    host.page = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            w!("STATIC"),
            None,
            WS_CHILD | WS_VISIBLE | WS_DISABLED,
            0,
            0,
            1,
            1,
            Some(host.frame),
            None,
            Some(instance),
            None,
        )
    }?;
    let edit_text: Vec<u16> = t!("embed-spike-page-label")
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: The title buffer is terminated and native creation copies its text.
    host.edit = unsafe {
        CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            PCWSTR(edit_text.as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_CLIPSIBLINGS
                | WS_TABSTOP
                | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            1,
            1,
            Some(host.frame),
            None,
            Some(instance),
            None,
        )
    }?;
    host.composition = Some(Page::new(host.page)?);
    host.module = Some(Module::load(host.frame)?);
    apartment("after attached GPUI and WinRT activation")?;
    host.layout()?;
    // SAFETY: The frame is complete and this thread owns it.
    let _was_visible = unsafe { ShowWindow(host.frame, SW_SHOW) };
    focus_edit(host.edit)?;
    println!("embed host: the foreign message loop is running");
    Ok(())
}

fn focus_edit(edit: HWND) -> Result<()> {
    // SAFETY: The edit belongs to the same thread. The old focus may be null.
    let previous = unsafe { SetFocus(Some(edit)) };
    // SAFETY: GetFocus only queries focus on the current thread.
    if unsafe { GetFocus() } == edit {
        return Ok(());
    }
    previous?;
    Err(io::Error::other("the page edit did not receive focus").into())
}

fn dispatch() -> Result<()> {
    let mut message = MSG::default();
    loop {
        // SAFETY: The buffer is initialized and writable for the duration of the call.
        let result = unsafe { GetMessageW(&raw mut message, None, 0, 0) };
        if result == FALSE {
            return Ok(());
        }
        if result.0 == -1 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: GetMessageW supplied this message to the current thread.
        let _translated = unsafe { TranslateMessage(&raw const message) };
        // SAFETY: Dispatch on the same UI thread that retrieved the message.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

unsafe extern "system" fn frame_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        // SAFETY: Win32 passes CREATESTRUCTW on this message.
        let data = unsafe { (*(lparam.0 as *const CREATESTRUCTW)).lpCreateParams };
        // SAFETY: Store the host's Box allocation until close.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, data as isize) };
        return LRESULT(1);
    }
    // SAFETY: Win32 owns the HWND and this slot is either empty or has our host pointer.
    let data = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<Host>;
    if !data.is_null() {
        match message {
            WM_SIZE => {
                // SAFETY: The frame owns a pointer to the stable allocation.
                let host = unsafe { &*data };
                if let Ok(mut host) = host.try_borrow_mut()
                    && host.module.is_some()
                    && let Err(error) = host.layout()
                {
                    eprintln!("embed host: layout failed: {error}");
                }
                return LRESULT(0);
            }
            WM_SETFOCUS => {
                // SAFETY: The pointer is valid and only the copied HWND is used for SetFocus.
                let host = unsafe { &*data };
                let edit = host.try_borrow().ok().map(|host| host.edit);
                if let Some(edit) = edit.filter(|edit| !edit.is_invalid())
                    && let Err(error) = focus_edit(edit)
                {
                    eprintln!("embed host: page focus failed: {error}");
                }
                return LRESULT(0);
            }
            WM_CLOSE => {
                // SAFETY: Prevent re-entrant messages from accessing the host during cleanup.
                unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
                // SAFETY: The host is alive and inactive in the outer message loop.
                unsafe { &*data }.borrow_mut().close();
                // SAFETY: The native frame is still owned by this thread.
                if let Err(error) = unsafe { DestroyWindow(hwnd) } {
                    eprintln!("embed host: closing the frame failed: {error}");
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }
    if message == WM_DESTROY {
        // SAFETY: The host is the sole top-level frame in this message loop.
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    // SAFETY: Pass the unchanged Win32 callback parameters to the default handler.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}
