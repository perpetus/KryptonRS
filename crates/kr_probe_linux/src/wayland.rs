//! The probe owns its Wayland top level, page and GLib loop.

#![expect(
    unsafe_code,
    reason = "the native host supplies live Wayland and GLib objects"
)]

use std::{
    ffi::{c_int, c_uint, c_void},
    fs::File,
    io::{self, Read as _, Write as _},
    os::{
        fd::{AsFd as _, AsRawFd as _, FromRawFd as _},
        unix::net::UnixStream,
    },
    ptr::{self, NonNull},
    thread,
};

use gpui::{ApplicationHandle, Bounds, QuitMode, Result, point, px, size};
use gpui_platform::{AttachedHost, WaylandHost, WaylandKeyboardOwner};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_keyboard::{self, WlKeyboard},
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

use crate::{
    chrome::{self, INITIAL_HEIGHT, INITIAL_WIDTH, SIDEBAR_WIDTH, TOOLBAR_HEIGHT},
    glib::*,
};

pub fn run() -> Result<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Host>(&connection)?;
    let qh = queue.handle();
    let compositor: WlCompositor = globals.bind(&qh, 1..=6, ())?;
    let subcompositor: WlSubcompositor = globals.bind(&qh, 1..=1, ())?;
    let shm: WlShm = globals.bind(&qh, 1..=1, ())?;
    let wm: XdgWmBase = globals.bind(&qh, 1..=6, ())?;
    let seat: WlSeat = globals.bind(&qh, 1..=7, ())?;

    let surface = compositor.create_surface(&qh, ());
    let xdg = wm.get_xdg_surface(&surface, &qh, ());
    let toplevel = xdg.get_toplevel(&qh, ());
    toplevel.set_title(kr_i18n::t!("probe-linux-window").to_string());
    toplevel.set_app_id("org.kryptonrs.linux-probe".into());
    let page = compositor.create_surface(&qh, ());
    let page_role = subcompositor.get_subsurface(&page, &surface, &qh, ());
    page_role.set_position(SIDEBAR_WIDTH, TOOLBAR_HEIGHT);
    page_role.set_desync();
    surface.commit();

    let mut host = Host {
        main_loop: ptr::null_mut(),
        shm,
        surface,
        page,
        size: (INITIAL_WIDTH, INITIAL_HEIGHT),
        buffers: Vec::new(),
        error: None,
        keyboard: None,
        native_focus: false,
        hidden: false,
        configured: false,
        attachment: None,
    };
    queue.roundtrip(&mut host)?;
    while host.buffers.is_empty() {
        if let Some(error) = host.error.take() {
            return Err(error);
        }
        queue.blocking_dispatch(&mut host)?;
    }

    // The system backend opened this display and remains its owner.
    let display = NonNull::new(connection.backend().display_ptr().cast())
        .ok_or_else(|| io::Error::other("Wayland returned a null display"))?;
    let attached = unsafe { WaylandHost::new(display) };
    let parent = {
        let surface = host.surface.clone();
        let commit = surface.clone();
        unsafe {
            attached.register_toplevel(
                proxy_pointer(&surface)?,
                proxy_pointer(&xdg)?,
                proxy_pointer(&toplevel)?,
                move || {
                    commit.commit();
                },
            )?
        }
    };
    let (reader, ready) = Reader::start(connection.clone())?;
    let mut windows = None;
    let size = host.size;
    update_geometry(&attached, parent, size)?;
    host.attachment = Some((attached.clone(), parent));
    let result = std::rc::Rc::new(std::cell::RefCell::new(None));
    let app = gpui_platform::application_attached(AttachedHost::Wayland(attached.clone()))?
        .with_quit_mode(QuitMode::Explicit)
        .run_embedded({
            let result = result.clone();
            let attached = attached.clone();
            move |cx| {
                kr_ui::init(kr_ui::Appearance::Dark, cx);
                *result.borrow_mut() = Some(chrome::mount(cx, parent, size, Some(attached)));
            }
        });
    if let Some(result) = result.borrow_mut().take() {
        windows = Some(result?);
    }
    let main_loop = unsafe { g_main_loop_new(ptr::null_mut(), 0) };
    host.main_loop = main_loop;
    let mut turn = Box::new(Turn {
        connection,
        queue,
        host,
        reader,
        ready,
        app,
        windows,
    });
    let data = ptr::from_mut(&mut *turn).cast();
    let tag = unsafe { g_unix_fd_add(turn.ready.as_raw_fd(), 1, dispatch, data) };
    let resize = unsafe { g_unix_signal_add(libc::SIGUSR1, resize, data) };
    let visibility = unsafe { g_unix_signal_add(libc::SIGUSR2, visibility, data) };
    let seconds = std::env::var("KR_PROBE_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok());
    let timer = seconds.map(|seconds| unsafe { g_timeout_add_seconds(seconds, quit, data) });
    unsafe { g_main_loop_run(main_loop) };
    if let Some(timer) = timer {
        unsafe { g_source_remove(timer) };
    }
    unsafe { g_source_remove(tag) };
    unsafe { g_source_remove(resize) };
    unsafe { g_source_remove(visibility) };
    unsafe { g_main_loop_unref(main_loop) };
    let Turn {
        connection,
        queue,
        mut host,
        reader,
        ready: _,
        app,
        windows,
    } = *turn;
    if let Some(windows) = windows {
        app.try_update(|cx| windows.close(cx))
            .ok_or_else(|| io::Error::other("GPUI app is borrowed during shutdown"))?;
    }
    drop(app);
    attached.unregister_toplevel(parent)?;
    drop(reader);
    if let Some(keyboard) = host.keyboard.take() {
        keyboard.release();
    }
    seat.release();
    page_role.destroy();
    host.page.destroy();
    for buffer in host.buffers.drain(..) {
        buffer.destroy();
    }
    toplevel.destroy();
    xdg.destroy();
    host.surface.destroy();
    wm.destroy();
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
    native_focus: bool,
    hidden: bool,
    configured: bool,
    attachment: Option<(WaylandHost, std::num::NonZeroIsize)>,
}

