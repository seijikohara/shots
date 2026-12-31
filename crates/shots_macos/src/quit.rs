//! Protects unsaved windows and running outputs when macOS quits the app.

use std::{
    ffi::CStr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use objc2::{
    ffi::class_addMethod,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};

/// The class of the application delegate in the user interface framework.
const DELEGATE_CLASS: &CStr = c"GPUIApplicationDelegate";
/// The result is an unsigned integer. The arguments are the object, the
/// selector, and the application.
const METHOD_TYPES: &CStr = c"Q@:@";

type Handler = Box<dyn Fn() + Send + Sync>;
type ShouldTerminate =
    extern "C-unwind" fn(&AnyObject, Sel, &NSApplication) -> NSApplicationTerminateReply;

static ON_REFUSED_QUIT: OnceLock<Handler> = OnceLock::new();
static CAN_QUIT: AtomicBool = AtomicBool::new(false);
static OUTPUT_IS_RUNNING: AtomicBool = AtomicBool::new(false);

/// Refuses to quit while a window has unsaved changes or an output runs.
///
/// The Dock, the end of a session, and other apps can quit this app without a
/// command of the user interface. macOS calls `on_refused` on the main thread
/// for each refused request. The function must not change the user interface
/// immediately, because the framework can be busy.
///
/// Call this function before the app runs. Returns whether the protection is
/// active.
pub fn protect_unsaved_windows(on_refused: impl Fn() + Send + Sync + 'static) -> bool {
    let Some(class) = AnyClass::get(DELEGATE_CLASS) else {
        return false;
    };
    if ON_REFUSED_QUIT.set(Box::new(on_refused)).is_err() {
        return false;
    }
    // SAFETY: Both types are pointers to functions. The runtime calls the method
    // with the arguments in `METHOD_TYPES`, which are the arguments of the
    // function.
    let method = unsafe { std::mem::transmute::<ShouldTerminate, Imp>(should_terminate) };
    // SAFETY: The class is registered, and the types describe the method. The
    // runtime does not replace an existing method.
    unsafe {
        class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            sel!(applicationShouldTerminate:),
            method,
            METHOD_TYPES.as_ptr(),
        )
    }
    .as_bool()
}

/// Sets whether the app still copies or saves an image. macOS cannot quit the app
/// before the end, because no window has the image.
pub fn set_output_is_running(is_running: bool) {
    OUTPUT_IS_RUNNING.store(is_running, Ordering::Relaxed);
}

/// Allows the app to quit although a window has unsaved changes. Call this
/// function after the user decided what happens with the changes.
pub fn allow_quit() {
    CAN_QUIT.store(true, Ordering::Relaxed);
}

/// Returns whether the app can quit without a loss. `is_allowed` is the decision of
/// the user.
fn can_terminate(
    is_allowed: bool,
    is_output_running: bool,
    has_changes: impl FnOnce() -> bool,
) -> bool {
    is_allowed || !is_output_running && !has_changes()
}

extern "C-unwind" fn should_terminate(
    _: &AnyObject,
    _: Sel,
    application: &NSApplication,
) -> NSApplicationTerminateReply {
    let has_changes = || {
        application
            .windows()
            .iter()
            .any(|window| window.isDocumentEdited())
    };
    let is_allowed = CAN_QUIT.load(Ordering::Relaxed);
    let is_output_running = OUTPUT_IS_RUNNING.load(Ordering::Relaxed);
    if can_terminate(is_allowed, is_output_running, has_changes) {
        return NSApplicationTerminateReply::TerminateNow;
    }
    if let Some(on_refused) = ON_REFUSED_QUIT.get() {
        on_refused();
    }
    NSApplicationTerminateReply::TerminateCancel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_cannot_quit_the_app_during_an_output() {
        assert!(can_terminate(false, false, || false));
        assert!(!can_terminate(false, false, || true));
        assert!(!can_terminate(false, true, || false));
        assert!(!can_terminate(false, true, || true));
        // The user already decided.
        assert!(can_terminate(true, true, || true));
    }
}
