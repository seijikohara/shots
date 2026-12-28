//! Takes screenshots and passes them to the editor, the clipboard, or a file.

use std::{sync::Arc, time::Duration};

use gpui::{App, AppContext as _, BackgroundExecutor, FutureExt as _, Global, Task};
use jiff::ZonedDateTime;
use shots_document::{Pixels as _, Rect, State};
use shots_macos::{
    Error, Screen, capture_screens, capture_window, has_screen_access, play_capture_sound,
    pointer_position, recognize_text,
};

use crate::{
    menu_bar,
    output::{self, Job},
    picture::Picture,
    settings::{AfterCapture, CaptureKind, CaptureSound, Delay, Settings},
    ui::{
        overlay::{self, Purpose, Target},
        permission, toast,
    },
    windows,
};

/// The longest time that macOS needs for a picture. Without a limit, a missing
/// answer would prevent all later captures.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(10);
/// The time that macOS needs to remove a closed window from the display.
const WINDOW_CLOSE_TIME: Duration = Duration::from_millis(60);

/// What the app currently captures.
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    /// The capture starts later. A drop of the task stops the countdown.
    Countdown(#[expect(dead_code, reason = "the value keeps the task alive")] Task<()>),
    /// The app takes a picture, or the user selects a part of it.
    Active,
}

/// An area in pixels of a display.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LastArea {
    display: u32,
    area: Rect,
}

#[derive(Default)]
struct Progress {
    stage: Stage,
    last_area: Option<LastArea>,
}

impl Global for Progress {}

/// Takes a picture of all displays and continues with the given command.
pub fn start(kind: CaptureKind, cx: &mut App) {
    let progress = cx.default_global::<Progress>();
    if matches!(progress.stage, Stage::Active) {
        return;
    }
    // A command during a countdown replaces the countdown.
    progress.stage = Stage::Idle;
    menu_bar::set_title("", cx);
    if !has_screen_access() {
        permission::show(cx);
        return;
    }
    cx.default_global::<Progress>().stage = Stage::Active;
    let has_toast = toast::dismiss(cx);
    cx.spawn(async move |cx| {
        if has_toast {
            cx.background_executor().timer(WINDOW_CLOSE_TIME).await;
        }
        let screens = with_timeout(capture_screens(), cx.background_executor()).await;
        cx.update(|cx| match screens {
            // macOS reports no display while the screen is locked.
            Ok(screens) if screens.is_empty() => {
                finish(cx);
                toast::show_error("No display is available", cx);
            }
            Ok(screens) => continue_with(kind, screens, cx),
            Err(error) => {
                finish(cx);
                toast::show_error(&error, cx);
            }
        });
    })
    .detach();
}

async fn with_timeout<T>(
    capture: impl Future<Output = Result<T, Error>>,
    executor: &BackgroundExecutor,
) -> Result<T, Error> {
    let capture = std::pin::pin!(capture);
    capture
        .with_timeout(CAPTURE_TIMEOUT, executor)
        .await
        .unwrap_or_else(|_| Err(Error::Capture("macOS did not answer".into())))
}

/// Returns whether the app takes a picture or the user selects a part of it.
pub fn is_active(cx: &App) -> bool {
    cx.try_global::<Progress>()
        .is_some_and(|progress| matches!(progress.stage, Stage::Active))
}

