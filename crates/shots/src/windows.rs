//! Opens the windows of the app.

use std::{path::PathBuf, rc::Rc, time::Duration};

use gpui_kit::{
    ActivationPolicy, AnyWeakEntity, AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds,
    Context, DisplayId, Entity, Global, Pixels, PlatformDisplay, Render, Size, TitlebarOptions,
    Window, WindowBounds, WindowHandle, WindowOptions, component::Root, point, px, size,
};
use shots_document::State;
use shots_macos::{allow_quit, free_closed_windows, pointer_display, title_bar_height};

use crate::{
    capture,
    picture::Picture,
    ui::{editor::Editor, toast},
};

/// The smallest editor that shows all controls.
const MIN_EDITOR_SIZE: Size<Pixels> = size(px(840.), px(560.));
/// The space for the bars around the image.
const EDITOR_BARS: Size<Pixels> = size(px(46.), px(80.));
/// The space between the image and the bars.
const EDITOR_MARGIN: f32 = 56.;
/// The largest part of the display that a new editor uses.
const MAX_DISPLAY_PART: f32 = 0.9;
/// The distance between a new editor and the last one.
const CASCADE: Pixels = px(24.);

/// The time that macOS needs to remove a closed window from the display.
pub const CLOSE_TIME: Duration = Duration::from_millis(60);

/// Returns the display that contains the pointer.
pub fn display_with_pointer(cx: &App) -> Option<DisplayId> {
    let id = pointer_display()?;
    display(id, cx)
}

/// Returns the display with an identifier of Core Graphics.
pub fn display(id: u32, cx: &App) -> Option<DisplayId> {
    cx.displays()
        .into_iter()
        .map(|display| display.id())
        .find(|display| u64::from(*display) == u64::from(id))
}

/// Returns a display, or the main display.
fn find_display(id: Option<DisplayId>, cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
    cx.displays()
        .into_iter()
        .find(|display| Some(display.id()) == id)
        .or_else(|| cx.primary_display())
}

/// Returns the size of a display, or of the main display.
pub fn display_size(id: Option<DisplayId>, cx: &App) -> Size<Pixels> {
    find_display(id, cx).map_or(MIN_EDITOR_SIZE, |display| display.bounds().size)
}

/// Opens an editor for a screenshot on the display with the pointer.
pub fn open_editor(picture: Picture, state: State, file: Option<PathBuf>, cx: &mut App) {
    open_prepared_editor(picture, state, file, |_| {}, cx);
}

/// Opens an editor that asks before the picture is lost.
pub fn open_unsaved_editor(picture: Picture, cx: &mut App) {
    open_prepared_editor(picture, State::default(), None, Editor::mark_unsaved, cx);
}

fn open_prepared_editor(
    picture: Picture,
    state: State,
    file: Option<PathBuf>,
    prepare: fn(&mut Editor),
    cx: &mut App,
) {
    let display_id = display_with_pointer(cx);
    let available = display_size(display_id, cx);
    let content = editor_size(Editor::natural_size(&picture, &state), available);
    let editors = windows_with::<Editor>(cx).len();
    let offset = CASCADE * editors as f32;
    let origin = point(
        (available.width - content.width) / 2. + offset,
        (available.height - content.height) / 2. + offset,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, content))),
        window_min_size: Some(MIN_EDITOR_SIZE),
        display_id,
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        app_owns_titlebar_drag: true,
        ..WindowOptions::default()
    };
    open(options, cx, move |window, cx| {
        let mut editor = Editor::new(picture, state, file, window, cx);
        prepare(&mut editor);
        editor
    });
}

/// Returns the size of a window that shows the whole image if possible.
fn editor_size(image: Size<Pixels>, display: Size<Pixels>) -> Size<Pixels> {
    let fit = |image: Pixels, bars: Pixels, minimum: Pixels, display: Pixels| {
        let maximum = (display * MAX_DISPLAY_PART).max(minimum);
        (image + px(2. * EDITOR_MARGIN) + bars).clamp(minimum, maximum)
    };
    size(
        fit(
            image.width,
            EDITOR_BARS.width,
            MIN_EDITOR_SIZE.width,
            display.width,
        ),
        fit(
            image.height,
            EDITOR_BARS.height,
            MIN_EDITOR_SIZE.height,
            display.height,
        ),
    )
}

