//! Takes pictures of the displays and of single windows.

use std::cell::Cell;

use block2::RcBlock;
use futures_channel::oneshot;
use objc2::{AnyThread as _, rc::Retained};
use objc2_core_foundation::{CFArray, CFRetained};
use objc2_core_graphics::{CGImage, CGWindowListCreate, CGWindowListOption, kCGNullWindowID};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCCaptureResolutionType, SCContentFilter, SCScreenshotManager, SCShareableContent,
    SCStreamConfiguration, SCWindow,
};
use shots_document::{Bitmap, Rect, Size, size};

use crate::{
    Error,
    convert::{bitmap, from_cg_rect},
    has_screen_access,
};

/// The highest level of the windows that a user can select. The menu bar and
/// the Dock have higher levels.
const HIGHEST_WINDOW_LEVEL: isize = 19;
/// The level of open menus.
const MENU_LEVEL: isize = 101;
/// Smaller windows are invisible helpers of an app.
const MIN_WINDOW_SIZE: f32 = 24.;

/// A picture with the resolution of its display.
#[derive(Clone, Debug)]
pub struct Capture {
    /// The pixels.
    pub image: Bitmap,
    /// The number of pixels for each point.
    pub scale: f32,
}

/// A connected display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    /// The identifier of Core Graphics.
    pub id: u32,
    /// The position and the size in points. The origin is the upper left corner
    /// of the main display.
    pub frame: Rect,
}

/// A visible window of any app.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    /// The identifier of the window server.
    pub id: u32,
    /// The position and the size in points. The origin is the upper left corner
    /// of the main display.
    pub frame: Rect,
    /// The title. It can be empty.
    pub title: String,
    /// The name of the app.
    pub app: String,
}

/// A picture of a display with the windows on it.
#[derive(Clone, Debug)]
pub struct Screen {
    /// The display.
    pub display: Display,
    /// The picture of the whole display.
    pub capture: Capture,
    /// The windows on the display from front to back.
    pub windows: Vec<WindowInfo>,
}

/// Takes a picture of every display at the same time.
///
/// The result does not contain a display that macOS cannot capture, for example
/// because the user disconnected it.
///
/// # Errors
///
/// Returns an error if the app has no access or if macOS cannot take a picture
/// of any display.
pub async fn capture_screens() -> Result<Vec<Screen>, Error> {
    let content = shareable_content().await?;
    let windows = visible_windows(&content);
    // SAFETY: The method has no preconditions.
    let displays = unsafe { content.displays() };
    // The requests run at the same time. The displays show the same moment.
    let requests: Vec<_> = displays
        .iter()
        .map(|display| {
            // SAFETY: The filter and the display are valid objects.
            let filter = unsafe {
                SCContentFilter::initWithDisplay_excludingWindows(
                    SCContentFilter::alloc(),
                    &display,
                    &NSArray::new(),
                )
            };
            // SAFETY: The methods have no preconditions.
            let display = unsafe {
                Display {
                    id: display.displayID(),
                    frame: from_cg_rect(display.frame()),
                }
            };
            (display, request(&filter))
        })
        .collect();

    let mut screens = Vec::with_capacity(requests.len());
    let mut failure = None;
    for (display, request) in requests {
        let capture = match request.finish().await {
            Ok(capture) => capture,
            Err(error) => {
                log::warn!("Cannot capture the display {}: {error}", display.id);
                failure = Some(error);
                continue;
            }
        };
        let windows = windows
            .iter()
            .filter(|window| window.frame.intersects(display.frame))
            .cloned()
            .collect();
        screens.push(Screen {
            display,
            capture,
            windows,
        });
    }
    match failure {
        Some(error) if screens.is_empty() => Err(error),
        _ => Ok(screens),
    }
}

/// Takes a picture of one window without the windows in front of it. The
/// corners outside the window are transparent.
///
/// # Errors
///
/// Returns an error if the app has no access or if the window is closed.
pub async fn capture_window(id: u32) -> Result<Capture, Error> {
    let content = shareable_content().await?;
    // SAFETY: The methods have no preconditions.
    let window = unsafe { content.windows() }
        .iter()
        // SAFETY: The method has no preconditions.
        .find(|window| unsafe { window.windowID() } == id)
        .ok_or(Error::NoWindow)?;
    // SAFETY: The window is a valid object.
    let filter = unsafe {
        SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window)
    };
    drop(window);
    let request = request(&filter);
    drop((filter, content));
    request.finish().await
}

/// Returns the displays and the windows.
async fn shareable_content() -> Result<Retained<SCShareableContent>, Error> {
    if !has_screen_access() {
        return Err(Error::NoScreenAccess);
    }
    let (sender, receiver) = oneshot::channel();
    let sender = Cell::new(Some(sender));
    let handler = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| {
            // SAFETY: ScreenCaptureKit passes null or a valid object.
            let content = unsafe { Retained::retain(content) }.ok_or_else(|| {
                // SAFETY: ScreenCaptureKit passes null or a valid object.
                unsafe { capture_error(error) }
            });
            if let Some(sender) = sender.take() {
                // The receiver is gone if the user canceled the capture.
                let _ = sender.send(content);
            }
        },
    );
    // SAFETY: The handler has the documented signature. It can run on another
    // thread, and it moves only thread-safe values.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, true, &handler,
        );
    }
    drop(handler);
    receiver
        .await
        .map_err(|_| Error::Capture("macOS did not answer".into()))?
}

