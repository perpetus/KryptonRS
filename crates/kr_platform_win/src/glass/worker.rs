//! The thread that draws all glass.
//!
//! It sleeps until a page copy arrives or a surface changes, and never touches
//! the interface thread's device. Results go back as [`Event`]s.

use std::{
    collections::HashMap,
    sync::{
        Mutex, PoisonError,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D},
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN,
                    DXGI_SAMPLE_DESC,
                },
                DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice,
                IDXGIFactory2, IDXGISwapChain1,
            },
        },
    },
    core::{Interface as _, Result},
};

use super::{
    gpu::{Gpu, round_up},
    material::{GlassGeometry, GlassLook},
    page::{ImportedPage, PageCopy, PageHandles},
};

/// How long an unused device is kept for the next menu.
const KEEP_DEVICE: Duration = Duration::from_secs(60);

/// One piece of glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct SurfaceId(pub(super) u64);

/// The browser window a piece of glass lies over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct FrameId(isize);

impl FrameId {
    pub(super) fn of(window: HWND) -> Self {
        Self(window.0 as isize)
    }

    pub(super) fn window(self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

pub(super) enum Command {
    /// Creates the surface or changes it.
    Show {
        surface: SurfaceId,
        frame: FrameId,
        geometry: GlassGeometry,
        look: GlassLook,
    },
    Hide(SurfaceId),
    OpenPage(FrameId, PageHandles),
    TakePage(FrameId, PageCopy),
    ClosePage(FrameId, u64),
}

/// What the interface thread learns from the worker.
pub(super) enum Event {
    /// The adapter that page copies have to be on.
    Adapter(u64),
    /// The swap chain that a surface is drawn into.
    Surface(SurfaceId, SurfaceChain),
    /// The surface shows glass for the first time.
    Drawn(SurfaceId),
    /// The device is gone, and every surface with it.
    Lost,
}

/// A swap chain on its way to the interface thread, which only hands it to the
/// compositor.
pub(super) struct SurfaceChain(pub(super) IDXGISwapChain1);

// SAFETY: DXGI swap chains are free-threaded. The interface thread uses it only
// to make a composition surface, which reads no device state.
unsafe impl Send for SurfaceChain {}

/// The running worker. It holds no Direct3D or composition object.
struct Worker {
    commands: Sender<Command>,
    thread: JoinHandle<()>,
}

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);

/// Starts the worker unless it runs, and returns where its events arrive.
pub(super) fn start(wake: fn()) -> Option<Receiver<Event>> {
    let mut worker = WORKER.lock().unwrap_or_else(PoisonError::into_inner);
    if worker.is_some() {
        return None;
    }
    let (commands, inbox) = mpsc::channel();
    let (outbox, events) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("kr-glass".to_owned())
        .spawn(move || {
            Renderer {
                outbox,
                wake,
                gpu: None,
                pages: HashMap::new(),
                surfaces: HashMap::new(),
            }
            .run(&inbox);
        })
        .inspect_err(|error| log::warn!("glass: the drawing thread didn't start: {error}"))
        .ok()?;
    *worker = Some(Worker { commands, thread });
    drop(worker);
    Some(events)
}

/// Ends the worker and waits for it. The caller isn't under the loader lock.
pub(super) fn stop() {
    let worker = WORKER.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(Worker { commands, thread }) = worker {
        drop(commands);
        if thread.join().is_err() {
            log::warn!("glass: the drawing thread panicked");
        }
    }
}

/// Hands `command` to the worker. `false` means that nobody will carry it out.
pub(super) fn send(command: Command) -> bool {
    WORKER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|worker| worker.commands.send(command).is_ok())
}

struct Surface {
    frame: FrameId,
    geometry: GlassGeometry,
    look: GlassLook,
    chain: Option<Chain>,
    dirty: bool,
    drawn: bool,
}

struct Chain {
    swap: IDXGISwapChain1,
    /// The buffer to draw into. Released before the buffers are resized.
    target: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
}

struct Renderer {
    outbox: Sender<Event>,
    wake: fn(),
    gpu: Option<Gpu>,
    pages: HashMap<FrameId, HashMap<u64, ImportedPage>>,
    surfaces: HashMap<SurfaceId, Surface>,
}

