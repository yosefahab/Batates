//! The Linux backend: a Wayland overlay drawn in plain memory.
//!
//! The overlay covers the whole output above all windows, through
//! `zwlr_layer_shell_v1`. Core Wayland has no way to ask for that. Its input
//! region holds exactly the drawn pixels, so the compositor sends every other
//! click to the window behind.
//!
//! Wayland never reports clicks outside the overlay, so a pet cannot be
//! summoned here.
//!
//! There is one overlay, on the output that the compositor picks. It moves to
//! another output when its own is removed.

mod buffers;
mod pixels;
pub mod session;
mod state;

use glam::UVec2;
use log::debug;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use std::io;
use std::time::{Duration, Instant};
use thiserror::Error;
use wayland_client::backend::WaylandError;
use wayland_client::globals::{BindError, GlobalError, registry_queue_init};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{ConnectError, Connection, DispatchError, EventQueue, QueueHandle};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{
    Layer, ZwlrLayerShellV1,
};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1,
};

use crate::app::{App, TICK};
use crate::core::kind::Sprite;
use crate::core::screen::Surface;
use buffers::Buffers;
use pixels::{changes, drawn_rects};
use state::{Input, State};

/// How long to wait before asking for an overlay again. A compositor may close
/// a new overlay at once while its outputs change.
const RETRY: Duration = Duration::from_secs(1);

