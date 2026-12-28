//! Changes of windows that the user interface framework does not support.
//!
//! AppKit calls the framework immediately. Use these functions only while the
//! framework does not update the app, for example in a spawned task.

use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSFloatingWindowLevel, NSScreen, NSScreenSaverWindowLevel, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSNumber, ns_string};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Makes a window cover a whole display, including the menu bar and the Dock.
/// The window gets the keyboard focus, but the active app stays active.
///
/// Returns whether the display exists.
pub fn cover_display(window: &impl HasWindowHandle, display_id: u32) -> bool {
    let Some((window, main_thread)) = ns_window(window) else {
        return false;
    };
    let Some(screen) = screen(display_id, main_thread) else {
        return false;
    };
    // A window with a title has round corners, and AppKit moves it below the
    // menu bar.
    window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
    window.setLevel(NSScreenSaverWindowLevel);
    window.setHasShadow(false);
    window.setFrame_display(screen.frame(), true);
    window.makeKeyAndOrderFront(None);
    true
}

/// Keeps a window in front of the windows of all apps and on every space.
pub fn float_above_windows(window: &impl HasWindowHandle) {
    let Some((window, _)) = ns_window(window) else {
        return;
    };
    window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
    window.setLevel(NSFloatingWindowLevel);
    window.setHasShadow(true);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    window.orderFrontRegardless();
}

/// Returns `None` if the window has no AppKit window, for example in a test.
fn ns_window(window: &impl HasWindowHandle) -> Option<(Retained<NSWindow>, MainThreadMarker)> {
    let main_thread = MainThreadMarker::new()?;
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: The handle contains a pointer to the view of an open window. This
    // code runs on the main thread, which owns the view.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    Some((view.window()?, main_thread))
}

fn screen(display_id: u32, main_thread: MainThreadMarker) -> Option<Retained<NSScreen>> {
    NSScreen::screens(main_thread).iter().find(|screen| {
        screen
            .deviceDescription()
            .objectForKey(ns_string!("NSScreenNumber"))
            .and_then(|number| number.downcast::<NSNumber>().ok())
            .is_some_and(|number| number.unsignedIntValue() == display_id)
    })
}
