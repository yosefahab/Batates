//! The macOS backend: a transparent panel over the primary screen, with one view
//! per pet.
//!
//! The window server sends a click on a transparent pixel to the window below.
//! Measured on macOS 27, four things must hold for that to be exact:
//!
//! - `ignoresMouseEvents` was never set on the window. Either value replaces the
//!   choice per pixel with one for the whole window.
//! - Each pet is the content of a view's own layer. A layer that the app adds by
//!   itself counts as solid, including its transparent pixels.
//! - The views are flipped. In others the server looks one row of the image too
//!   high.
//! - The outermost row of each image is empty, because the server skips the
//!   outermost points of a layer.

use block2::RcBlock;
use glam::{UVec2, Vec2};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSEvent,
    NSEventMask, NSEventModifierFlags, NSEventType, NSPanel, NSScreen, NSStatusWindowLevel, NSView,
    NSViewLayerContentsRedrawPolicy, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CFData, CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes, NSTimer};
use objc2_quartz_core::{CATransaction, kCAFilterNearest};
use std::cell::RefCell;
use std::sync::Arc;
use thiserror::Error;

use crate::app::{App, TICK};
use crate::core::kind::{CANVAS, Sprite, Strip};
use crate::core::screen::Surface;

/// Why the overlay could not be shown.
#[derive(Debug, Error)]
pub enum OverlayError {
    #[error("no screen is connected")]
    NoScreen,
}

/// Shows the pets until the app quits.
pub fn run(start: impl FnOnce(Surface) -> App) -> Result<(), OverlayError> {
    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    let application = NSApplication::sharedApplication(mtm);
    application.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    application.finishLaunching();

    let place = Place::primary(mtm).ok_or(OverlayError::NoScreen)?;
    let view = OverlayView::new(mtm, start(place.surface()), place);
    let panel = overlay_panel(mtm, place.frame);
    panel.setContentView(Some(&view));
    view.draw();
    panel.orderFrontRegardless();

    let ticker = {
        let (view, panel) = (view.clone(), panel.clone());
        RcBlock::new(move |_| view.tick(&panel))
    };
    // SAFETY: the block only touches main-thread objects, and the timer runs on
    // the main run loop.
    let timer =
        unsafe { NSTimer::timerWithTimeInterval_repeats_block(TICK.as_secs_f64(), true, &ticker) };
    // The common modes include the one that runs while a menu is open.
    // SAFETY: the timer was just created and belongs to no other run loop.
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };

    let on_click = {
        let view = view.clone();
        RcBlock::new(move |_| view.clicked_elsewhere())
    };
    // Reports only events that went to other apps. Touches on other apps are not
    // among them: AppKit keeps touches, and the clicks it makes from them, inside
    // the touched app.
    let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
        NSEventMask::LeftMouseDown,
        &on_click,
    );

    application.run();

    timer.invalidate();
    if let Some(monitor) = monitor {
        // SAFETY: this is the object that adding the monitor returned.
        unsafe { NSEvent::removeMonitor(&monitor) };
    }
    panel.close();
    Ok(())
}

/// Creates the window. Clicking it does not take the focus from another app.
fn overlay_panel(mtm: MainThreadMarker, frame: CGRect) -> Retained<NSPanel> {
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        frame,
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: `Retained` owns the panel, so closing it must not release it.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setOpaque(false);
    panel.setHasShadow(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHidesOnDeactivate(false);
    panel.setLevel(NSStatusWindowLevel);
    panel.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces);
    panel
}

/// Where the overlay is, in points. As everywhere in AppKit, the screen's y grows
/// upwards.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    frame: CGRect,
    /// The bottom edge of the menu bar, or the top of the screen without one.
    top: f64,
    /// The top edge of the Dock, or the bottom of the screen without one.
    floor: f64,
    scale: f64,
}

impl Place {
    /// The screen with the menu bar.
    fn primary(mtm: MainThreadMarker) -> Option<Self> {
        let screen = NSScreen::screens(mtm).firstObject()?;
        Some(Self {
            frame: screen.frame(),
            top: screen.visibleFrame().origin.y + screen.visibleFrame().size.height,
            floor: screen.visibleFrame().origin.y,
            scale: screen.backingScaleFactor(),
        })
    }

    fn surface(&self) -> Surface {
        let CGSize { width, height } = self.frame.size;
        let pixels = |points: f64| (points * self.scale).round() as u32;
        let from_top = |y: f64| pixels(height - (y - self.frame.origin.y));
        Surface {
            size: UVec2::new(pixels(width), pixels(height)),
            top: from_top(self.top),
            floor: from_top(self.floor),
            scale: self.scale as f32,
            // The window server decides clicks in whole points.
            grid: self.scale.round() as u32,
        }
    }

