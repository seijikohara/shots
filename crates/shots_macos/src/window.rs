//! Changes of windows that the user interface framework does not support.

use std::{ffi::CStr, ptr::NonNull};

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly as _, rc::Retained, runtime::AnyClass};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSEvent, NSEventModifierFlags, NSEventType,
    NSFloatingWindowLevel, NSPanel, NSScreen, NSScreenSaverWindowLevel, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWindowWillCloseNotification,
};
use objc2_foundation::{
    NSMouseInRect, NSNotification, NSNotificationCenter, NSNumber, NSObjectProtocol as _,
    NSOperationQueue, NSPoint, NSRect, NSSize, NSTimer, ns_string,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// A window of AppKit.
///
/// AppKit reports each change to the framework immediately. Call the methods
/// only while the framework does not update the app, for example in a spawned
/// task.
#[derive(Clone, Debug)]
pub struct NativeWindow {
    window: Retained<NSWindow>,
    main_thread: MainThreadMarker,
}

impl NativeWindow {
    /// Returns the AppKit window of a window of the framework.
    ///
    /// Returns `None` if the window has no AppKit window, for example in a test.
    pub fn new(window: &impl HasWindowHandle) -> Option<Self> {
        let main_thread = MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: The handle contains a pointer to the view of an open window.
        // This code runs on the main thread, which owns the view.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        Some(Self {
            window: view.window()?,
            main_thread,
        })
    }

    /// Makes the window cover a whole display, including the menu bar and the
    /// Dock. The window gets the keyboard focus, but the active app stays
    /// active.
    ///
    /// Returns whether the display exists. Without a display, the window stays
    /// hidden.
    #[must_use]
    pub fn cover_display(&self, display_id: u32) -> bool {
        let Some(screen) = NSScreen::screens(self.main_thread)
            .iter()
            .find(|screen| display_id_of(screen) == Some(display_id))
        else {
            return false;
        };
        // A window with a title has round corners, and AppKit moves it below the
        // menu bar.
        self.window
            .setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
        self.window.setLevel(NSScreenSaverWindowLevel);
        self.window.setHasShadow(false);
        self.window.setFrame_display(screen.frame(), true);
        self.window.makeKeyAndOrderFront(None);
        true
    }

    /// Keeps the window in front of the windows of all apps and on every space.
    pub fn float_above_windows(&self) {
        self.window
            .setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
        self.window.setLevel(NSFloatingWindowLevel);
        self.window.setHasShadow(true);
        self.window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        self.window.orderFrontRegardless();
    }
}

/// The classes of the windows in the user interface framework.
const WINDOW_CLASSES: [&CStr; 2] = [c"GPUIWindow", c"GPUIPanel"];
/// The number of seconds after which a closed window is no longer animated.
const ANIMATION_TIME: f64 = 1.;

/// Frees the graphics memory of each window that closes from now on.
///
/// AppKit keeps a closed window in two cases. The window of a large screenshot
/// would therefore keep about 100 MB:
///
/// - The window was the last one with the keyboard focus. This function gives
///   the focus to an invisible window for a moment.
/// - The app gets no event after the animation of the window. AppKit frees
///   objects only between two events. This function sends an empty event.
///
/// Call the function once, on the main thread.
pub fn free_closed_windows() {
    let on_close = RcBlock::new(|notification: NonNull<NSNotification>| {
        // SAFETY: The notification is valid during the call.
        let object = unsafe { notification.as_ref() }.object();
        let window = object.and_then(|object| object.downcast::<NSWindow>().ok());
        if let (Some(window), Some(main_thread)) = (window, MainThreadMarker::new())
            && is_window_of_framework(&window)
        {
            // The window still has the focus, so no other app loses it.
            let panel = window.isKeyWindow().then(|| take_focus(main_thread));
            after_close(panel);
        }
    });
    // SAFETY: AppKit sends the notification on the main thread, and the block
    // contains no data.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowWillCloseNotification),
            None,
            None,
            &on_close,
        )
    };
    // The observer works until the app quits.
    std::mem::forget(observer);
}

fn is_window_of_framework(window: &NSWindow) -> bool {
    WINDOW_CLASSES
        .iter()
        .filter_map(|name| AnyClass::get(name))
        .any(|class| window.isKindOfClass(class))
}

/// Moves the keyboard focus to an invisible window. AppKit selects the next
/// window as usual when the invisible window closes.
fn take_focus(main_thread: MainThreadMarker) -> Retained<NSPanel> {
    // Only a window with a title gets the focus. The style does not activate the
    // app.
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::NonactivatingPanel;
    let frame = NSRect::new(NSPoint::ZERO, NSSize::new(1., 1.));
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(main_thread),
        frame,
        style,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: The returned reference owns the panel. AppKit must not release the
    // panel a second time.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setAlphaValue(0.);
    panel.setIgnoresMouseEvents(true);
    panel.makeKeyAndOrderFront(None);
    panel
}

/// Closes the invisible window when the other window is closed, and sends an
/// empty event after the animation of the other window.
fn after_close(panel: Option<Retained<NSPanel>>) {
    if let Some(panel) = panel {
        let close = RcBlock::new(move || panel.close());
        // SAFETY: The main queue calls the block on the main thread, which owns
        // the panel.
        unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&close) };
    }
    let send = RcBlock::new(|_: NonNull<NSTimer>| {
        if let Some(main_thread) = MainThreadMarker::new() {
            send_empty_event(main_thread);
        }
    });
    // SAFETY: The timer runs on the main thread, and the block contains no data.
    // The run loop keeps the timer.
    unsafe {
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(ANIMATION_TIME, false, &send);
    }
}

fn send_empty_event(main_thread: MainThreadMarker) {
    const NO_WINDOW: isize = 0;
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.,
        NO_WINDOW,
        None,
        0,
        0,
        0,
    );
    if let Some(event) = event {
        NSApplication::sharedApplication(main_thread).postEvent_atStart(&event, false);
    }
}

/// Returns the identifier of the display that contains the pointer.
///
/// Returns `None` if the current thread is not the main thread.
pub fn pointer_display() -> Option<u32> {
    let position = NSEvent::mouseLocation();
    NSScreen::screens(MainThreadMarker::new()?)
        .iter()
        // The position at the top of a display is equal to the edge of its frame.
        .find(|screen| NSMouseInRect(position, screen.frame(), false))
        .and_then(|screen| display_id_of(&screen))
}

/// Returns the height that a title bar adds to the content of a window. The
/// value depends on the version of macOS.
///
/// Returns `None` if the current thread is not the main thread.
pub fn title_bar_height() -> Option<f32> {
    let content = NSRect::new(NSPoint::ZERO, NSSize::new(1., 1.));
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
    let frame =
        NSWindow::frameRectForContentRect_styleMask(content, style, MainThreadMarker::new()?);
    Some((frame.size.height - content.size.height) as f32)
}

fn display_id_of(screen: &NSScreen) -> Option<u32> {
    screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))
        .and_then(|number| number.downcast::<NSNumber>().ok())
        .map(|number| number.unsignedIntValue())
}
