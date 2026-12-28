//! The probe owns its Wayland top level, page and GLib loop.

#![expect(
    unsafe_code,
    reason = "the native host supplies live Wayland and GLib objects"
)]

use std::{
    collections::HashSet,
    ffi::{c_int, c_uint, c_void},
    fs::File,
    io::{self, Read as _, Write as _},
    mem::size_of,
    os::{
        fd::{AsFd as _, AsRawFd as _, FromRawFd as _},
        unix::net::UnixStream,
    },
    ptr::{self, NonNull},
    thread,
};

use anyhow::Result;
use kr_abi_types::{
    KrLinuxWindow, KrLinuxWindowKind_KR_LINUX_WINDOW_WAYLAND, KrRect,
    KrWindowFlags_KR_WINDOW_ACTIVE, KrWindowState,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_keyboard::{self, WlKeyboard},
        wl_pointer::{self, WlPointer},
        wl_region::WlRegion,
        wl_registry,
        wl_seat::{self, WlSeat},
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::xdg::shell::client::{
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};

use crate::{abi_host::Module, glib::*};

const INITIAL_WIDTH: i32 = 832;
const INITIAL_HEIGHT: i32 = 560;

pub fn run() -> Result<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<Host>(&connection)?;
    let qh = queue.handle();
    let compositor: WlCompositor = globals.bind(&qh, 1..=6, ())?;
    let subcompositor: WlSubcompositor = globals.bind(&qh, 1..=1, ())?;
    let shm: WlShm = globals.bind(&qh, 1..=1, ())?;
    let wm: XdgWmBase = globals.bind(&qh, 1..=6, ())?;
    let seat: WlSeat = globals.bind(&qh, 1..=7, ())?;

    let surface = compositor.create_surface(&qh, ());
    let page = compositor.create_surface(&qh, ());
    // The browser's page layers leave their input to the window as well.
    let no_input = compositor.create_region(&qh, ());
    page.set_input_region(Some(&no_input));
    no_input.destroy();
    let marker = compositor.create_surface(&qh, ());
    let marker_role = subcompositor.get_subsurface(&marker, &surface, &qh, ());
    let page_role = subcompositor.get_subsurface(&page, &surface, &qh, ());
    page_role.place_below(&marker);
    page_role.set_desync();
    let display = NonNull::new(connection.backend().display_ptr().cast())
        .ok_or_else(|| io::Error::other("Wayland returned a null display"))?;
    let (reader, ready) = Reader::start(connection.clone())?;
    let units = std::env::var("KR_PROBE_UNITS_PER_DIP")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1.0);
    let module = Module::open(&KrLinuxWindow {
        struct_size: size_of::<KrLinuxWindow>(),
        kind: KrLinuxWindowKind_KR_LINUX_WINDOW_WAYLAND as u32,
        flags: 0,
        generation: 0,
        x11_window: 0,
        wayland_display: display.as_ptr(),
        wayland_surface: ptr::null_mut(),
        wayland_xdg_surface: ptr::null_mut(),
        wayland_xdg_toplevel: ptr::null_mut(),
        wayland_window_geometry: KrRect {
            x: 0.,
            y: 0.,
            width: 0.,
            height: 0.,
        },
        wayland_units_per_dip: units,
        wayland_topmost_sibling: ptr::null_mut(),
    })?;
    log::info!("created shell at generation zero");
    let mut host = Host {
        main_loop: ptr::null_mut(),
        shm,
        surface,
        page,
        page_role,
        overlay: None,
        bubble: None,
        compositor,
        subcompositor,
        marker,
        marker_role,
        wm,
        roles: None,
        display,
        module: Some(module),
        generation: 0,
        units,
        size: (INITIAL_WIDTH, INITIAL_HEIGHT),
        buffers: Vec::new(),
        error: None,
        keyboard: None,
        pointer: None,
        page_pointer: false,
        page_keys: HashSet::new(),
        native_focus: false,
        hidden: false,
        configured: false,
    };
    host.create_roles(&qh);
    connection.flush()?;
    let main_loop = unsafe { g_main_loop_new(ptr::null_mut(), 0) };
    host.main_loop = main_loop;
    let (module_send, module_notify) = UnixStream::pair()?;
    module_send.set_nonblocking(true)?;
    module_notify.set_nonblocking(true)?;
    *host.module().state.wake.borrow_mut() = Some(module_send);
    let mut turn = Box::new(Turn {
        connection,
        queue,
        host,
        reader,
        ready,
        module_notify,
    });
    let data = ptr::from_mut(&mut *turn).cast();
    let tag = unsafe { g_unix_fd_add(turn.ready.as_raw_fd(), 1, dispatch, data) };
    let module_tag =
        unsafe { g_unix_fd_add(turn.module_notify.as_raw_fd(), 1, dispatch_module, data) };
    let resize = unsafe { g_unix_signal_add(libc::SIGUSR1, resize, data) };
    let visibility = unsafe { g_unix_signal_add(libc::SIGUSR2, visibility, data) };
    let quit_signal = unsafe { g_unix_signal_add(libc::SIGTERM, quit, data) };
    let seconds = std::env::var("KR_PROBE_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok());
    let timer = seconds.map(|seconds| unsafe { g_timeout_add_seconds(seconds, quit, data) });
    unsafe { g_main_loop_run(main_loop) };
    if let Some(timer) = timer {
        unsafe { g_source_remove(timer) };
    }
    unsafe { g_source_remove(tag) };
    unsafe { g_source_remove(module_tag) };
    unsafe { g_source_remove(resize) };
    unsafe { g_source_remove(visibility) };
    unsafe { g_source_remove(quit_signal) };
    unsafe { g_main_loop_unref(main_loop) };
    let Turn {
        connection,
        queue,
        mut host,
        reader,
        ready: _,
        module_notify: _,
    } = *turn;
    host.clear_roles()?;
    if let Some(mut module) = host.module.take()
        && let Err(error) = module.shutdown()
    {
        // The worker can still access the module's own surfaces, queue and the live display.
        // Let this short-lived probe's process exit reclaim them.
        std::mem::forget((module, connection, queue, reader, host, seat));
        if std::env::var_os("KR_PROBE_EXPECT_STALLED_SHUTDOWN").is_some() {
            return Ok(());
        }
        return Err(error);
    }
    drop(reader);
    if let Some(keyboard) = host.keyboard.take() {
        keyboard.release();
    }
    if let Some(pointer) = host.pointer.take() {
        pointer.release();
    }
    seat.release();
    host.page_role.destroy();
    host.page.destroy();
    for (child, role) in [host.overlay.take(), host.bubble.take()]
        .into_iter()
        .flatten()
    {
        role.destroy();
        child.destroy();
    }
    host.marker_role.destroy();
    host.marker.destroy();
    for buffer in host.buffers.drain(..) {
        buffer.destroy();
    }
    host.surface.destroy();
    host.wm.destroy();
    connection.flush()?;
    drop(queue);
    host.error.map_or(Ok(()), Err)
}

