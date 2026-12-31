//! Small functions of macOS.

use std::{
    path::{Path, PathBuf},
    process::{self, Command},
};

use objc2::{AnyThread as _, MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSEvent, NSRunningApplication, NSScreen, NSSound, NSWorkspace};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSArray, NSBundle, NSComparisonResult, NSDate, NSString, NSURL};
use shots_document::{Point, point};

/// The page of the System Settings with the permission to record the screen.
const SCREEN_ACCESS_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
/// The sound of the screenshot function of macOS.
const CAPTURE_SOUND: &str = "/System/Library/Components/CoreAudio.component/Contents/\
    SharedSupport/SystemSounds/system/Screen Capture.aif";

/// Returns whether the app can record the screen.
pub fn has_screen_access() -> bool {
    CGPreflightScreenCaptureAccess()
}

/// Asks the user for the permission to record the screen. macOS shows the
/// question only once. Returns whether the app has the permission.
pub fn request_screen_access() -> bool {
    CGRequestScreenCaptureAccess()
}

/// Shows the permission in the System Settings.
pub fn open_screen_access_settings() {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(SCREEN_ACCESS_SETTINGS)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// Returns the path of a URL that starts with `file:`.
pub fn file_from_url(url: &str) -> Option<PathBuf> {
    let url = NSURL::URLWithString(&NSString::from_str(url))?;
    let path = url.isFileURL().then(|| url.path())??;
    Some(PathBuf::from(path.to_string()))
}

/// Shows the instance of the app that started before this process.
///
/// Returns whether such an instance exists. The caller must then quit, because
/// two instances cannot use the same shortcuts. An executable outside an app
/// bundle has no identifier and always returns `false`, so developers can run it
/// next to the installed app.
pub fn show_earlier_instance() -> bool {
    let Some(earlier) = find_earlier_instance() else {
        return false;
    };
    // macOS tells a running app to show a window when the user opens it again.
    // `NSWorkspace` would open this process instead of the earlier one if both
    // use the same bundle. The command opens the bundle after this process ends.
    let bundle = earlier.bundleURL().and_then(|url| url.path());
    let result = bundle.map(|bundle| {
        Command::new("/usr/bin/open")
            .arg(bundle.to_string())
            .spawn()
    });
    if let Some(Err(error)) = result {
        log::warn!("Cannot show the running app: {error}");
    }
    true
}

fn find_earlier_instance() -> Option<Retained<NSRunningApplication>> {
    let identifier = NSBundle::mainBundle().bundleIdentifier()?;
    let own_id = i32::try_from(process::id()).ok()?;
    let own_launch = NSRunningApplication::currentApplication().launchDate();
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&identifier)
        .iter()
        .find(|app| {
            app.processIdentifier() != own_id
                && is_earlier(app.launchDate().as_deref(), own_launch.as_deref())
        })
}

/// Returns whether another instance started before this process.
///
/// macOS has no launch date for a process that a shell started, and does not list
/// the process before `NSApplication` exists. An instance in the list is therefore
/// earlier than this process if one of the two dates is missing.
fn is_earlier(launch: Option<&NSDate>, own_launch: Option<&NSDate>) -> bool {
    match (launch, own_launch) {
        (Some(launch), Some(own_launch)) => {
            launch.compare(own_launch) == NSComparisonResult::Ascending
        }
        _ => true,
    }
}

/// Selects a file in the Finder.
pub fn reveal_in_finder(file: &Path) {
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[file_url(file)]));
}

fn file_url(file: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()))
}

/// Plays the sound of the screenshot function of macOS.
pub fn play_capture_sound() {
    let sound = NSSound::initWithContentsOfFile_byReference(
        NSSound::alloc(),
        &NSString::from_str(CAPTURE_SOUND),
        true,
    );
    match sound {
        Some(sound) => {
            sound.play();
        }
        None => log::warn!("The capture sound is not available"),
    }
}

/// Returns the position of the pointer in points. The origin is the upper left
/// corner of the main display.
///
/// Returns `None` if the current thread is not the main thread.
pub fn pointer_position() -> Option<Point> {
    // The first screen has the menu bar and the origin of all coordinates.
    let main_screen = NSScreen::screens(MainThreadMarker::new()?).firstObject()?;
    let position = NSEvent::mouseLocation();
    // The y axis of AppKit points up.
    let y = main_screen.frame().size.height - position.y;
    Some(point(position.x as f32, y as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_url_becomes_a_path() {
        assert_eq!(
            file_from_url("file:///Users/me/My%20image.png"),
            Some(PathBuf::from("/Users/me/My image.png"))
        );
        assert_eq!(file_from_url("https://example.com/image.png"), None);
    }

    #[test]
    fn an_executable_outside_a_bundle_has_no_earlier_instance() {
        assert!(!show_earlier_instance());
    }

    #[test]
    fn only_one_of_two_instances_is_earlier() {
        let first = NSDate::dateWithTimeIntervalSince1970(1.0);
        let second = NSDate::dateWithTimeIntervalSince1970(2.0);
        assert!(is_earlier(Some(&first), Some(&second)));
        assert!(!is_earlier(Some(&second), Some(&first)));
    }

    #[test]
    fn a_start_in_a_shell_finds_the_running_instance() {
        let date = NSDate::dateWithTimeIntervalSince1970(1.0);
        assert!(is_earlier(Some(&date), None));
        assert!(is_earlier(None, Some(&date)));
        assert!(is_earlier(None, None));
    }

    #[test]
    fn the_capture_sound_exists() {
        assert!(Path::new(CAPTURE_SOUND).exists(), "{CAPTURE_SOUND}");
    }
}