/// Why the overlay could not start or had to stop.
#[derive(Debug, Error)]
pub enum LinuxError {
    #[error("could not connect to the Wayland compositor: {0}")]
    Connect(#[from] ConnectError),
    #[error("could not list what the compositor offers: {0}")]
    Globals(#[from] GlobalError),
    #[error("the compositor lacks something the overlay needs: {0}")]
    Missing(#[from] BindError),
    #[error("lost the connection to the compositor: {0}")]
    Connection(#[from] WaylandError),
    #[error("the compositor sent something unexpected: {0}")]
    Dispatch(#[from] DispatchError),
    #[error("could not wait for the compositor: {0}")]
    Poll(#[from] Errno),
    #[error("could not share memory with the compositor: {0}")]
    Memory(#[from] io::Error),
}

/// Runs the app until it quits. Must be called on the main thread.
///
/// Waits until there is a screen before it calls `start`.
pub fn run(start: impl FnOnce(Surface) -> App) -> Result<(), LinuxError> {
    let mut backend = Backend::connect()?;
    let mut surface = loop {
        if let Some(surface) = backend.surface() {
            break surface;
        }
        backend.wait(Instant::now() + RETRY)?;
        backend.keep_overlay();
    };
    let mut app = start(surface);

    let mut next_tick = Instant::now();
    loop {
        backend.wait(next_tick)?;
        backend.keep_overlay();
        if let Some(current) = backend.surface()
            && current != surface
        {
            surface = current;
            app.set_surface(surface);
        }
        for input in backend.state.inputs.drain(..) {
            match input {
                Input::Press(at) => app.press(at),
                Input::Drag(to) => app.drag(to),
                Input::Release => app.release(),
            }
        }
        if Instant::now() >= next_tick {
            next_tick = Instant::now() + TICK;
            if app.tick().is_break() {
                return Ok(());
            }
            backend.show(app.sprites())?;
        }
    }
}

/// The connection to the compositor and the overlay on it.
struct Backend {
    queue: EventQueue<State>,
    state: State,
    compositor: WlCompositor,
    shm: WlShm,
    layer_shell: ZwlrLayerShellV1,
    overlay: Option<Overlay>,
    last_attempt: Instant,
}

impl Backend {
    fn connect() -> Result<Self, LinuxError> {
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let handle = queue.handle();
        let compositor = globals.bind(&handle, 4..=6, ())?;
        let shm = globals.bind(&handle, 1..=1, ())?;
        let layer_shell = globals.bind(&handle, 1..=4, ())?;

        let mut state = State::new(globals.bind(&handle, 1..=1, ()).ok());
        for global in globals.contents().clone_list() {
            let (name, version) = (global.name, global.version);
            state.add_global(
                globals.registry(),
                name,
                &global.interface,
                version,
                &handle,
            );
        }
        // Brings the scale of every output before the overlay is made.
        queue.roundtrip(&mut state)?;

        let mut backend = Self {
            queue,
            state,
            compositor,
            shm,
            layer_shell,
            overlay: None,
            last_attempt: Instant::now(),
        };
        if backend.state.has_output() {
            backend.create_overlay();
        }
        Ok(backend)
    }

    /// Handles events until `deadline`, or until some arrived.
    fn wait(&mut self, deadline: Instant) -> Result<(), LinuxError> {
        let sent = match self.queue.flush() {
            Ok(()) => true,
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => false,
            Err(error) => return Err(error.into()),
        };
        // There is no guard when events are already waiting to be handled.
        if let Some(guard) = self.queue.prepare_read() {
            let wanted = if sent {
                PollFlags::IN
            } else {
                PollFlags::IN | PollFlags::OUT
            };
            let timeout = Timespec::try_from(deadline.saturating_duration_since(Instant::now()))
                .expect("a wait is far shorter than a timespec can hold");
            let fd = guard.connection_fd();
            let mut fds = [PollFd::new(&fd, wanted)];
            match poll(&mut fds, Some(&timeout)) {
                Ok(_) | Err(Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
            let readable = PollFlags::IN | PollFlags::ERR | PollFlags::HUP;
            if fds[0].revents().intersects(readable) {
                match guard.read() {
                    Ok(_) => {}
                    Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        self.queue.dispatch_pending(&mut self.state)?;
        Ok(())
    }

    /// Drops an overlay that the compositor closed, and makes a new one as soon
    /// as there is an output for it.
    fn keep_overlay(&mut self) {
        if self.state.closed {
            debug!("the compositor closed the overlay");
            self.overlay = None;
            self.state.reset_overlay();
        }
        let waited = self.last_attempt.elapsed() >= RETRY;
        if self.overlay.is_none() && waited && self.state.has_output() {
            self.create_overlay();
        }
    }

    /// Asks for an overlay. The compositor answers with its size.
    fn create_overlay(&mut self) {
        self.last_attempt = Instant::now();
        let handle = self.queue.handle();
        let surface = self.compositor.create_surface(&handle, ());
        let layer = self.layer_shell.get_layer_surface(
            &surface,
            None,
            Layer::Overlay,
            "batates".to_string(),
            &handle,
            (),
        );
        layer.set_anchor(Anchor::all());
        // Zero keeps the overlay out of the space that panels reserve, so its
        // bottom edge is the floor.
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        surface.commit();
        self.overlay = Some(Overlay {
            layer,
            surface,
            buffers: None,
            shown: Vec::new(),
        });
    }

    /// The overlay as the app sees it, once the compositor gave it a size.
    ///
    /// The input region is made of whole logical points. The pets therefore
    /// keep to a grid of whole points, or some clicks beside them would hit.
    ///
    /// Buffers only have whole scales. At a fractional scale the compositor
    /// shrinks the picture, and the clicks still match it.
    fn surface(&self) -> Option<Surface> {
        let scale = self.state.scale();
        self.state.size.map(|size| Surface {
            size: size * scale,
            // The compositor already leaves out the space that panels take.
            top: 0,
            floor: size.y * scale,
            scale: scale as f32,
            grid: scale,
        })
    }

    /// Shows these sprites, if they are not on the screen already. Does nothing
    /// while the compositor is busy; the next update tries again.
    fn show(&mut self, sprites: Vec<Sprite>) -> io::Result<()> {
        let Some(Surface { size, grid, .. }) = self.surface() else {
            return Ok(());
        };
        let handle = self.queue.handle();
        let Some(overlay) = &mut self.overlay else {
            return Ok(());
        };
        overlay.fit(size, &self.shm, &handle)?;
        let Some(buffers) = &mut overlay.buffers else {
            return Ok(());
        };
        if overlay.shown == sprites {
            return Ok(());
        }
        let area = buffers.area();
        let Some(buffer) = buffers.draw(&sprites) else {
            return Ok(());
        };

        let region = self.compositor.create_region(&handle, ());
        let points = grid as i32;
        for rect in sprites.iter().flat_map(drawn_rects) {
            let (min, size) = (rect.min / points, rect.size() / points);
            region.add(min.x, min.y, size.x, size.y);
        }
        let surface = &overlay.surface;
        surface.set_input_region(Some(&region));
        region.destroy();
        surface.set_buffer_scale(points);
        surface.attach(Some(buffer), 0, 0);
        let changed = if overlay.shown.is_empty() {
            vec![area]
        } else {
            changes(&overlay.shown, &sprites)
        };
        for rect in changed {
            if let Some(rect) = rect.intersection(area) {
                let size = rect.size();
                surface.damage_buffer(rect.min.x, rect.min.y, size.x, size.y);
            }
        }
        surface.commit();
        overlay.shown = sprites;
        Ok(())
    }
}

/// One layer surface and what it shows.
struct Overlay {
    layer: ZwlrLayerSurfaceV1,
    surface: WlSurface,
    buffers: Option<Buffers>,
    /// What the compositor was last asked to show.
    shown: Vec<Sprite>,
}

impl Overlay {
    /// Replaces the buffers if they do not have this size.
    fn fit(&mut self, size: UVec2, shm: &WlShm, queue: &QueueHandle<State>) -> io::Result<()> {
        if self.buffers.as_ref().is_none_or(|old| old.size() != size) {
            self.buffers = Some(Buffers::new(shm, size, queue)?);
            self.shown.clear();
        }
        Ok(())
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.layer.destroy();
        self.surface.destroy();
    }
}