fn proxy_pointer(proxy: &impl Proxy) -> Result<NonNull<c_void>> {
    NonNull::new(proxy.id().as_ptr().cast())
        .ok_or_else(|| io::Error::other("Wayland proxy is gone").into())
}

struct Host {
    main_loop: MainLoop,
    shm: WlShm,
    surface: WlSurface,
    page: WlSurface,
    size: (i32, i32),
    buffers: Vec<WlBuffer>,
    error: Option<anyhow::Error>,
    keyboard: Option<WlKeyboard>,
    pointer: Option<WlPointer>,
    page_pointer: bool,
    page_keys: HashSet<u32>,
    native_focus: bool,
    hidden: bool,
    configured: bool,
    page_role: WlSubsurface,
    overlay: Option<(WlSurface, WlSubsurface)>,
    bubble: Option<(WlSurface, WlSubsurface)>,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    marker: WlSurface,
    marker_role: WlSubsurface,
    wm: XdgWmBase,
    roles: Option<(XdgSurface, XdgToplevel)>,
    display: NonNull<c_void>,
    module: Option<Module>,
    generation: u64,
    units: f32,
}

impl Host {
    fn show_overlay_and_bubble(&mut self, qh: &QueueHandle<Self>) -> Result<()> {
        if let Some((surface, role)) = self.overlay.take() {
            role.destroy();
            surface.destroy();
        }
        let overlay = self.compositor.create_surface(qh, ());
        let overlay_role = self
            .subcompositor
            .get_subsurface(&overlay, &self.surface, qh, ());
        overlay_role.place_below(&self.marker);
        overlay_role.set_position(0, 42);
        overlay_role.set_desync();
        self.overlay = Some((overlay, overlay_role));
        if self.bubble.is_none() {
            let bubble = self.compositor.create_surface(qh, ());
            let bubble_role = self
                .subcompositor
                .get_subsurface(&bubble, &self.surface, qh, ());
            bubble_role.set_position(60, 10);
            bubble_role.set_desync();
            self.bubble = Some((bubble, bubble_role));
        }
        if let Some((overlay, _)) = &self.overlay {
            let buffer = solid_buffer(&self.shm, qh, 280, 76, 0x9e572d)?;
            overlay.attach(Some(&buffer), 0, 0);
            overlay.damage_buffer(0, 0, 280, 76);
            overlay.commit();
            self.buffers.push(buffer);
        }
        if let Some((bubble, _)) = &self.bubble {
            let buffer = solid_buffer(&self.shm, qh, 86, 34, 0x6347b1)?;
            bubble.attach(Some(&buffer), 0, 0);
            bubble.damage_buffer(0, 0, 86, 34);
            bubble.commit();
            self.buffers.push(buffer);
        }
        Ok(())
    }