fn update_geometry(
    host: &WaylandHost,
    parent: std::num::NonZeroIsize,
    (width, height): (i32, i32),
) -> Result<()> {
    host.set_toplevel_geometry(
        parent,
        Bounds::new(
            point(px(0.), px(0.)),
            size(px(width as f32), px(height as f32)),
        ),
    )
}

impl Host {
    fn paint(&mut self, qh: &QueueHandle<Self>) -> Result<()> {
        let (width, height) = self.size;
        let frame = solid_buffer(&self.shm, qh, width, height, 0x192237)?;
        let page = solid_buffer(
            &self.shm,
            qh,
            width - SIDEBAR_WIDTH,
            height - TOOLBAR_HEIGHT,
            0x296568,
        )?;
        self.page.attach(Some(&page), 0, 0);
        self.page
            .damage_buffer(0, 0, width - SIDEBAR_WIDTH, height - TOOLBAR_HEIGHT);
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
            if let Err(error) = host.paint(qh) {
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
                host.size = (width.max(SIDEBAR_WIDTH + 1), height.max(TOOLBAR_HEIGHT + 1));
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
            && capabilities.contains(wl_seat::Capability::Keyboard)
            && host.keyboard.is_none()
        {
            host.keyboard = Some(seat.get_keyboard(queue, ()));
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
                host.native_focus = false
            }
            wl_keyboard::Event::Key {
                key,
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } if host.native_focus => {
                let ownership = host
                    .attachment
                    .as_ref()
                    .and_then(|(attached, parent)| attached.keyboard_owner(*parent).ok())
                    .unwrap_or_default();
                if ownership == WaylandKeyboardOwner::Page {
                    log::info!("probe page received key {key}");
                }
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
    app: ApplicationHandle,
    windows: Option<chrome::Windows>,
}

impl Turn {
    fn sync_layout(&mut self) -> Result<()> {
        let Some((attachment, parent)) = self.host.attachment.as_ref() else {
            return Ok(());
        };
        let size = self.host.size;
        update_geometry(attachment, *parent, size)?;
        if let Some(windows) = &self.windows {
            self.app
                .try_update(|cx| windows.resize(size, cx))
                .ok_or_else(|| io::Error::other("GPUI is borrowed during resize"))??;
        } else if self.host.configured {
            let windows = self
                .app
                .try_update(|cx| chrome::mount(cx, *parent, size, Some(attachment.clone())))
                .ok_or_else(|| io::Error::other("GPUI is borrowed during remount"))??;
            self.windows = Some(windows);
            unsafe { attachment.restack_children(*parent, proxy_pointer(&self.host.page)?)? };
        }
        Ok(())
    }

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
    let previous_size = turn.host.size;
    if let Err(error) = turn.queue.dispatch_pending(&mut turn.host) {
        turn.host.error = Some(error.into());
        unsafe { g_main_loop_quit(turn.host.main_loop) };
    }
    if (turn.host.size != previous_size || (turn.host.configured && turn.windows.is_none()))
        && let Err(error) = turn.sync_layout()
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
            .paint(&turn.queue.handle())
            .and_then(|_| turn.sync_layout())
        {
            turn.fail(error);
        }
        turn.flush();
    }
    1
}

unsafe extern "C" fn visibility(data: *mut c_void) -> c_int {
    let turn = unsafe { &mut *data.cast::<Turn>() };
    turn.host.hidden = !turn.host.hidden;
    turn.host.configured = false;
    if turn.host.hidden {
        if let Some(windows) = turn.windows.take()
            && turn.app.try_update(|cx| windows.close(cx)).is_none()
        {
            turn.fail(io::Error::other("GPUI is borrowed during unmount").into());
        }
        turn.host.surface.attach(None, 0, 0);
    }
    // A bufferless commit prompts an initial configure when shown again.
    turn.host.surface.commit();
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
