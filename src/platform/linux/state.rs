//! What the compositor told us, and the answers it expects at once.

use glam::{UVec2, Vec2};
use wayland_client::globals::GlobalListContents;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_output, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_surface, wl_touch,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::ZwlrLayerShellV1, zwlr_layer_surface_v1,
};

use super::buffers::Busy;
use std::sync::atomic::Ordering;

/// The code of the left mouse button, from `linux/input-event-codes.h`.
const BTN_LEFT: u32 = 0x110;

/// The number the registry gives to a seat or an output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobalName(u32);

/// Something the user did to the overlay, in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    Press(Vec2),
    Drag(Vec2),
    Release,
}

/// What holds a press on the overlay. Everything else is ignored meanwhile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grip {
    Pointer(GlobalName),
    Finger { seat: GlobalName, id: i32 },
}

#[derive(Debug)]
struct Seat {
    name: GlobalName,
    seat: wl_seat::WlSeat,
    pointer: Option<wl_pointer::WlPointer>,
    touch: Option<wl_touch::WlTouch>,
    /// Where the pointer is, in logical points.
    pointer_at: Vec2,
}

#[derive(Debug)]
struct Output {
    name: GlobalName,
    output: wl_output::WlOutput,
    scale: u32,
    /// Whether the overlay is on it.
    entered: bool,
}

/// The state that events change.
#[derive(Debug, Default)]
pub struct State {
    seats: Vec<Seat>,
    outputs: Vec<Output>,
    cursor_shapes: Option<WpCursorShapeManagerV1>,
    grip: Option<Grip>,
    /// The output that the overlay entered last.
    home: Option<GlobalName>,
    /// The scale that the compositor asked for by itself.
    preferred_scale: Option<u32>,
    /// Size of the overlay in logical points, once it is known.
    pub size: Option<UVec2>,
    /// The overlay, or the output it was on, is gone.
    pub closed: bool,
    /// What the user did and the app has not seen yet.
    pub inputs: Vec<Input>,
}

impl State {
    /// Without `cursor_shapes`, the compositor chooses the cursor's image.
    pub fn new(cursor_shapes: Option<WpCursorShapeManagerV1>) -> Self {
        Self {
            cursor_shapes,
            ..Self::default()
        }
    }

    /// Starts to use a seat or an output. Ignores every other global.
    pub fn add_global(
        &mut self,
        registry: &wl_registry::WlRegistry,
        name: u32,
        interface: &str,
        version: u32,
        queue: &QueueHandle<Self>,
    ) {
        let id = GlobalName(name);
        if interface == wl_seat::WlSeat::interface().name {
            self.seats.push(Seat {
                name: id,
                seat: registry.bind(name, version.min(7), queue, id),
                pointer: None,
                touch: None,
                pointer_at: Vec2::ZERO,
            });
        } else if interface == wl_output::WlOutput::interface().name {
            self.outputs.push(Output {
                name: id,
                output: registry.bind(name, version.min(4), queue, id),
                scale: 1,
                entered: false,
            });
        }
    }

    fn remove_global(&mut self, name: GlobalName) {
        if let Some(index) = self.seats.iter().position(|seat| seat.name == name) {
            let mut seat = self.seats.remove(index);
            seat.set_pointer(None);
            seat.set_touch(None);
            if seat.seat.version() >= 5 {
                seat.seat.release();
            }
            self.let_go_if(|grip| grip.seat() == name);
        }
        if let Some(index) = self.outputs.iter().position(|output| output.name == name) {
            // Sway does not always close the overlays of a removed output.
            self.closed |= self.home == Some(name);
            let output = self.outputs.remove(index).output;
            if output.version() >= 3 {
                output.release();
            }
        }
    }

    /// Whether there is any screen to put the overlay on.
    pub fn has_output(&self) -> bool {
        !self.outputs.is_empty()
    }

    /// Forgets everything about an overlay that no longer exists.
    pub fn reset_overlay(&mut self) {
        self.size = None;
        self.closed = false;
        self.preferred_scale = None;
        self.home = None;
        for output in &mut self.outputs {
            output.entered = false;
        }
        self.let_go_if(|_| true);
    }

    /// Screen pixels per logical point.
    pub fn scale(&self) -> u32 {
        let outputs = self.outputs.iter().map(|o| (o.scale, o.entered));
        buffer_scale(self.preferred_scale, outputs)
    }

    fn to_screen(&self, x: f64, y: f64) -> Vec2 {
        Vec2::new(x as f32, y as f32) * self.scale() as f32
    }

    fn seat(&mut self, name: GlobalName) -> Option<&mut Seat> {
        self.seats.iter_mut().find(|seat| seat.name == name)
    }

