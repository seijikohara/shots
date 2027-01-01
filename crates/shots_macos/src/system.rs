//! Small functions of macOS.

use std::path::{Path, PathBuf};

use objc2::{AnyThread as _, MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSEvent, NSScreen, NSSound, NSWorkspace};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSArray, NSString, NSURL};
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
    fn the_capture_sound_exists() {
        assert!(Path::new(CAPTURE_SOUND).exists(), "{CAPTURE_SOUND}");
    }
}