    fn module(&self) -> &Module {
        self.module.as_ref().expect("live ABI module")
    }

    fn create_roles(&mut self, qh: &QueueHandle<Self>) {
        let xdg = self.wm.get_xdg_surface(&self.surface, qh, ());
        let toplevel = xdg.get_toplevel(qh, ());
        toplevel.set_title(kr_i18n::t!("probe-linux-window").to_string());
        toplevel.set_app_id("org.kryptonrs.linux-probe".into());
        self.roles = Some((xdg, toplevel));
        self.generation += 1;
        self.surface.commit();
    }

    fn clear_roles(&mut self) -> Result<()> {
        if let Some((xdg, toplevel)) = self.roles.take() {
            self.module().parent(None)?;
            toplevel.destroy();
            xdg.destroy();
            self.surface.attach(None, 0, 0);
            self.surface.commit();
            self.configured = false;
            log::info!("detached Wayland generation {}", self.generation);
        }
        Ok(())
    }

    fn publish_layout(&self) -> Result<()> {
        let (width, height) = self.size;
        let (xdg, toplevel) = self.roles.as_ref().expect("configured native roles");
        xdg.set_window_geometry(0, 0, width, height);
        self.module().parent(Some(&KrLinuxWindow {
            struct_size: size_of::<KrLinuxWindow>(),
            kind: KrLinuxWindowKind_KR_LINUX_WINDOW_WAYLAND as u32,
            flags: 0,
            generation: self.generation,
            x11_window: 0,
            wayland_display: self.display.as_ptr(),
            wayland_surface: proxy_pointer(&self.surface)?.as_ptr(),
            wayland_xdg_surface: proxy_pointer(xdg)?.as_ptr(),
            wayland_xdg_toplevel: proxy_pointer(toplevel)?.as_ptr(),
            wayland_window_geometry: KrRect {
                x: 0.,
                y: 0.,
                width: width as f32,
                height: height as f32,
            },
            wayland_units_per_dip: self.units,
            wayland_topmost_sibling: proxy_pointer(&self.marker)?.as_ptr(),
        }))?;
        self.publish_window_state(width, height);
        Ok(())
    }

    fn publish_window_state(&self, width: i32, height: i32) {
        self.module().layout(&KrWindowState {
            struct_size: size_of::<KrWindowState>(),
            flags: KrWindowFlags_KR_WINDOW_ACTIVE as u32,
            scale_factor: self.units,
            client: KrRect {
                x: 0.,
                y: 0.,
                width: width as f32 / self.units,
                height: height as f32 / self.units,
            },
        });
    }

    fn paint(&mut self, qh: &QueueHandle<Self>) -> Result<()> {
        let (width, height) = self.size;
        let frame = solid_buffer(&self.shm, qh, width, height, 0x192237)?;
        let content = self.module().state.content.get().unwrap_or(KrRect {
            x: 0.,
            y: 0.,
            width: width as f32 / self.units,
            height: height as f32 / self.units,
        });
        let quantize = |value: f32| (value * self.units).round() as i32;
        let left = quantize(content.x);
        let top = quantize(content.y);
        let page_width = (quantize(content.x + content.width) - left).max(1);
        let page_height = (quantize(content.y + content.height) - top).max(1);
        let page = solid_buffer(&self.shm, qh, page_width, page_height, 0x296568)?;
        self.page_role.set_position(left, top);
        self.page.attach(Some(&page), 0, 0);
        self.page.damage_buffer(0, 0, page_width, page_height);
        self.module().state.pending_commit.set(false);
        self.page.commit();
        self.surface.attach(Some(&frame), 0, 0);
        self.surface.damage_buffer(0, 0, width, height);
        self.surface.commit();
        self.buffers.extend([frame, page]);
        Ok(())
    }
}