    /// Converts a point of the window to screen pixels.
    fn to_pixels(self, point: CGPoint) -> Vec2 {
        let y = self.frame.size.height - point.y;
        Vec2::new((point.x * self.scale) as f32, (y * self.scale) as f32)
    }

    /// The part of the flipped window that a sprite's image takes up, with its
    /// [`MARGIN`].
    fn image_frame(&self, sprite: &Sprite) -> CGRect {
        let points = |pixels: i32| f64::from(pixels) / self.scale;
        let zoom = sprite.zoom as i32;
        CGRect {
            origin: CGPoint {
                x: points(sprite.origin.x),
                y: points(sprite.origin.y - MARGIN as i32 * zoom),
            },
            size: CGSize {
                width: points(CANVAS as i32 * zoom),
                height: points(IMAGE_HEIGHT as i32 * zoom),
            },
        }
    }
}

/// Empty rows above and below the frames in an image.
const MARGIN: u32 = 1;

const IMAGE_HEIGHT: u32 = CANVAS + 2 * MARGIN;

/// One pet on screen: its view and the sprite that the view shows.
struct PetView {
    view: Retained<FlippedView>,
    shown: Option<Sprite>,
}

/// A strip as a system image. If it is mirrored, each frame is mirrored in place.
struct StripImage {
    strip: Arc<Strip>,
    mirrored: bool,
    image: CFRetained<CGImage>,
}

/// The state behind [`OverlayView`].
struct Overlay {
    app: App,
    place: Place,
    pets: Vec<PetView>,
    images: Vec<StripImage>,
}

define_class!(
    /// The view that draws the pets and receives the clicks on them.
    // SAFETY: NSView has no special rules for subclasses, and this type does
    // not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Overlay>]
    struct OverlayView;

    unsafe impl NSObjectProtocol for OverlayView {}

    impl OverlayView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// Takes the clicks on the pets, which are views inside this one.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: CGPoint) -> *const NSView {
            let this: &NSView = self;
            this
        }

        /// The click that would only focus another window also counts here.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.pointer(event, App::press);
        }

        /// Uses the position of the event, not its deltas: with a finger the
        /// deltas leave out the first part of the movement.
        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.pointer(event, App::drag);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.pointer(event, |app, _| app.release());
        }
    }
);

define_class!(
    /// A view whose y grows downwards.
    // SAFETY: NSView has no special rules for subclasses, and this type does
    // not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl OverlayView {
    fn new(mtm: MainThreadMarker, app: App, place: Place) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RefCell::new(Overlay {
            app,
            place,
            pets: Vec::new(),
            images: Vec::new(),
        }));
        // SAFETY: `init` is an initializer of NSView without extra rules.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setWantsLayer(true);
        this
    }

    fn pointer(&self, event: &NSEvent, action: impl FnOnce(&mut App, Vec2)) {
        {
            let mut overlay = self.ivars().borrow_mut();
            let at = overlay.place.to_pixels(event.locationInWindow());
            action(&mut overlay.app, at);
        }
        self.draw();
    }

    fn clicked_elsewhere(&self) {
        let mut overlay = self.ivars().borrow_mut();
        let x = NSEvent::mouseLocation().x - overlay.place.frame.origin.x;
        let x = (x * overlay.place.scale) as f32;
        overlay.app.click_elsewhere(x);
    }

    fn tick(&self, panel: &NSPanel) {
        // While no screen is connected, the pets keep the last one.
        if let Some(place) = Place::primary(self.mtm())
            && place != self.ivars().borrow().place
        {
            let mut overlay = self.ivars().borrow_mut();
            overlay.place = place;
            overlay.app.set_surface(place.surface());
            // Every view's position depends on the size of the window.
            overlay.pets.iter_mut().for_each(|pet| pet.shown = None);
            drop(overlay);
            panel.setFrame_display(place.frame, true);
        }

        let flow = self.ivars().borrow_mut().app.tick();
        if flow.is_break() {
            stop(self.mtm());
        } else {
            self.draw();
        }
    }

    /// Brings the pets' views up to date with the sprites.
    fn draw(&self) {
        self.ivars().borrow_mut().draw(self);
    }
}

