//! The Windows backend: a layered window over the primary monitor.
//!
//! The window is drawn with `UpdateLayeredWindowIndirect` and per-pixel alpha.
//! For such a window, Windows itself sends the mouse to the window below
//! wherever the alpha is 0, so clicks reach the overlay only on drawn pixels.
//!
//! This backend is compiled and linted, but it has not been run on hardware.

use glam::{IVec2, UVec2, Vec2};
use log::warn;
use std::cell::RefCell;
use std::io::Error;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC,
    HGDIOBJ, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, ReleaseCapture, SetCapture, VK_LBUTTON, VK_RBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, MSG, PostQuitMessage,
    RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SM_SWAPBUTTON, SPI_GETWORKAREA, SW_SHOWNOACTIVATE,
    SetTimer, SetWindowLongPtrW, ShowWindow, SystemParametersInfoW, TranslateMessage, ULW_ALPHA,
    UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect, WM_CAPTURECHANGED, WM_CLOSE,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_SETTINGCHANGE,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows_sys::core::w;

use crate::app::{App, TICK};
use crate::core::kind::{CANVAS, Sprite};
use crate::core::screen::Surface;

/// The DPI that Windows calls a scale of 100%.
const BASE_DPI: f32 = 96.0;

/// Shows the pets until the app quits.
pub fn run(start: impl FnOnce(Surface) -> App) -> Result<(), Error> {
    // SAFETY: takes no pointers to our memory. It runs before any window exists.
    if unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } == 0 {
        return Err(Error::last_os_error());
    }

    let window = Window::new()?;
    let mut surface = window.surface()?;
    let mut canvas = Canvas::new(surface.size)?;
    let mut app = start(surface);
    let mut shown = app.sprites();
    canvas.draw(&shown);
    window.update(&canvas, None)?;
    window.show()?;

    let mut elsewhere = ElsewhereClicks::default();
    while dispatch_message()? {
        for event in window.take_events() {
            match event {
                Event::Press(at) => {
                    elsewhere.overlay_pressed = true;
                    app.press(at);
                }
                Event::Drag(to) => app.drag(to),
                Event::Release => app.release(),
                Event::ScreenChanged => {
                    let changed = window.surface()?;
                    if changed == surface {
                        continue;
                    }
                    surface = changed;
                    canvas = Canvas::new(surface.size)?;
                    app.set_surface(surface);
                    shown = app.sprites();
                    canvas.draw(&shown);
                    window.update(&canvas, None)?;
                }
                Event::Tick => {
                    if let Some(x) = elsewhere.poll(surface.size) {
                        app.click_elsewhere(x);
                    }
                    if app.tick().is_break() {
                        return Ok(());
                    }
                    let sprites = app.sprites();
                    if sprites == shown {
                        continue;
                    }
                    let dirty = Area::around(shown.iter().chain(&sprites)).clip(surface.size);
                    shown = sprites;
                    canvas.clear(dirty);
                    canvas.draw(&shown);
                    if let Err(error) = window.update(&canvas, Some(dirty)) {
                        warn!("could not update the overlay: {error}");
                    }
                }
            }
        }
    }
    Ok(())
}

/// Waits for one message and handles it. Returns false when the app must quit.
fn dispatch_message() -> Result<bool, Error> {
    let mut message = MSG::default();
    // SAFETY: `message` is a valid, exclusively borrowed MSG.
    match unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } {
        -1 => Err(Error::last_os_error()),
        0 => Ok(false),
        _ => {
            // SAFETY: `message` was just filled in by the system.
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            Ok(true)
        }
    }
}

/// What the window procedure tells the main loop. Positions are in pixels from
/// the overlay's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Event {
    Tick,
    Press(Vec2),
    Drag(Vec2),
    Release,
    ScreenChanged,
}

/// Events that wait for the main loop. The window procedure only writes here,
/// because Windows can call it again while it is still running.
#[derive(Default)]
struct Inbox(RefCell<Vec<Event>>);

impl Inbox {
    /// Ticks do not pile up while a menu blocks the main loop.
    fn push(&self, event: Event) {
        let mut events = self.0.borrow_mut();
        if event != Event::Tick || events.last() != Some(&Event::Tick) {
            events.push(event);
        }
    }
}

struct Window {
    handle: HWND,
    /// Boxed, because the window holds a pointer to it.
    inbox: Box<Inbox>,
}