/// Returns the position of a window with a title bar, and the size of its
/// content. `work_area` is the part of the display without the menu bar and
/// without the Dock.
///
/// The content becomes lower if the work area is too small.
fn single_window_bounds(
    content: Size<Pixels>,
    display: Size<Pixels>,
    work_area: Bounds<Pixels>,
    title_bar: Pixels,
) -> Bounds<Pixels> {
    let height = content.height.min(work_area.size.height - title_bar);
    let lowest_top = work_area.bottom() - height - title_bar;
    let origin = point(
        (display.width - content.width) / 2.,
        ((display.height - content.height) / 3.)
            .min(lowest_top)
            .max(work_area.top()),
    );
    Bounds::new(origin, size(content.width, height))
}

/// Opens a window of a fixed size, or shows the existing window of this type.
/// The window is lower on a small display, so its content must scroll.
pub fn show_single<V: Render + 'static>(
    title: &'static str,
    content: Size<Pixels>,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) {
    if let Some((window, _)) = windows_with::<V>(cx).pop() {
        cx.activate(true);
        let result = window.update(cx, |_, window, _| window.activate_window());
        if let Err(error) = result {
            log::warn!("Cannot show the window: {error}");
        }
        return;
    }
    let display_id = display_with_pointer(cx);
    let display = display_size(display_id, cx);
    let work_area = find_display(display_id, cx).map_or_else(
        || Bounds::new(point(px(0.), px(0.)), display),
        |display| display.visible_bounds(),
    );
    // A test has no main thread and no title bar.
    let title_bar = px(title_bar_height().unwrap_or_default());
    let bounds = single_window_bounds(content, display, work_area, title_bar);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id,
        is_resizable: false,
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            ..TitlebarOptions::default()
        }),
        ..WindowOptions::default()
    };
    open(options, cx, build);
}

/// The views in the normal windows. A window knows only its [`Root`], so the app
/// remembers the view inside each root.
#[derive(Default)]
struct Views(Vec<(AnyWindowHandle, AnyWeakEntity)>);

impl Global for Views {}

/// Creates the root of a normal window. The root contains the view from `build`,
/// and draws the tooltips and the messages of the components.
pub fn root<V: Render + 'static>(
    window: &mut Window,
    cx: &mut Context<Root>,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> Root {
    let view = cx.new(|cx| build(window, cx));
    let views = &mut cx.default_global::<Views>().0;
    views.retain(|(_, view)| view.is_upgradable());
    views.push((window.window_handle(), view.downgrade().into()));
    Root::new(view, window, cx)
}

/// Returns the open windows with a view of one type.
pub fn windows_with<V: 'static>(cx: &App) -> Vec<(AnyWindowHandle, Entity<V>)> {
    let Some(Views(views)) = cx.try_global::<Views>() else {
        return Vec::new();
    };
    let open = cx.windows();
    views
        .iter()
        .filter(|(window, _)| open.contains(window))
        .filter_map(|(window, view)| Some((*window, view.upgrade()?.downcast().ok()?)))
        .collect()
}

/// The number of windows with a title bar that the framework creates now.
#[derive(Default)]
struct Opening(usize);

impl Global for Opening {}

/// Opens a window and moves the app to the front.
fn open<V: Render + 'static>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) {
    // An app without a Dock icon has no menu bar and is not in the app switcher.
    cx.default_global::<Opening>().0 += 1;
    update_activation_policy(cx);
    let window = cx.open_window(options, |window, cx| cx.new(|cx| root(window, cx, build)));
    cx.spawn(async move |cx| {
        let result = window.await;
        cx.update(|cx| {
            cx.default_global::<Opening>().0 -= 1;
            match result {
                Ok(_) => cx.activate(true),
                Err(error) => {
                    toast::show_error(&format!("Cannot open a window: {error}"), cx);
                    update_activation_policy(cx);
                }
            }
        });
    })
    .detach();
}

