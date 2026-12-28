//! Changes of windows that the user interface framework does not support.

use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSEvent, NSFloatingWindowLevel, NSScreen, NSScreenSaverWindowLevel, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSMouseInRect, NSNumber, ns_string};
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

fn display_id_of(screen: &NSScreen) -> Option<u32> {
    screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))
        .and_then(|number| number.downcast::<NSNumber>().ok())
        .map(|number| number.unsignedIntValue())
}