/// Starts the selection of an area after a countdown. The user can open a menu
/// in this time.
pub fn start_later(delay: Delay, cx: &mut App) {
    if matches!(cx.default_global::<Progress>().stage, Stage::Active) {
        return;
    }
    let countdown = cx.spawn(async move |cx| {
        for seconds in (1..=delay.duration().as_secs()).rev() {
            cx.update(|cx| menu_bar::set_title(&seconds.to_string(), cx));
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
        // The start replaces this task, so it runs in another one.
        cx.update(|cx| cx.defer(|cx| start(CaptureKind::Area, cx)));
    });
    cx.default_global::<Progress>().stage = Stage::Countdown(countdown);
}

/// Allows the next capture.
fn finish(cx: &mut App) {
    cx.default_global::<Progress>().stage = Stage::Idle;
}

fn continue_with(kind: CaptureKind, screens: Vec<Screen>, cx: &mut App) {
    match kind {
        CaptureKind::Area => overlay::open(screens, Purpose::Image, cx),
        CaptureKind::Text => overlay::open(screens, Purpose::Text, cx),
        CaptureKind::Display => {
            finish(cx);
            let pointer = pointer_position().unwrap_or_default();
            if let Some(screen) =
                take_screen(screens, |screen| screen.display.frame.contains(pointer))
            {
                deliver(screen.capture.into(), cx);
            }
        }
        CaptureKind::LastArea => {
            let Some(last) = cx.default_global::<Progress>().last_area else {
                overlay::open(screens, Purpose::Image, cx);
                return;
            };
            // The user can disconnect the display or change its resolution.
            let is_available = screens.iter().any(|screen| {
                let area = screen.capture.image.area();
                screen.display.id == last.display
                    && area.contains(last.area.origin)
                    && area.contains(last.area.corner())
            });
            if !is_available {
                overlay::open(screens, Purpose::Image, cx);
                return;
            }
            finish(cx);
            if let Some(screen) = take_screen(screens, |screen| screen.display.id == last.display) {
                deliver(Picture::from(screen.capture).part(last.area), cx);
            }
        }
    }
}

/// Returns the first matching screen, or any screen.
fn take_screen(mut screens: Vec<Screen>, matches: impl Fn(&Screen) -> bool) -> Option<Screen> {
    let index = screens.iter().position(matches).unwrap_or(0);
    (index < screens.len()).then(|| screens.swap_remove(index))
}

/// Continues after the user finished the selection.
///
/// `picture` is the frozen picture of the display that contains the target.
pub fn select(purpose: Purpose, target: Target, display: u32, picture: Picture, cx: &mut App) {
    finish(cx);
    if let Target::Area(area) = target {
        cx.default_global::<Progress>().last_area = Some(LastArea { display, area });
    }
    match (purpose, target) {
        (Purpose::Text, target) => {
            let area = match target {
                Target::Area(area) | Target::Window { area, .. } => area,
                Target::Display => picture.area(),
            };
            copy_text(&picture, area, cx);
        }
        (Purpose::Image, Target::Display) => deliver(picture, cx),
        (Purpose::Image, Target::Area(area)) => deliver(picture.part(area), cx),
        (Purpose::Image, Target::Window { id, area }) => {
            cx.spawn(async move |cx| {
                let window = with_timeout(capture_window(id), cx.background_executor()).await;
                cx.update(|cx| {
                    let picture = window.map_or_else(
                        |error| {
                            // The window can close during the selection.
                            log::warn!("Uses the picture of the display: {error}");
                            picture.part(area)
                        },
                        Picture::from,
                    );
                    deliver(picture, cx);
                });
            })
            .detach();
        }
    }
}

/// Ends the selection without a screenshot.
pub fn cancel(cx: &mut App) {
    finish(cx);
}

/// Opens, copies, or saves a new screenshot.
fn deliver(picture: Picture, cx: &mut App) {
    let settings = cx.global::<Settings>().clone();
    if settings.sound == CaptureSound::On {
        play_capture_sound();
    }
    let state = State::default();
    let job = || Job {
        picture: picture.clone(),
        state: State::default(),
        resolution: settings.resolution,
    };
    match settings.after_capture {
        AfterCapture::Edit => windows::open_editor(picture, state, None, cx),
        AfterCapture::Copy => {
            let result = output::copy(job(), cx);
            cx.spawn(async move |cx| {
                let result = result.await;
                cx.update(|cx| match result {
                    Ok(()) => toast::show("Copied the screenshot", cx),
                    Err(error) => toast::show_error(&error, cx),
                });
            })
            .detach();
        }
        AfterCapture::Save => {
            let name = output::file_name(&ZonedDateTime::now());
            let (job, folder, format) = (job(), settings.save_folder(), settings.format);
            let result = cx.background_spawn(async move { job.save_new(&folder, &name, format) });
            cx.spawn(async move |cx| {
                let result = result.await;
                cx.update(|cx| match result {
                    Ok(file) => toast::show_file(file, cx),
                    Err(error) => toast::show_error(&error, cx),
                });
            })
            .detach();
        }
    }
}

fn copy_text(picture: &Picture, area: Rect, cx: &mut App) {
    let image = Arc::new(picture.cropped(area));
    let lines = cx.background_spawn(async move { recognize_text(image) });
    cx.spawn(async move |cx| {
        let lines = lines.await;
        cx.update(|cx| match lines {
            Ok(lines) => {
                let message = toast::copy_lines(&lines, cx);
                toast::show(message, cx);
            }
            Err(error) => toast::show_error(&error, cx),
        });
    })
    .detach();
}