/// Shows the app in the Dock only while it has a normal window, and frees the
/// memory of closed windows.
pub fn follow_open_windows(cx: &mut App) {
    free_closed_windows();
    update_activation_policy(cx);
    cx.on_window_closed(|cx, _| {
        cx.spawn(async move |cx| {
            // The app loses the keyboard focus with the change. AppKit frees a
            // window only if the window has the focus until its end.
            cx.background_executor().timer(CLOSE_TIME).await;
            cx.update(update_activation_policy);
        })
        .detach();
    })
    .detach();
}

/// Returns whether the app has or opens a window with a title bar. A message, a
/// pinned image, and a selection are not such windows.
pub fn has_normal_window(cx: &App) -> bool {
    let is_opening = cx.try_global::<Opening>().is_some_and(|count| count.0 > 0);
    // Only a normal window has a root.
    is_opening
        || cx
            .windows()
            .iter()
            .any(|window| window.downcast::<Root>().is_some())
}

fn update_activation_policy(cx: &mut App) {
    cx.set_activation_policy(if has_normal_window(cx) {
        ActivationPolicy::Regular
    } else {
        ActivationPolicy::Accessory
    });
}

/// Quits the app after the user decided what to do with unsaved annotations.
pub fn quit(cx: &mut App) {
    leave(cx, |cx| cx.quit());
}

/// Starts the app again after the user decided what to do with unsaved
/// annotations.
pub fn restart(cx: &mut App) {
    leave(cx, App::restart);
}

/// Whether a command to leave the app waits for an output or an answer.
#[derive(Default)]
struct Leaving(bool);

impl Global for Leaving {}

/// Asks in each editor with unsaved annotations, and calls `end` afterwards.
/// All windows stay open if the user cancels. A second command during the wait
/// has no effect, because the first command continues.
fn leave(cx: &mut App, end: impl FnOnce(&mut App) + 'static) {
    if std::mem::replace(&mut cx.default_global::<Leaving>().0, true) {
        return;
    }
    cx.spawn(async move |cx| {
        let can_leave = can_leave(cx).await;
        cx.update(|cx| {
            cx.default_global::<Leaving>().0 = false;
            if can_leave {
                allow_quit();
                end(cx);
            }
        });
    })
    .detach();
}

/// Waits for the automatic outputs, and asks in each editor with unsaved
/// annotations. Returns whether the app can end without a loss.
async fn can_leave(cx: &mut AsyncApp) -> bool {
    // Another output can start during the wait.
    while let Some(output) = cx.update(capture::running_output) {
        // A message explains a failure, and an editor can open with the picture. The
        // next command asks in the editor.
        if !output.await.unwrap_or(true) {
            return false;
        }
    }
    let editors = cx.update(|cx| windows_with::<Editor>(cx));
    for (window, editor) in editors {
        // The user can close the window during the question of another one.
        let answer = window.update(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.ask_before_close(window, cx))
        });
        if let Ok(answer) = answer
            && !answer.await
        {
            return false;
        }
    }
    true
}