/// Converts an error of ScreenCaptureKit.
///
/// # Safety
///
/// `error` is null or a valid object.
unsafe fn capture_error(error: *mut NSError) -> Error {
    // SAFETY: The caller guarantees that the pointer is null or valid.
    let message = unsafe { error.as_ref() }.map_or_else(
        || "unknown error".to_owned(),
        |error| error.localizedDescription().to_string(),
    );
    Error::Capture(message)
}

/// A picture that ScreenCaptureKit is taking.
struct Request {
    receiver: oneshot::Receiver<Result<Bitmap, Error>>,
    scale: f32,
}

impl Request {
    async fn finish(self) -> Result<Capture, Error> {
        let image = self
            .receiver
            .await
            .map_err(|_| Error::Capture("macOS did not answer".into()))??;
        Ok(Capture {
            image,
            scale: self.scale,
        })
    }
}

/// Starts to take a picture.
fn request(filter: &SCContentFilter) -> Request {
    // SAFETY: The methods have no preconditions.
    let (scale, area) = unsafe { (filter.pointPixelScale(), filter.contentRect()) };
    let pixels = pixel_size(from_cg_rect(area).size, scale);
    // SAFETY: The methods have no preconditions, and the values are in the
    // documented ranges.
    let configuration = unsafe {
        let configuration = SCStreamConfiguration::new();
        configuration.setWidth(pixels.width as usize);
        configuration.setHeight(pixels.height as usize);
        configuration.setShowsCursor(false);
        configuration.setIgnoreShadowsSingleWindow(true);
        // A window can be partly outside the display.
        configuration.setIgnoreGlobalClipSingleWindow(true);
        configuration.setCaptureResolution(SCCaptureResolutionType::Best);
        configuration.setColorSpaceName(objc2_core_graphics::kCGColorSpaceSRGB);
        configuration
    };
    let (sender, receiver) = oneshot::channel();
    let sender = Cell::new(Some(sender));
    // The conversion runs on the thread of ScreenCaptureKit, so the pictures of
    // several displays are ready at almost the same time.
    let handler = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
        // SAFETY: ScreenCaptureKit passes null or a valid object that lives
        // until the end of the handler.
        let result = match unsafe { image.as_ref() } {
            Some(image) => bitmap(image),
            // SAFETY: ScreenCaptureKit passes null or a valid object.
            None => Err(unsafe { capture_error(error) }),
        };
        if let Some(sender) = sender.take() {
            // The receiver is gone if the user canceled the capture.
            let _ = sender.send(result);
        }
    });
    // SAFETY: The handler has the documented signature. It can run on another
    // thread, and it moves only thread-safe values.
    unsafe {
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            filter,
            &configuration,
            Some(&handler),
        );
    }
    Request { receiver, scale }
}

fn pixel_size(points: Size, scale: f32) -> Size {
    size(
        (points.width * scale).round().max(1.),
        (points.height * scale).round().max(1.),
    )
}

/// Returns the windows that a user can select, from front to back.
fn visible_windows(content: &SCShareableContent) -> Vec<WindowInfo> {
    // SAFETY: The method has no preconditions.
    let windows = unsafe { content.windows() };
    let mut windows: Vec<WindowInfo> = windows.iter().filter_map(|window| info(&window)).collect();
    let order = window_order();
    windows.sort_by_key(|window| {
        order
            .iter()
            .position(|&id| id == window.id)
            .unwrap_or(usize::MAX)
    });
    windows
}

fn info(window: &SCWindow) -> Option<WindowInfo> {
    // SAFETY: The methods have no preconditions.
    let (id, level, frame, title, app) = unsafe {
        (
            window.windowID(),
            window.windowLayer(),
            from_cg_rect(window.frame()),
            window.title(),
            window.owningApplication(),
        )
    };
    let is_selectable = (0..=HIGHEST_WINDOW_LEVEL).contains(&level) || level == MENU_LEVEL;
    let is_large = frame.size.width >= MIN_WINDOW_SIZE && frame.size.height >= MIN_WINDOW_SIZE;
    (is_selectable && is_large).then(|| WindowInfo {
        id,
        frame,
        title: title.map(|title| title.to_string()).unwrap_or_default(),
        // SAFETY: The method has no preconditions.
        app: app
            .map(|app| unsafe { app.applicationName() }.to_string())
            .unwrap_or_default(),
    })
}

/// Returns the identifiers of all visible windows from front to back.
/// ScreenCaptureKit does not document the order of its list.
fn window_order() -> Vec<u32> {
    let options = CGWindowListOption::OptionOnScreenOnly;
    let list: Option<CFRetained<CFArray>> = CGWindowListCreate(options, kCGNullWindowID);
    let Some(list) = list else {
        return Vec::new();
    };
    (0..list.count())
        // SAFETY: The index is in the range of the array. The elements are
        // identifiers and not pointers to objects.
        .map(|index| unsafe { list.value_at_index(index) }.addr() as u32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_has_at_least_one_pixel() {
        assert_eq!(pixel_size(size(0., 0.), 2.), size(1., 1.));
        assert_eq!(pixel_size(size(100.5, 20.), 2.), size(201., 40.));
    }
}