fn solid_buffer(
    shm: &WlShm,
    qh: &QueueHandle<Host>,
    width: i32,
    height: i32,
    color: u32,
) -> Result<WlBuffer> {
    let fd = unsafe { libc::memfd_create(c"kryptonrs-probe".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error().into());
    }
    let mut file = unsafe { File::from_raw_fd(fd) };
    let stride = width * 4;
    let len = stride * height;
    let pixel = color.to_ne_bytes();
    let row: Vec<_> = (0..width).flat_map(|_| pixel).collect();
    for _ in 0..height {
        file.write_all(&row)?;
    }
    let pool = shm.create_pool(file.as_fd(), len, qh, ());
    let buffer = pool.create_buffer(0, width, height, stride, wl_shm::Format::Xrgb8888, qh, ());
    pool.destroy();
    Ok(buffer)
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Host {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Host: ignore WlCompositor);
delegate_noop!(Host: ignore WlRegion);
delegate_noop!(Host: ignore WlSubcompositor);
delegate_noop!(Host: ignore WlSubsurface);
delegate_noop!(Host: ignore WlSurface);
delegate_noop!(Host: ignore WlShm);
delegate_noop!(Host: ignore WlShmPool);
impl Dispatch<WlBuffer, ()> for Host {
    fn event(
        host: &mut Self,
        buffer: &WlBuffer,
        event: wayland_client::protocol::wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wayland_client::protocol::wl_buffer::Event::Release) {
            host.buffers.retain(|candidate| candidate != buffer);
            buffer.destroy();
        }
    }
}