impl Window {
    /// Creates the overlay, which stays hidden until [`Self::show`].
    fn new() -> Result<Self, Error> {
        let class = w!("Batates");
        // SAFETY: a null name asks for the handle of this program.
        let instance = unsafe { GetModuleHandleW(null()) };
        let description = WNDCLASSW {
            lpfnWndProc: Some(window_procedure),
            hInstance: instance,
            // SAFETY: a null instance selects the predefined system cursors.
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            lpszClassName: class,
            ..Default::default()
        };
        // SAFETY: `description` is complete, and its strings are static.
        if unsafe { RegisterClassW(&description) } == 0 {
            return Err(Error::last_os_error());
        }

        // The first update sets the real size.
        // SAFETY: the class was registered above, and the strings are static.
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                w!("Batates"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if handle.is_null() {
            return Err(Error::last_os_error());
        }

        let window = Self {
            handle,
            inbox: Box::default(),
        };
        let inbox: *const Inbox = &*window.inbox;
        // SAFETY: the inbox outlives the window, because `drop` destroys the
        // window before the fields are freed.
        unsafe { SetWindowLongPtrW(handle, GWLP_USERDATA, inbox as isize) };
        Ok(window)
    }

    /// Shows the overlay without activating it, and starts the ticks.
    fn show(&self) -> Result<(), Error> {
        // SAFETY: the window is alive, and the timer reports to its procedure.
        let timer = unsafe {
            ShowWindow(self.handle, SW_SHOWNOACTIVATE);
            SetTimer(self.handle, 1, TICK.as_millis() as u32, None)
        };
        if timer == 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }

    fn take_events(&self) -> Vec<Event> {
        self.inbox.0.take()
    }

    /// The primary monitor, whose top-left corner is always at (0, 0).
    fn surface(&self) -> Result<Surface, Error> {
        let mut work_area = RECT::default();
        // SAFETY: this query writes one RECT to the given address.
        let found =
            unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work_area).cast(), 0) };
        if found == 0 {
            return Err(Error::last_os_error());
        }
        // SAFETY: plain queries. The window is alive.
        let (width, height, dpi) = unsafe {
            (
                GetSystemMetrics(SM_CXSCREEN),
                GetSystemMetrics(SM_CYSCREEN),
                GetDpiForWindow(self.handle),
            )
        };
        Ok(Surface {
            size: IVec2::new(width, height).max(IVec2::ONE).as_uvec2(),
            top: work_area.top.clamp(0, height.max(1)) as u32,
            floor: work_area.bottom.clamp(1, height.max(1)) as u32,
            scale: dpi as f32 / BASE_DPI,
            grid: 1,
        })
    }

    /// Puts the canvas on screen. `None` updates all of it, and is required
    /// after a change of size.
    fn update(&self, canvas: &Canvas, dirty: Option<Area>) -> Result<(), Error> {
        let origin = POINT::default();
        let size = SIZE {
            cx: canvas.size.x as i32,
            cy: canvas.size.y as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let dirty = dirty.map(|area| RECT {
            left: area.min.x,
            top: area.min.y,
            right: area.max.x,
            bottom: area.max.y,
        });
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: null_mut(),
            pptDst: &origin,
            psize: &size,
            hdcSrc: canvas.context,
            pptSrc: &origin,
            crKey: 0,
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: dirty.as_ref().map_or(null(), |rect| rect),
        };
        // SAFETY: the window and the canvas are alive, and every pointer in
        // `info` refers to a local that outlives the call.
        if unsafe { UpdateLayeredWindowIndirect(self.handle, &info) } == 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: this thread created the window. This also ends its timer.
        unsafe { DestroyWindow(self.handle) };
    }
}

