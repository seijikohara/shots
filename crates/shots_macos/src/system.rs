//! Small functions of macOS.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use objc2::{AnyThread as _, MainThreadMarker};
use objc2_app_kit::{NSEvent, NSRunningApplication, NSScreen, NSSound, NSWorkspace};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSArray, NSBundle, NSComparisonResult, NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use shots_document::{Point, point};

use crate::Error;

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
    let Some(identifier) = NSBundle::mainBundle().bundleIdentifier() else {
        return false;
    };
    let own = NSRunningApplication::currentApplication();
    let is_earlier = |app: &NSRunningApplication| match (app.launchDate(), own.launchDate()) {
        (Some(launch), Some(own_launch)) => {
            launch.compare(&own_launch) == NSComparisonResult::Ascending
        }
        _ => app.processIdentifier() < own.processIdentifier(),
    };
    let earlier = NSRunningApplication::runningApplicationsWithBundleIdentifier(&identifier)
        .iter()
        .find(|app| app.processIdentifier() != own.processIdentifier() && is_earlier(app));
    let Some(earlier) = earlier else {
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

/// Selects a file in the Finder.
pub fn reveal_in_finder(file: &Path) {
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[file_url(file)]));
}

fn file_url(file: &Path) -> objc2::rc::Retained<NSURL> {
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

/// Returns whether macOS starts the app when the user logs in.
pub fn starts_at_login() -> bool {
    // SAFETY: The methods have no preconditions.
    unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
}

/// Changes whether macOS starts the app when the user logs in.
///
/// # Errors
///
/// Returns an error if the app is not in a bundle or if the user disabled the
/// login item in the System Settings.
pub fn set_starts_at_login(is_enabled: bool) -> Result<(), Error> {
    // SAFETY: The methods have no preconditions.
    unsafe {
        let service = SMAppService::mainAppService();
        if is_enabled {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    }
    .map_err(|error| Error::LoginItem(error.localizedDescription().to_string()))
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
    fn the_capture_sound_exists() {
        assert!(Path::new(CAPTURE_SOUND).exists(), "{CAPTURE_SOUND}");
    }
}