impl Dispatch<XdgWmBase, ()> for Host {
    fn event(
        _: &mut Self,
        wm: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, ()> for Host {
    fn event(
        host: &mut Self,
        xdg: &XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            host.configured = !host.hidden;
            if host.hidden {
                return;
            }
            if let Err(error) = host.publish_layout().and_then(|_| host.paint(qh)) {
                host.error = Some(error);
                if !host.main_loop.is_null() {
                    unsafe { g_main_loop_quit(host.main_loop) };
                }
            }
        }
    }
}

impl Dispatch<XdgToplevel, ()> for Host {
    fn event(
        host: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                host.size = (width.max(210), height.max(80));
            }
            xdg_toplevel::Event::Close if !host.main_loop.is_null() => {
                unsafe { g_main_loop_quit(host.main_loop) };
            }
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for Host {
    fn event(
        host: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: wayland_client::WEnum::Value(capabilities),
        } = event
        {
            if capabilities.contains(wl_seat::Capability::Pointer) && host.pointer.is_none() {
                host.pointer = Some(seat.get_pointer(queue, ()));
            }
            if capabilities.contains(wl_seat::Capability::Keyboard) && host.keyboard.is_none() {
                host.keyboard = Some(seat.get_keyboard(queue, ()));
            }
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Host {
    fn event(
        host: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { surface, .. } => {
                host.native_focus = surface == host.surface
            }
            wl_keyboard::Event::Leave { surface, .. } if surface == host.surface => {
                host.native_focus = false;
                host.page_keys.clear();
            }
            wl_keyboard::Event::Key {
                key,
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } if host.native_focus => {
                if host.module().state.keyboard.get() == 0 {
                    host.page_keys.insert(key);
                    log::info!("probe page received key {key}");
                }
            }
            wl_keyboard::Event::Key {
                key,
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Released),
                ..
            } if host.page_keys.remove(&key) => {
                log::info!("probe page received release {key}");
            }
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for Host {
    fn event(
        host: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { surface, .. } => {
                host.page_pointer = surface == host.page || surface == host.surface
            }
            wl_pointer::Event::Leave { .. } => host.page_pointer = false,
            wl_pointer::Event::Button {
                state: wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } if host.page_pointer && host.module().state.keyboard.get() & 2 != 0 => {
                host.module().take_keyboard();
            }
            _ => {}
        }
    }
}

struct Turn {
    connection: Connection,
    queue: EventQueue<Host>,
    host: Host,
    reader: Reader,
    ready: UnixStream,
    module_notify: UnixStream,
}

impl Turn {
    fn flush(&self) {
        drop(self.connection.flush());
        drop((&self.reader.wake).write(&[1]));
    }

    fn fail(&mut self, error: anyhow::Error) {
        self.host.error = Some(error);
        unsafe { g_main_loop_quit(self.host.main_loop) };
    }
}

unsafe extern "C" fn dispatch(_: c_int, _: c_uint, data: *mut c_void) -> c_int {
    let turn = unsafe { &mut *data.cast::<Turn>() };
    let mut signal = [0; 256];
    let read = turn.ready.read(&mut signal);
    if matches!(read, Ok(0)) {
        turn.host.error = Some(io::Error::other("host Wayland reader stopped").into());
        unsafe { g_main_loop_quit(turn.host.main_loop) };
        return 1;
    }
    if let Err(error) = turn.queue.dispatch_pending(&mut turn.host) {
        turn.host.error = Some(error.into());
        unsafe { g_main_loop_quit(turn.host.main_loop) };
    }
    turn.flush();
    1
}

unsafe extern "C" fn dispatch_module(_: c_int, _: c_uint, data: *mut c_void) -> c_int {
    // SAFETY: The source is removed before the host frees Turn.
    let turn = unsafe { &mut *data.cast::<Turn>() };
    let _signal = turn.module_notify.read(&mut [0; 256]);
    if let Some(menu) = turn.host.module().state.menu.take() {
        turn.host.module().publish_menu(menu);
    }
    if turn.host.module().state.close_requested.replace(false) {
        if let Err(error) = turn.host.clear_roles() {
            turn.fail(error);
        }
        turn.host.hidden = true;
    }
    if turn.host.configured
        && turn.host.module().state.pending_commit.replace(false)
        && let Err(error) = turn.host.paint(&turn.queue.handle())
    {
        turn.fail(error);
    }
    turn.flush();
    1
}

unsafe extern "C" fn resize(data: *mut c_void) -> c_int {
    let turn = unsafe { &mut *data.cast::<Turn>() };
    if turn.host.configured {
        turn.host.size = (INITIAL_WIDTH, INITIAL_HEIGHT);
        if let Err(error) = turn
            .host
            .publish_layout()
            .and_then(|_| turn.host.show_overlay_and_bubble(&turn.queue.handle()))
            .and_then(|_| turn.host.paint(&turn.queue.handle()))
        {
            turn.fail(error);
        }
        turn.flush();
    }
    1
}

unsafe extern "C" fn visibility(data: *mut c_void) -> c_int {
    let turn = unsafe { &mut *data.cast::<Turn>() };
    if turn.host.hidden {
        turn.host.hidden = false;
        turn.host.create_roles(&turn.queue.handle());
    } else if turn.host.configured {
        turn.host.module().state.detach_on_layout.set(true);
        let (width, height) = turn.host.size;
        turn.host.publish_window_state(width - 32, height - 32);
    }
    turn.flush();
    1
}

unsafe extern "C" fn quit(data: *mut c_void) -> c_int {
    let turn = unsafe { &*data.cast::<Turn>() };
    unsafe { g_main_loop_quit(turn.host.main_loop) };
    1
}

struct Reader {
    wake: UnixStream,
    thread: Option<thread::JoinHandle<()>>,
}

impl Reader {
    fn start(connection: Connection) -> io::Result<(Self, UnixStream)> {
        let (wake, wait) = UnixStream::pair()?;
        let (ready, notify) = UnixStream::pair()?;
        for socket in [&wake, &wait, &ready, &notify] {
            socket.set_nonblocking(true)?;
        }
        let thread = thread::Builder::new()
            .name("probe Wayland reader".into())
            .spawn(move || {
                loop {
                    let guard = connection.prepare_read();
                    if guard.is_none() {
                        if connection.backend().last_error().is_some() {
                            return;
                        }
                        drop((&notify).write(&[1]));
                    }
                    let mut fds = [
                        libc::pollfd {
                            fd: wait.as_raw_fd(),
                            events: libc::POLLIN,
                            revents: 0,
                        },
                        libc::pollfd {
                            fd: guard
                                .as_ref()
                                .map_or(-1, |guard| guard.connection_fd().as_raw_fd()),
                            events: libc::POLLIN,
                            revents: 0,
                        },
                    ];
                    if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
                        if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                            continue;
                        }
                        return;
                    }
                    if fds[0].revents != 0 && matches!((&wait).read(&mut [0; 256]), Ok(0)) {
                        return;
                    }
                    if fds[1].revents != 0
                        && let Some(guard) = guard
                    {
                        drop(guard.read());
                        drop((&notify).write(&[1]));
                    }
                }
            })?;
        Ok((
            Self {
                wake,
                thread: Some(thread),
            },
            ready,
        ))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        drop(self.wake.shutdown(std::net::Shutdown::Both));
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}