/// Turns messages into [`Event`]s. Windows turns touches into the same mouse
/// messages.
///
/// The end of the capture is the only source of [`Event::Release`]. It comes
/// exactly once per capture, also when the system takes the capture away.
unsafe extern "system" fn window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the value is null, or the pointer that `Window::new` stored,
    // which is valid for as long as the window exists.
    let inbox = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Inbox).as_ref() };
    let Some(inbox) = inbox else {
        // SAFETY: passes on the arguments of this call.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    match message {
        WM_TIMER => inbox.push(Event::Tick),
        WM_LBUTTONDOWN => {
            // SAFETY: `window` belongs to this thread.
            unsafe { SetCapture(window) };
            inbox.push(Event::Press(position(lparam)));
        }
        // SAFETY: a plain query.
        WM_MOUSEMOVE if unsafe { GetCapture() } == window => {
            inbox.push(Event::Drag(position(lparam)));
        }
        WM_LBUTTONUP => {
            // SAFETY: takes no arguments. It sends WM_CAPTURECHANGED.
            unsafe { ReleaseCapture() };
        }
        WM_CAPTURECHANGED => inbox.push(Event::Release),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => inbox.push(Event::ScreenChanged),
        // SAFETY: takes no pointers.
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        // SAFETY: passes on the arguments of this call.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

/// The pointer position in a mouse message: two signed 16-bit numbers, because
/// a captured pointer can leave the window.
fn position(lparam: LPARAM) -> Vec2 {
    let x = lparam as u16 as i16;
    let y = (lparam >> 16) as u16 as i16;
    Vec2::new(f32::from(x), f32::from(y))
}

/// Finds clicks that went to other windows. The button is read once per tick,
/// so a click that is shorter than a tick can be missed.
#[derive(Default)]
struct ElsewhereClicks {
    was_down: bool,
    /// Whether the overlay got a press since the last poll.
    overlay_pressed: bool,
}

impl ElsewhereClicks {
    /// The x position of a new press outside the pets, on the primary monitor.
    fn poll(&mut self, screen: UVec2) -> Option<f32> {
        // The key state is about the physical button, which the user can swap.
        // SAFETY: plain queries.
        let down = unsafe {
            let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
            let button = if swapped { VK_RBUTTON } else { VK_LBUTTON };
            // The sign bit says that the button is down now.
            GetAsyncKeyState(i32::from(button)) < 0
        };
        let pressed = down && !self.was_down && !self.overlay_pressed;
        self.was_down = down;
        self.overlay_pressed = false;
        if !pressed {
            return None;
        }

        let mut at = POINT::default();
        // SAFETY: `at` is a valid, exclusively borrowed POINT. The call fails
        // while the lock screen is up.
        let found = unsafe { GetCursorPos(&mut at) } != 0;
        let inside = (0..screen.x as i32).contains(&at.x) && (0..screen.y as i32).contains(&at.y);
        (found && inside).then_some(at.x as f32)
    }
}

/// A rectangle of pixels. `max` is just outside of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    min: IVec2,
    max: IVec2,
}

impl Area {
    /// The smallest area that holds all these sprites.
    fn around<'a>(sprites: impl Iterator<Item = &'a Sprite>) -> Self {
        sprites
            .map(|sprite| Self {
                min: sprite.origin,
                max: sprite.origin + IVec2::splat((CANVAS * sprite.zoom) as i32),
            })
            .reduce(|a, b| Self {
                min: a.min.min(b.min),
                max: a.max.max(b.max),
            })
            .unwrap_or(Self {
                min: IVec2::ZERO,
                max: IVec2::ZERO,
            })
    }

    /// The part inside an image of this size. Empty if there is none.
    fn clip(self, size: UVec2) -> Self {
        let size = size.as_ivec2();
        let min = self.min.clamp(IVec2::ZERO, size);
        Self {
            min,
            max: self.max.clamp(min, size),
        }
    }
}

/// A pixel as layered windows need it: blue, green, red and alpha, with the
/// colours already multiplied by the alpha.
type Pixel = [u8; 4];

/// The image of the whole overlay, in memory that GDI can read.
struct Canvas {
    size: UVec2,
    context: HDC,
    bitmap: HBITMAP,
    /// What the context held before the bitmap.
    previous: HGDIOBJ,
    pixels: *mut Pixel,
}

impl Canvas {
    /// Creates a fully transparent image.
    fn new(size: UVec2) -> Result<Self, Error> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.x as i32,
                // Negative: the first row is the top one.
                biHeight: -(size.y as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a null context asks for one that matches the screen.
        let context = unsafe { CreateCompatibleDC(null_mut()) };
        if context.is_null() {
            return Err(Error::last_os_error());
        }
        let mut pixels = null_mut();
        // SAFETY: `info` describes a 32-bit image, and `pixels` receives the
        // address of its memory. Windows allocates it and fills it with zeros.
        let bitmap =
            unsafe { CreateDIBSection(context, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0) };
        if bitmap.is_null() {
            let error = Error::last_os_error();
            // SAFETY: the context was created above and is not used again.
            unsafe { DeleteDC(context) };
            return Err(error);
        }
        Ok(Self {
            size,
            context,
            bitmap,
            // SAFETY: both handles were created above.
            previous: unsafe { SelectObject(context, bitmap) },
            pixels: pixels.cast(),
        })
    }

    fn pixels(&mut self) -> &mut [Pixel] {
        let length = self.size.x as usize * self.size.y as usize;
        // SAFETY: the bitmap holds `length` pixels of 4 bytes until `drop`, and
        // `&mut self` makes this the only access. GDI never draws into it.
        unsafe { std::slice::from_raw_parts_mut(self.pixels, length) }
    }

    fn clear(&mut self, area: Area) {
        let width = self.size.x;
        clear(self.pixels(), width, area);
    }