    fn press(&mut self, grip: Grip, at: Vec2) {
        if self.grip.is_none() {
            self.grip = Some(grip);
            self.inputs.push(Input::Press(at));
        }
    }

    fn drag(&mut self, grip: Grip, to: Vec2) {
        if self.grip == Some(grip) {
            self.inputs.push(Input::Drag(to));
        }
    }

    /// Ends the current press if `ends` says so about what holds it. A pet must
    /// never stay in a hand that is gone.
    fn let_go_if(&mut self, ends: impl FnOnce(Grip) -> bool) {
        if self.grip.is_some_and(ends) {
            self.grip = None;
            self.inputs.push(Input::Release);
        }
    }
}

impl Grip {
    fn seat(self) -> GlobalName {
        match self {
            Self::Pointer(seat) | Self::Finger { seat, .. } => seat,
        }
    }
}

impl Seat {
    fn set_pointer(&mut self, pointer: Option<wl_pointer::WlPointer>) {
        if let Some(old) = std::mem::replace(&mut self.pointer, pointer)
            && old.version() >= 3
        {
            old.release();
        }
    }

    fn set_touch(&mut self, touch: Option<wl_touch::WlTouch>) {
        if let Some(old) = std::mem::replace(&mut self.touch, touch)
            && old.version() >= 3
        {
            old.release();
        }
    }
}

/// Screen pixels per logical point, from what the compositor prefers or else
/// from the `(scale, entered)` of each output.
///
/// An overlay that has not entered any output yet assumes the sharpest one.
fn buffer_scale(preferred: Option<u32>, outputs: impl Iterator<Item = (u32, bool)> + Clone) -> u32 {
    let entered = outputs.clone().filter(|(_, entered)| *entered);
    let sharpest = |(scale, _)| scale;
    preferred
        .or_else(|| entered.map(sharpest).max())
        .or_else(|| outputs.map(sharpest).max())
        .unwrap_or(1)
}

/// A scale as sent by the compositor. Anything unusable counts as 1.
fn valid_scale(scale: i32) -> u32 {
    u32::try_from(scale).unwrap_or(1).max(1)
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => state.add_global(registry, name, &interface, version, queue),
            wl_registry::Event::GlobalRemove { name } => state.remove_global(GlobalName(name)),
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, GlobalName> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        name: &GlobalName,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Scale { factor } = event
            && let Some(output) = state.outputs.iter_mut().find(|o| o.name == *name)
        {
            output.scale = valid_scale(factor);
        }
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_surface::WlSurface,
        event: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let (output, entered) = match event {
            wl_surface::Event::PreferredBufferScale { factor } => {
                state.preferred_scale = Some(valid_scale(factor));
                return;
            }
            wl_surface::Event::Enter { output } => (output, true),
            wl_surface::Event::Leave { output } => (output, false),
            _ => return,
        };
        if let Some(known) = state.outputs.iter_mut().find(|o| o.output == output) {
            known.entered = entered;
            if entered {
                state.home = Some(known.name);
            }
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        state: &mut Self,
        surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                surface.ack_configure(serial);
                // A zero leaves the size to the client. The overlay is
                // anchored to all edges, so a real size always follows.
                if width > 0 && height > 0 {
                    state.size = Some(UVec2::new(width, height));
                }
            }
            zwlr_layer_surface_v1::Event::Closed => state.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, GlobalName> for State {
    fn event(
        state: &mut Self,
        proxy: &wl_seat::WlSeat,
        event: wl_seat::Event,
        name: &GlobalName,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };
        let Some(seat) = state.seat(*name) else {
            return;
        };
        let has_pointer = capabilities.contains(wl_seat::Capability::Pointer);
        if has_pointer != seat.pointer.is_some() {
            seat.set_pointer(has_pointer.then(|| proxy.get_pointer(queue, *name)));
        }
        let has_touch = capabilities.contains(wl_seat::Capability::Touch);
        if has_touch != seat.touch.is_some() {
            seat.set_touch(has_touch.then(|| proxy.get_touch(queue, *name)));
        }
        state.let_go_if(|grip| {
            grip.seat() == *name
                && match grip {
                    Grip::Pointer(_) => !has_pointer,
                    Grip::Finger { .. } => !has_touch,
                }
        });
    }
}