impl Overlay {
    fn draw(&mut self, root: &NSView) {
        let sprites = self.app.sprites();
        let shown = self.pets.iter().map(|pet| pet.shown.as_ref());
        if sprites.iter().map(Some).eq(shown) {
            return;
        }

        CATransaction::begin();
        // Without this every change would fade or slide.
        CATransaction::setDisableActions(true);
        while self.pets.len() > sprites.len() {
            let pet = self.pets.pop().expect("there are more views than pets");
            pet.view.removeFromSuperview();
        }
        while self.pets.len() < sprites.len() {
            let view = pet_view(root.mtm());
            root.addSubview(&view);
            self.pets.push(PetView { view, shown: None });
        }
        for (pet, sprite) in self.pets.iter_mut().zip(sprites) {
            if pet.shown.as_ref() != Some(&sprite) {
                let image = image_of(&mut self.images, &sprite);
                show(&pet.view, &sprite, image, self.place.image_frame(&sprite));
                pet.shown = Some(sprite);
            }
        }
        CATransaction::commit();

        // Drops the images of animations that no pet shows.
        let pets = &self.pets;
        self.images.retain(|known| {
            pets.iter()
                .filter_map(|pet| pet.shown.as_ref())
                .any(|sprite| known.is_for(sprite))
        });
    }
}

fn pet_view(mtm: MainThreadMarker) -> Retained<FlippedView> {
    // SAFETY: `init` is an initializer of NSView without extra rules.
    let view: Retained<FlippedView> = unsafe { msg_send![FlippedView::alloc(mtm), init] };
    view.setWantsLayer(true);
    // AppKit must not replace the image with the view's own empty drawing.
    view.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::Never);
    let layer = view.layer().expect("the view asked for a layer");
    // SAFETY: the constant is a valid filter name.
    layer.setMagnificationFilter(unsafe { kCAFilterNearest });
    view
}

/// Makes a view look like `sprite`.
fn show(view: &NSView, sprite: &Sprite, image: &CGImage, frame: CGRect) {
    let frames = f64::from(sprite.strip.frames());
    view.setFrame(frame);
    let layer = view.layer().expect("the view asked for a layer");
    let image: &AnyObject = image.as_ref();
    // SAFETY: an image is one of the types that a layer accepts as contents.
    unsafe { layer.setContents(Some(image)) };
    layer.setContentsRect(CGRect {
        origin: CGPoint {
            x: f64::from(sprite.frame) / frames,
            y: 0.0,
        },
        size: CGSize {
            width: 1.0 / frames,
            height: 1.0,
        },
    });
}

impl StripImage {
    fn is_for(&self, sprite: &Sprite) -> bool {
        Arc::ptr_eq(&self.strip, &sprite.strip) && self.mirrored == sprite.mirrored
    }
}

/// The system image that holds a sprite, made when it is first needed.
fn image_of<'a>(images: &'a mut Vec<StripImage>, sprite: &Sprite) -> &'a CGImage {
    let index = images
        .iter()
        .position(|known| known.is_for(sprite))
        .unwrap_or_else(|| {
            images.push(StripImage {
                strip: sprite.strip.clone(),
                mirrored: sprite.mirrored,
                image: new_image(&sprite.strip, sprite.mirrored),
            });
            images.len() - 1
        });
    &images[index].image
}

fn new_image(strip: &Strip, mirrored: bool) -> CFRetained<CGImage> {
    let width = strip.width() as usize;
    let margin = vec![0; width * MARGIN as usize * 4];
    let mut pixels = margin.clone();
    for y in 0..CANVAS {
        for frame in 0..strip.frames() {
            for x in 0..CANVAS {
                pixels.extend(strip.pixel(frame, mirrored, x, y));
            }
        }
    }
    pixels.extend(margin);
    let data = CFData::from_bytes(&pixels);
    let provider = CGDataProvider::with_cf_data(Some(&data)).expect("the data exists");
    // SAFETY: the constant is a valid colour space name.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
        .expect("sRGB is always available");
    // SAFETY: a null decode array means that no colours are remapped.
    unsafe {
        CGImage::new(
            width,
            IMAGE_HEIGHT as usize,
            8,
            32,
            width * 4,
            Some(&space),
            CGBitmapInfo(CGImageAlphaInfo::Last.0),
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .expect("the strip has a valid size and all its pixels")
}

/// Makes [`NSApplication::run`] return. That only happens after the next event,
/// so this also posts an empty one.
fn stop(mtm: MainThreadMarker) {
    let application = NSApplication::sharedApplication(mtm);
    application.stop(None);
    let wake = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        CGPoint { x: 0.0, y: 0.0 },
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    )
    .expect("an application event needs no other data");
    application.postEvent_atStart(&wake, true);
}
