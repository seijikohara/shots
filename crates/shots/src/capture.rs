//! Takes screenshots and passes them to the editor, the clipboard, or a file.

use std::{sync::Arc, time::Duration};

use futures_channel::oneshot;
use futures_util::future::{FutureExt as _, Shared};
use gpui::{
    App, AppContext as _, BackgroundExecutor, Bounds, FutureExt as _, Global, Task, WindowHandle,
    point, px, size,
};
use jiff::ZonedDateTime;
use shots_document::{Pixels as _, Rect, State};
use shots_macos::{
    AreaCapture, Capture, Error, Screen, capture_screens, capture_window, has_screen_access,
    play_capture_sound, pointer_position, recognize_text, set_output_is_running,
};

use crate::{
    menu_bar,
    output::{self, Job, OutputError},
    picture::Picture,
    scroll::{self, Recording},
    settings::{AfterCapture, CaptureKind, CaptureSound, Delay, Settings},
    ui::{
        overlay::{self, Purpose, Target},
        permission,
        scroll_panel::{self, ScrollPanel},
        toast,
    },
    windows,
};

/// The longest time that macOS needs for a picture. Without a limit, a missing
/// answer would prevent all later captures.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(10);

/// What the app currently captures.
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    /// The capture starts later. A drop of the task stops the countdown.
    Countdown(#[expect(dead_code, reason = "the value keeps the task alive")] Task<()>),
    /// The app takes a picture, or the user selects a part of it.
    Active,
    /// The app takes pictures while the user scrolls. A drop of the task cancels
    /// the capture.
    Scrolling {
        /// The sender ends the capture. It is missing after its use.
        end: Option<oneshot::Sender<()>>,
        #[expect(dead_code, reason = "the value keeps the task alive")]
        task: Task<()>,
    },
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

/// Takes a picture of all displays and continues with the given command. A
/// second scroll command ends the first one.
pub fn start(kind: CaptureKind, cx: &mut App) {
    let progress = cx.default_global::<Progress>();
    match progress.stage {
        Stage::Active => return,
        Stage::Scrolling { .. } => {
            if kind == CaptureKind::Scroll {
                finish_scroll(cx);
            }
            return;
        }
        Stage::Idle | Stage::Countdown(_) => {}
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
            cx.background_executor().timer(windows::CLOSE_TIME).await;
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
    let stage = &cx.default_global::<Progress>().stage;
    if matches!(stage, Stage::Active | Stage::Scrolling { .. }) {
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
        CaptureKind::Scroll => overlay::open(screens, Purpose::Scroll, cx),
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
    let area = match target {
        Target::Area(area) | Target::Window { area, .. } => area,
        Target::Display => picture.area(),
    };
    match (purpose, target) {
        (Purpose::Text, _) => copy_text(&picture, area, cx),
        (Purpose::Scroll, _) => {
            let executor = cx.background_executor().clone();
            let capture = async move {
                let wait = async |time| executor.timer(time).await;
                let capture = AreaCapture::new(display, area, wait).await?;
                Ok(async move || capture.capture().await)
            };
            record_scroll(capture, LastArea { display, area }, picture.scale(), cx);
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

/// Ends the selection or the scroll capture without a screenshot.
pub fn cancel(cx: &mut App) {
    finish(cx);
}

/// Ends the scroll capture and uses its image.
pub fn finish_scroll(cx: &mut App) {
    if let Stage::Scrolling { end, .. } = &mut cx.default_global::<Progress>().stage
        && let Some(end) = end.take()
    {
        // The receiver is gone if the capture ended at the same time.
        let _ = end.send(());
    }
}

/// Takes pictures of an area until the user or a limit ends the capture.
///
/// `prepare` returns the function that takes one picture. `scale` is the number
/// of pixels for each point.
fn record_scroll<C>(
    prepare: impl Future<Output = Result<C, Error>> + 'static,
    LastArea { display, area }: LastArea,
    scale: f32,
    cx: &mut App,
) where
    C: AsyncFn() -> Result<Capture, Error> + 'static,
{
    let points = Bounds::new(
        point(px(area.left() / scale), px(area.top() / scale)),
        size(px(area.size.width / scale), px(area.size.height / scale)),
    );
    let (end, receiver) = oneshot::channel();
    let task = cx.spawn(async move |cx| {
        let display_id = cx.update(|cx| windows::display(display, cx));
        // The panel opens first, so macOS knows that the app has a window.
        let panel = scroll_panel::open(points, display_id, cx).await;
        let panel = match panel {
            Ok(panel) => panel,
            Err(error) => {
                cx.update(|cx| {
                    cx.defer(move |cx| {
                        finish(cx);
                        toast::show_error(&format!("Cannot show the panel: {error}"), cx);
                    });
                });
                return;
            }
        };
        let executor = cx.background_executor().clone();
        let recording = match with_timeout(prepare, &executor).await {
            Ok(capture) => {
                let capture = async || with_timeout(capture(), &executor).await;
                let on_status = |status| {
                    let _ = panel.update(cx, |panel, _, cx| panel.set_status(status, cx));
                };
                scroll::record(capture, receiver, on_status, &executor).await
            }
            Err(error) => Err(error),
        };
        // The end drops this task, so it runs in another one.
        cx.update(|cx| cx.defer(move |cx| end_scroll(panel, recording, cx)));
    });
    cx.default_global::<Progress>().stage = Stage::Scrolling {
        end: Some(end),
        task,
    };
}

fn end_scroll(panel: WindowHandle<ScrollPanel>, recording: Result<Recording, Error>, cx: &mut App) {
    finish(cx);
    windows::close(panel, cx);
    match recording {
        Ok(recording) => {
            let warning = recording.warning();
            deliver_from(Source::Scroll { warning }, recording.picture, cx);
        }
        Err(error) => toast::show_error(&error, cx),
    }
}

/// Opens, copies, or saves a new screenshot.
fn deliver(picture: Picture, cx: &mut App) {
    deliver_from(Source::Screen, picture, cx);
}

/// The command that created a screenshot.
#[derive(Debug)]
enum Source {
    /// The user can take the same picture again.
    Screen,
    /// The user scrolled to create the picture.
    Scroll {
        /// Explains which part of the content is missing or can be missing.
        warning: Option<String>,
    },
}

impl Source {
    fn warning(&self) -> Option<&str> {
        match self {
            Self::Screen => None,
            Self::Scroll { warning } => warning.as_deref(),
        }
    }
}

/// Opens, copies, or saves a new screenshot. The message contains the warning of
/// the source.
fn deliver_from(source: Source, picture: Picture, cx: &mut App) {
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
        AfterCapture::Edit => {
            windows::open_editor(picture, state, None, cx);
            if let Some(warning) = source.warning() {
                toast::show_error(warning, cx);
            }
        }
        AfterCapture::Copy => {
            let output = output::copy(job(), cx);
            follow_output(output, cx, move |result, cx| match result {
                Ok(()) => {
                    toast::show_with_warning("Copied the screenshot", source.warning(), cx);
                }
                Err(error) => report_failure("copy", &error, &source, picture, cx),
            });
        }
        AfterCapture::Save => {
            let name = output::file_name(&ZonedDateTime::now());
            let (job, folder, format) = (job(), settings.save_folder(), settings.format);
            let output = cx.background_spawn(async move { job.save_new(&folder, &name, format) });
            follow_output(output, cx, move |result, cx| match result {
                Ok(file) => toast::show_file(file, source.warning(), cx),
                Err(error) => report_failure("save", &error, &source, picture, cx),
            });
        }
    }
}

/// The end of all automatic outputs. The value is `false` after a failure.
type OutputEnd = Shared<oneshot::Receiver<bool>>;

/// The end of the last automatic output, which waits for the earlier outputs.
#[derive(Default)]
struct LastOutput(Option<OutputEnd>);

impl Global for LastOutput {}

/// Calls `show` with the result of an automatic output.
pub fn follow_output<T: 'static>(
    output: Task<Result<T, OutputError>>,
    cx: &mut App,
    show: impl FnOnce(Result<T, OutputError>, &mut App) + 'static,
) {
    let earlier = running_output(cx);
    let (end, receiver) = oneshot::channel();
    cx.default_global::<LastOutput>().0 = Some(receiver.shared());
    set_output_is_running(true);
    cx.spawn(async move |cx| {
        let result = output.await;
        let is_complete = result.is_ok();
        cx.update(|cx| show(result, cx));
        let is_earlier_complete = match earlier {
            Some(earlier) => earlier.await.unwrap_or(true),
            None => true,
        };
        // Only the end of the app waits for the value.
        let _ = end.send(is_complete && is_earlier_complete);
        // A later output can still run.
        cx.update(|cx| set_output_is_running(running_output(cx).is_some()));
    })
    .detach();
}

/// Returns the end of the automatic outputs if one still runs. The value is
/// `false` after a failure.
pub fn running_output(cx: &mut App) -> Option<OutputEnd> {
    let output = cx.default_global::<LastOutput>().0.clone()?;
    output.clone().now_or_never().is_none().then_some(output)
}

/// Shows why the automatic output failed. An editor keeps the picture of a
/// scroll capture, because the user needs much time to create it again.
fn report_failure(
    action: &str,
    error: &OutputError,
    source: &Source,
    picture: Picture,
    cx: &mut App,
) {
    let Source::Scroll { warning } = source else {
        toast::show_error(error, cx);
        return;
    };
    windows::open_unsaved_editor(picture, cx);
    let failure = format!("Cannot {action} the image: {error}. The image is open in the editor");
    let messages: Vec<&str> = [failure.as_str()]
        .into_iter()
        .chain(warning.as_deref())
        .collect();
    toast::show_error(&messages.join(". "), cx);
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

#[cfg(test)]
mod tests {
    use std::{cell::Cell, path::PathBuf};

    use gpui::{AnyWindowHandle, Modifiers, TestAppContext, VisualTestContext};
    use shots_document::rect;

    use super::*;
    use crate::{
        actions, fixtures,
        theme::Theme,
        ui::{editor::Editor, toast::Toast},
    };

    /// Starts a scroll capture of a drawn page. The content moves by 40 pixels
    /// for each picture until `end`.
    fn scroll(end: usize, cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Theme::dark());
            cx.set_global(Settings::default());
            cx.global_mut::<Settings>().sound = CaptureSound::Off;
            actions::init(cx);
            let page = fixtures::screenshot();
            let area = rect(0., 0., page.width() as f32, 300.);
            let scale = page.scale();
            let top = Cell::new(0);
            let capture = async move || {
                let position = top.replace(end.min(top.get() + 40));
                Ok(Capture {
                    image: page
                        .cropped(area.translated(shots_document::point(0., position as f32))),
                    scale,
                })
            };
            let target = LastArea { display: 1, area };
            record_scroll(async move { Ok(capture) }, target, scale, cx);
        });
        cx.run_until_parked();
    }

    fn wait(seconds: u64, cx: &TestAppContext) {
        for _ in 0..seconds * 10 {
            cx.background_executor
                .advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        }
    }

    fn click(button: &'static str, cx: &mut TestAppContext) {
        let panel = |window: &AnyWindowHandle| window.downcast::<ScrollPanel>().is_some();
        let window = cx.windows().into_iter().find(panel).unwrap();
        let mut cx = VisualTestContext::from_window(window, cx);
        cx.run_until_parked();
        let bounds = cx.debug_bounds(button).unwrap();
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    }

    /// Returns the heights of the images in the open editors.
    fn editors(cx: &mut TestAppContext) -> Vec<usize> {
        let windows = cx.windows().into_iter();
        let editors: Vec<_> = windows
            .filter_map(|window| window.downcast::<Editor>())
            .collect();
        editors
            .into_iter()
            .map(|editor| {
                let image = editor.read_with(cx, |editor, _| editor.visible_image());
                image.unwrap()().height()
            })
            .collect()
    }

    /// Returns the text of the visible message.
    fn message(cx: &mut TestAppContext) -> Option<String> {
        let windows = cx.windows().into_iter();
        let mut messages = windows.filter_map(|window| window.downcast::<Toast>());
        let message = messages.next()?;
        Some(
            message
                .read_with(cx, |toast, _| toast.text().to_owned())
                .unwrap(),
        )
    }

    fn is_idle(cx: &mut TestAppContext) -> bool {
        cx.update(|cx| matches!(cx.default_global::<Progress>().stage, Stage::Idle))
    }

    #[gpui::test]
    fn the_button_ends_a_scroll_capture(cx: &mut TestAppContext) {
        scroll(200, cx);
        wait(1, cx);
        assert_eq!(cx.windows().len(), 1, "only the panel is visible");
        click("scroll-done", cx);
        assert_eq!(editors(cx), [500]);
        assert_eq!(cx.windows().len(), 1);
        assert!(is_idle(cx));
    }

    #[gpui::test]
    fn the_same_command_ends_a_scroll_capture(cx: &mut TestAppContext) {
        scroll(200, cx);
        wait(1, cx);
        // Outside a capture, the command would take a picture of the screen.
        assert!(!is_idle(cx));
        // Another command has no effect during the capture.
        cx.update(|cx| start(CaptureKind::Area, cx));
        cx.run_until_parked();
        assert!(!is_idle(cx));
        cx.update(|cx| start(CaptureKind::Scroll, cx));
        cx.run_until_parked();
        assert_eq!(editors(cx), [500]);
        assert!(is_idle(cx));
    }

    #[gpui::test]
    fn a_canceled_scroll_capture_has_no_image(cx: &mut TestAppContext) {
        scroll(200, cx);
        wait(1, cx);
        click("scroll-cancel", cx);
        wait(1, cx);
        assert_eq!(cx.windows().len(), 0);
        assert!(is_idle(cx));
    }

    /// A file at the place of the folder prevents a new file.
    fn select_missing_folder(name: &str, cx: &mut TestAppContext) -> PathBuf {
        let name = format!("shots-test-{}-{name}", std::process::id());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, "").unwrap();
        cx.update(|cx| {
            let settings = cx.global_mut::<Settings>();
            settings.after_capture = AfterCapture::Save;
            settings.folder = Some(file.join("folder"));
        });
        file
    }

    #[gpui::test]
    fn an_editor_shows_a_long_image_after_a_failure(cx: &mut TestAppContext) {
        const FAILURE: &str = "Cannot save the image: the file is not accessible: \
            Not a directory (os error 20). The image is open in the editor";
        scroll(200, cx);
        let file = select_missing_folder("long", cx);
        wait(1, cx);
        click("scroll-done", cx);
        assert_eq!(editors(cx), [500]);
        assert_eq!(message(cx).as_deref(), Some(FAILURE));

        // The message also contains the warning about the content.
        let picture = fixtures::screenshot();
        cx.update(|cx| {
            let warning = Some("Rows can be missing".to_owned());
            deliver_from(Source::Scroll { warning }, picture.clone(), cx);
        });
        cx.run_until_parked();
        assert_eq!(editors(cx), [500, picture.height()]);
        let expected = format!("{FAILURE}. Rows can be missing");
        assert_eq!(message(cx), Some(expected));
        std::fs::remove_file(file).unwrap();
    }

    #[gpui::test]
    fn an_editor_asks_before_a_long_image_is_lost(cx: &mut TestAppContext) {
        scroll(200, cx);
        let file = select_missing_folder("lost", cx);
        wait(1, cx);
        click("scroll-done", cx);
        let editor = |window: &AnyWindowHandle| window.downcast::<Editor>().is_some();
        let window = cx.windows().into_iter().find(editor).unwrap();
        let mut window = VisualTestContext::from_window(window, cx);
        window.dispatch_action(actions::CloseWindow);
        window.run_until_parked();
        assert_eq!(window.pending_prompt().unwrap().0, "Save the screenshot?");
        window.simulate_prompt_answer("Cancel");
        window.run_until_parked();
        assert_eq!(editors(cx), [500]);

        // The clipboard has the image too.
        let mut window =
            VisualTestContext::from_window(cx.windows().into_iter().find(editor).unwrap(), cx);
        window.dispatch_action(actions::CopyImage);
        window.run_until_parked();
        window.dispatch_action(actions::CloseWindow);
        window.run_until_parked();
        assert_eq!(editors(cx), [0; 0]);
        std::fs::remove_file(file).unwrap();
    }

    #[gpui::test]
    fn an_output_runs_until_all_outputs_end(cx: &mut TestAppContext) {
        let is_running = |cx: &mut TestAppContext| cx.update(|cx| running_output(cx).is_some());
        // The outputs end in both orders.
        for first in [0, 1] {
            let mut ends = [(); 2].map(|()| {
                let (end, output) = oneshot::channel::<()>();
                cx.update(|cx| {
                    let output = cx.background_spawn(async move {
                        output.await.unwrap();
                        Ok(())
                    });
                    follow_output(output, cx, |_, _| {});
                });
                Some(end)
            });
            for index in [first, 1 - first] {
                cx.run_until_parked();
                assert!(is_running(cx), "{first} {index}");
                ends[index].take().unwrap().send(()).unwrap();
            }
            cx.run_until_parked();
            assert!(!is_running(cx), "{first}");
        }
    }

    #[gpui::test]
    fn a_normal_capture_has_no_editor_after_a_failure(cx: &mut TestAppContext) {
        scroll(200, cx);
        click("scroll-cancel", cx);
        let file = select_missing_folder("normal", cx);
        cx.update(|cx| deliver(fixtures::screenshot(), cx));
        cx.run_until_parked();
        assert_eq!(editors(cx), [0; 0]);
        let expected = "the file is not accessible: Not a directory (os error 20)";
        assert_eq!(message(cx).as_deref(), Some(expected));
        std::fs::remove_file(file).unwrap();
    }

    #[gpui::test]
    fn a_limit_ends_a_scroll_capture_with_a_message(cx: &mut TestAppContext) {
        scroll(200, cx);
        wait(61, cx);
        assert_eq!(editors(cx), [500]);
        assert_eq!(
            cx.windows().len(),
            2,
            "the editor and a message are visible"
        );
        assert!(is_idle(cx));
    }
}