/// Closes a window. The window can already be closed.
pub fn close<V: 'static>(window: WindowHandle<V>, cx: &mut App) {
    let _ = window.update(cx, |_, window, _| window.remove_window());
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use futures_channel::oneshot;
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::{actions, fixtures, output::OutputError, settings::Settings, theme};

    #[gpui_kit::test]
    fn a_window_counts_while_it_opens(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            cx.set_global(Settings::default());
            actions::init(cx);
            assert!(!has_normal_window(cx));
            open_editor(fixtures::screenshot(), State::default(), None, cx);
            // The framework creates the window later.
            assert!(cx.windows().is_empty());
            assert!(has_normal_window(cx));
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            assert!(has_normal_window(cx));
            for window in cx.windows() {
                window
                    .update(cx, |_, window, _| window.remove_window())
                    .unwrap();
            }
        });
        cx.run_until_parked();
        cx.update(|cx| assert!(!has_normal_window(cx)));
    }

    #[gpui_kit::test]
    fn the_app_stays_open_until_a_capture_has_its_output(cx: &mut TestAppContext) {
        let has_left = Rc::new(Cell::new(false));
        for result in [Ok(()), Err(OutputError::OpenDocument)] {
            let is_complete = result.is_ok();
            let (end, output) = oneshot::channel();
            cx.update(|cx| {
                let output = cx.background_spawn(async move { output.await.unwrap() });
                capture::follow_output(output, cx, |_, _| {});
                let has_left = has_left.clone();
                leave(cx, move |_| has_left.set(true));
            });
            cx.run_until_parked();
            assert!(!has_left.get());
            assert!(end.send(result).is_ok());
            cx.run_until_parked();
            assert_eq!(has_left.replace(false), is_complete);
            // The output ended, so the second command does not wait.
            let second = has_left.clone();
            cx.update(|cx| leave(cx, move |_| second.set(true)));
            cx.run_until_parked();
            assert!(has_left.replace(false));
        }
    }

    /// Starts an automatic output that ends with the message of the sender.
    fn start_output(cx: &mut TestAppContext) -> oneshot::Sender<Result<(), OutputError>> {
        let (end, output) = oneshot::channel();
        cx.update(|cx| {
            let output = cx.background_spawn(async move { output.await.unwrap() });
            capture::follow_output(output, cx, |_, _| {});
        });
        end
    }

    #[gpui_kit::test]
    fn a_second_command_also_waits_for_the_output(cx: &mut TestAppContext) {
        let count = Rc::new(Cell::new(0));
        let leave = |cx: &mut TestAppContext| {
            let count = count.clone();
            cx.update(|cx| leave(cx, move |_| count.set(count.get() + 1)));
            cx.run_until_parked();
        };
        let output = start_output(cx);
        leave(cx);
        leave(cx);
        assert_eq!(count.get(), 0);
        assert!(output.send(Err(OutputError::OpenDocument)).is_ok());
        cx.run_until_parked();
        assert_eq!(count.get(), 0, "a failure keeps the app open");

        let output = start_output(cx);
        leave(cx);
        // Another output can start during the wait.
        let later_output = start_output(cx);
        leave(cx);
        assert!(output.send(Ok(())).is_ok());
        cx.run_until_parked();
        assert_eq!(count.get(), 0);
        assert!(later_output.send(Ok(())).is_ok());
        cx.run_until_parked();
        assert_eq!(count.get(), 1);
    }

    #[test]
    fn a_window_of_a_fixed_size_fits_the_work_area() {
        let content = size(px(520.), px(694.));
        let title_bar = px(28.);
        // The menu bar is 25 points high, and the Dock is 80 points high.
        let bounds = |width: f32, height: f32| {
            let display = size(px(width), px(height));
            let work_area = Bounds::new(
                point(px(0.), px(25.)),
                size(px(width), px(height - 25. - 80.)),
            );
            single_window_bounds(content, display, work_area, title_bar)
        };
        let position = |x: f32, y: f32| point(px(x), px(y));
        // A large display changes nothing.
        let large = bounds(1_920., 1_080.);
        assert_eq!(large.size, content);
        assert_eq!(large.origin.x, px(700.));
        assert!((large.origin.y - px(386. / 3.)).abs() < px(0.01));
        // The window moves up before it becomes lower.
        let medium = bounds(1_280., 830.);
        assert_eq!(medium, Bounds::new(position(380., 28.), content));
        let small = bounds(1_024., 665.);
        let height = px(665. - 25. - 80. - 28.);
        assert_eq!(small.origin, position(252., 25.));
        assert_eq!(small.size, size(px(520.), height));
    }

    #[test]
    fn a_new_editor_fits_the_image_and_the_display() {
        let display = size(px(1_920.), px(1_080.));
        let small = editor_size(size(px(100.), px(80.)), display);
        assert_eq!(small, MIN_EDITOR_SIZE);
        let medium = editor_size(size(px(1_000.), px(600.)), display);
        assert_eq!(medium, size(px(1_158.), px(792.)));
        let large = editor_size(size(px(4_000.), px(3_000.)), display);
        assert_eq!(large, size(px(1_728.), px(972.)));
    }
}