impl Dispatch<wl_pointer::WlPointer, GlobalName> for State {
    fn event(
        state: &mut Self,
        pointer: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        name: &GlobalName,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let grip = Grip::Pointer(*name);
        let (x, y) = match event {
            wl_pointer::Event::Enter {
                serial,
                surface_x,
                surface_y,
                ..
            } => {
                // Every client must choose the cursor for its own surface.
                if let Some(shapes) = &state.cursor_shapes {
                    let device = shapes.get_pointer(pointer, queue, ());
                    device.set_shape(serial, Shape::Default);
                    device.destroy();
                }
                (surface_x, surface_y)
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => (surface_x, surface_y),
            wl_pointer::Event::Button {
                button: BTN_LEFT,
                state: WEnum::Value(button),
                ..
            } => {
                let Some(at) = state.seat(*name).map(|seat| seat.pointer_at) else {
                    return;
                };
                match button {
                    wl_pointer::ButtonState::Pressed => state.press(grip, at),
                    _ => state.let_go_if(|held| held == grip),
                }
                return;
            }
            // While a button is down, the pointer only leaves when the
            // compositor ends the press without reporting a release.
            wl_pointer::Event::Leave { .. } => {
                state.let_go_if(|held| held == grip);
                return;
            }
            _ => return,
        };
        let at = state.to_screen(x, y);
        if let Some(seat) = state.seat(*name) {
            seat.pointer_at = at;
        }
        state.drag(grip, at);
    }
}

impl Dispatch<wl_touch::WlTouch, GlobalName> for State {
    fn event(
        state: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        name: &GlobalName,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let finger = |id| Grip::Finger { seat: *name, id };
        match event {
            wl_touch::Event::Down { id, x, y, .. } => {
                let at = state.to_screen(x, y);
                state.press(finger(id), at);
            }
            wl_touch::Event::Motion { id, x, y, .. } => {
                let to = state.to_screen(x, y);
                state.drag(finger(id), to);
            }
            wl_touch::Event::Up { id, .. } => state.let_go_if(|grip| grip == finger(id)),
            wl_touch::Event::Cancel => {
                state.let_go_if(|grip| matches!(grip, Grip::Finger { seat, .. } if seat == *name))
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, Busy> for State {
    fn event(
        _: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        busy: &Busy,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            busy.store(false, Ordering::Relaxed);
        }
    }
}

delegate_noop!(State: wl_compositor::WlCompositor);
delegate_noop!(State: wl_region::WlRegion);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: wl_shm_pool::WlShmPool);
delegate_noop!(State: ZwlrLayerShellV1);
delegate_noop!(State: WpCursorShapeManagerV1);
delegate_noop!(State: WpCursorShapeDeviceV1);

#[cfg(test)]
mod tests {
    use super::*;

    const SEAT: GlobalName = GlobalName(1);
    const POINTER: Grip = Grip::Pointer(SEAT);
    const FINGER: Grip = Grip::Finger { seat: SEAT, id: 0 };
    const SECOND_FINGER: Grip = Grip::Finger { seat: SEAT, id: 1 };

    #[test]
    fn the_scale_follows_the_best_source() {
        let outputs = [(1, true), (3, false), (2, true)];
        let scale =
            |preferred, outputs: &[(u32, bool)]| buffer_scale(preferred, outputs.iter().copied());
        assert_eq!(scale(Some(4), &outputs), 4, "the compositor knows best");
        assert_eq!(scale(None, &outputs), 2, "then the outputs it is on");
        assert_eq!(scale(None, &[(1, false), (3, false)]), 3);
        assert_eq!(scale(None, &[]), 1);
    }

    #[test]
    fn a_scale_is_at_least_one() {
        assert_eq!([-1, 0, 1, 2].map(valid_scale), [1, 1, 1, 2]);
    }

    #[test]
    fn one_press_at_a_time() {
        let mut state = State::default();
        state.press(FINGER, Vec2::ZERO);
        state.press(SECOND_FINGER, Vec2::ONE);
        state.press(POINTER, Vec2::ONE);
        state.drag(SECOND_FINGER, Vec2::ONE);
        state.let_go_if(|grip| grip == SECOND_FINGER);
        state.drag(FINGER, Vec2::Y);
        state.let_go_if(|grip| grip == FINGER);
        state.let_go_if(|grip| grip == FINGER);
        assert_eq!(
            state.inputs,
            [
                Input::Press(Vec2::ZERO),
                Input::Drag(Vec2::Y),
                Input::Release
            ]
        );
    }

    #[test]
    fn a_removed_overlay_lets_go() {
        let mut state = State::default();
        state.press(POINTER, Vec2::ZERO);
        state.reset_overlay();
        assert_eq!(state.inputs, [Input::Press(Vec2::ZERO), Input::Release]);
        state.reset_overlay();
        assert_eq!(state.inputs.len(), 2, "there is nothing left to let go of");
    }
}