impl Renderer {
    fn run(mut self, inbox: &Receiver<Command>) {
        loop {
            let idle = self.gpu.is_some() && self.surfaces.is_empty();
            let first = if idle {
                match inbox.recv_timeout(KEEP_DEVICE) {
                    Ok(command) => command,
                    Err(RecvTimeoutError::Timeout) => {
                        self.release();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match inbox.recv() {
                    Ok(command) => command,
                    Err(_) => return,
                }
            };
            // Several changes that wait together need one drawing.
            let mut result = self.apply(first);
            while result.is_ok()
                && let Ok(command) = inbox.try_recv()
            {
                result = self.apply(command);
            }
            if let Err(error) = result.and_then(|()| self.draw()) {
                log::warn!("glass: drawing stopped: {error}");
                self.release();
                self.surfaces.clear();
                self.tell(Event::Lost);
            }
        }
    }

    fn tell(&self, event: Event) {
        if self.outbox.send(event).is_ok() {
            (self.wake)();
        }
    }

    fn release(&mut self) {
        self.pages.clear();
        self.gpu = None;
    }

    fn apply(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Show {
                surface,
                frame,
                geometry,
                look,
            } => {
                if self.gpu.is_none() {
                    let gpu = Gpu::new()?;
                    let adapter = gpu.adapter()?;
                    self.gpu = Some(gpu);
                    self.tell(Event::Adapter(adapter));
                }
                let entry = self.surfaces.entry(surface).or_insert_with(|| Surface {
                    frame,
                    geometry,
                    look,
                    chain: None,
                    dirty: true,
                    drawn: false,
                });
                if entry.geometry != geometry || entry.look != look {
                    entry.geometry = geometry;
                    entry.look = look;
                    entry.dirty = true;
                }
            }
            Command::Hide(surface) => {
                if let Some(surface) = self.surfaces.remove(&surface) {
                    self.drop_closed_pages(surface.frame);
                }
                if self.surfaces.is_empty()
                    && let Some(gpu) = self.gpu.as_mut()
                {
                    gpu.trim();
                }
            }
            Command::OpenPage(frame, handles) => {
                let Some(gpu) = self.gpu.as_ref() else {
                    return Ok(());
                };
                let id = handles.shared.id;
                let page = ImportedPage::open(gpu, &handles)?;
                self.pages.entry(frame).or_default().insert(id, page);
            }
            Command::TakePage(frame, copy) => {
                let page = self
                    .pages
                    .get_mut(&frame)
                    .and_then(|pages| pages.get_mut(&copy.page));
                if let (Some(gpu), Some(page)) = (self.gpu.as_ref(), page) {
                    page.take(gpu, copy)?;
                    for surface in self.surfaces.values_mut() {
                        surface.dirty |= surface.frame == frame;
                    }
                }
            }
            Command::ClosePage(frame, id) => {
                let page = self
                    .pages
                    .get_mut(&frame)
                    .and_then(|pages| pages.get_mut(&id));
                if let Some(page) = page {
                    page.closed = true;
                }
                self.drop_closed_pages(frame);
            }
        }
        Ok(())
    }

    /// Lets go of the textures the browser gave up. While glass is still on
    /// show, the last picture stays until the next texture has one, so glass
    /// that moves doesn't blink.
    fn drop_closed_pages(&mut self, frame: FrameId) {
        let shown = self.surfaces.values().any(|surface| surface.frame == frame);
        if let Some(pages) = self.pages.get_mut(&frame) {
            let newest = newest_picture(pages);
            pages.retain(|id, page| !page.closed || shown && Some(*id) == newest);
        }
    }

    fn draw(&mut self) -> Result<()> {
        let Some(gpu) = self.gpu.as_mut() else {
            return Ok(());
        };
        let mut events = Vec::new();
        for (id, surface) in &mut self.surfaces {
            let size = surface.size();
            if surface.chain.is_none() {
                let chain = Chain::new(gpu, size)?;
                events.push(Event::Surface(*id, SurfaceChain(chain.swap.clone())));
                surface.chain = Some(chain);
            }
            if !surface.dirty {
                continue;
            }
            let page = self
                .pages
                .get(&surface.frame)
                .and_then(|pages| pages.get(&newest_picture(pages)?)?.page());
            let (Some(page), Some(chain)) = (page, surface.chain.as_mut()) else {
                continue;
            };
            surface.dirty = false;
            let target = chain.target(gpu, size)?;
            gpu.draw(page, &surface.geometry, surface.look, &target, size)?;
            // SAFETY: The chain is live and was drawn to on this device.
            unsafe { chain.swap.Present(0, DXGI_PRESENT(0)) }.ok()?;
            if !std::mem::replace(&mut surface.drawn, true) {
                events.push(Event::Drawn(*id));
            }
        }
        // The browser waits for its textures even when nothing was drawn.
        // SAFETY: The context belongs to this thread's device.
        unsafe { gpu.context.Flush() };
        for pages in self.pages.values_mut() {
            let newest = newest_picture(pages);
            pages.retain(|id, page| !page.closed || Some(*id) == newest);
        }
        for event in events {
            self.tell(event);
        }
        Ok(())
    }
}

/// The browser numbers its textures upwards.
fn newest_picture(pages: &HashMap<u64, ImportedPage>) -> Option<u64> {
    pages
        .iter()
        .filter(|(_, page)| page.page().is_some())
        .map(|(id, _)| *id)
        .max()
}

impl Surface {
    /// The size of its buffers, which only grow in steps.
    fn size(&self) -> (u32, u32) {
        (
            round_up(self.geometry.width),
            round_up(self.geometry.height),
        )
    }
}

impl Chain {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Result<Self> {
        let dxgi = gpu.device.cast::<IDXGIDevice>()?;
        // SAFETY: The device is live, and the call returns its own adapter.
        let adapter = unsafe { dxgi.GetAdapter() }?;
        // SAFETY: The adapter's factory made it, and the call keeps it alive.
        let factory = unsafe { adapter.GetParent::<IDXGIFactory2>() }?;
        let description = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        // SAFETY: The description is complete, and the device is the factory's.
        let swap = unsafe {
            factory.CreateSwapChainForComposition(&gpu.device, &raw const description, None)
        }?;
        Ok(Self {
            swap,
            target: None,
            size,
        })
    }

    fn target(&mut self, gpu: &Gpu, size: (u32, u32)) -> Result<ID3D11RenderTargetView> {
        if self.size != size {
            self.target = None;
            // SAFETY: Nothing refers to the chain's buffers any more.
            unsafe {
                self.swap.ResizeBuffers(
                    0,
                    size.0,
                    size.1,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
            }?;
            self.size = size;
        }
        if let Some(target) = &self.target {
            return Ok(target.clone());
        }
        // SAFETY: A flip chain always draws into its buffer zero.
        let buffer = unsafe { self.swap.GetBuffer::<ID3D11Texture2D>(0) }?;
        let target = gpu.target(&buffer)?;
        self.target = Some(target.clone());
        Ok(target)
    }
}