    fn draw(&mut self, sprites: &[Sprite]) {
        let size = self.size;
        for sprite in sprites {
            draw(self.pixels(), size, sprite);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: `new` created these handles. A bitmap can only be deleted
        // after its context has let go of it.
        unsafe {
            SelectObject(self.context, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.context);
        }
    }
}

/// Makes an area transparent. It must lie inside the image.
fn clear(pixels: &mut [Pixel], width: u32, area: Area) {
    for y in area.min.y..area.max.y {
        let row = y as usize * width as usize;
        pixels[row + area.min.x as usize..row + area.max.x as usize].fill([0; 4]);
    }
}

/// Draws the part of a sprite that is inside an image of this size.
fn draw(pixels: &mut [Pixel], size: UVec2, sprite: &Sprite) {
    let zoom = sprite.zoom as i32;
    for y in 0..CANVAS {
        for x in 0..CANVAS {
            let color = sprite.strip.pixel(sprite.frame, sprite.mirrored, x, y);
            if color[3] == 0 {
                continue;
            }
            let min = sprite.origin + IVec2::new(x as i32, y as i32) * zoom;
            let block = Area {
                min,
                max: min + IVec2::splat(zoom),
            }
            .clip(size);
            for y in block.min.y..block.max.y {
                let row = y as usize * size.x as usize;
                for pixel in &mut pixels[row + block.min.x as usize..row + block.max.x as usize] {
                    *pixel = blend(*pixel, color);
                }
            }
        }
    }
}

/// Lays an RGBA colour with straight alpha over a pixel.
fn blend(below: Pixel, [r, g, b, a]: [u8; 4]) -> Pixel {
    let alpha = u32::from(a);
    let mix = |below: u8, color: u8| {
        ((u32::from(color) * alpha + u32::from(below) * (255 - alpha) + 127) / 255) as u8
    };
    [
        mix(below[0], b),
        mix(below[1], g),
        mix(below[2], r),
        mix(below[3], 255),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::kind::Strip;
    use std::sync::Arc;

    /// One frame that is solid red everywhere.
    fn sprite(origin: IVec2, zoom: u32) -> Sprite {
        let rgba = [255, 0, 0, 255].repeat((CANVAS * CANVAS) as usize);
        Sprite {
            strip: Arc::new(Strip::new(CANVAS, CANVAS, rgba).expect("the strip is one frame")),
            frame: 0,
            mirrored: false,
            origin,
            zoom,
        }
    }

    #[test]
    fn a_solid_colour_covers_what_is_below() {
        assert_eq!(blend([9, 9, 9, 255], [1, 2, 3, 255]), [3, 2, 1, 255]);
    }

    #[test]
    fn a_clear_colour_changes_nothing() {
        assert_eq!(blend([9, 8, 7, 200], [1, 2, 3, 0]), [9, 8, 7, 200]);
    }

    #[test]
    fn a_half_clear_colour_mixes_and_stays_premultiplied() {
        assert_eq!(blend([0; 4], [255, 255, 255, 128]), [128; 4]);
        assert_eq!(
            blend([255, 255, 255, 255], [0, 0, 0, 128]),
            [127, 127, 127, 255]
        );
    }

    #[test]
    fn a_sprite_is_cut_off_at_the_edges() {
        let size = UVec2::new(10, 10);
        let mut pixels = vec![[0; 4]; 100];
        draw(&mut pixels, size, &sprite(IVec2::new(-95 * 3, 8), 3));
        let drawn: Vec<_> = (0..100).filter(|i| pixels[*i] != [0; 4]).collect();
        assert_eq!(drawn, [80, 81, 82, 90, 91, 92]);
    }

    #[test]
    fn clearing_the_area_of_a_sprite_removes_it() {
        let size = UVec2::new(200, 120);
        let mut pixels = vec![[0; 4]; (size.x * size.y) as usize];
        let sprite = sprite(IVec2::new(150, -20), 1);
        draw(&mut pixels, size, &sprite);
        assert!(pixels.iter().any(|pixel| *pixel != [0; 4]));
        clear(
            &mut pixels,
            size.x,
            Area::around([&sprite].into_iter()).clip(size),
        );
        assert!(pixels.iter().all(|pixel| *pixel == [0; 4]));
    }

    #[test]
    fn an_area_outside_the_image_is_empty() {
        for origin in [IVec2::splat(-500), IVec2::splat(500)] {
            let sprite = sprite(origin, 1);
            let area = Area::around([&sprite].into_iter()).clip(UVec2::splat(100));
            assert!(area.min.cmpeq(area.max).any(), "{area:?}");
        }
    }

    #[test]
    fn positions_can_be_negative() {
        let lparam = ((-7_i16 as u16 as isize) << 16) | (-3_i16 as u16 as isize);
        assert_eq!(position(lparam), Vec2::new(-3.0, -7.0));
    }
}
