//! Protects unsaved windows when macOS quits the app.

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

/// Refuses to quit while a window has unsaved changes.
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

/// Allows the app to quit although a window has unsaved changes. Call this
/// function after the user decided what happens with the changes.
pub fn allow_quit() {
    CAN_QUIT.store(true, Ordering::Relaxed);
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
    if CAN_QUIT.load(Ordering::Relaxed) || !has_changes() {
        return NSApplicationTerminateReply::TerminateNow;
    }
    if let Some(on_refused) = ON_REFUSED_QUIT.get() {
        on_refused();
    }
    NSApplicationTerminateReply::TerminateCancel
}
