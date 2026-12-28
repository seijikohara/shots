//! Opens the windows of the app.

use std::{path::PathBuf, time::Duration};

use gpui::{
    ActivationPolicy, App, AppContext as _, Bounds, Context, DisplayId, Global, Pixels, Render,
    Size, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, point, px, size,
};
use shots_document::State;
use shots_macos::{allow_quit, free_closed_windows, pointer_display};

use crate::{
    picture::Picture,
    ui::{editor::Editor, permission::Permission, preferences::Preferences},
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

/// Returns the size of a display, or of the main display.
pub fn display_size(id: Option<DisplayId>, cx: &App) -> Size<Pixels> {
    cx.displays()
        .into_iter()
        .find(|display| Some(display.id()) == id)
        .or_else(|| cx.primary_display())
        .map_or(MIN_EDITOR_SIZE, |display| display.bounds().size)
}

/// Opens an editor for a screenshot on the display with the pointer.
pub fn open_editor(picture: Picture, state: State, file: Option<PathBuf>, cx: &mut App) {
    let display_id = display_with_pointer(cx);
    let available = display_size(display_id, cx);
    let content = editor_size(Editor::natural_size(&picture, &state), available);
    let editors = cx
        .windows()
        .iter()
        .filter(|window| window.downcast::<Editor>().is_some())
        .count();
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
    open(options, cx, |window, cx| {
        Editor::new(picture, state, file, window, cx)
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

/// Opens a window of a fixed size, or shows the existing window of this type.
pub fn show_single<V: Render + 'static>(
    title: &'static str,
    content: Size<Pixels>,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) {
    let existing = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<V>());
    if let Some(window) = existing {
        cx.activate(true);
        let result = window.update(cx, |_, window, _| window.activate_window());
        if let Err(error) = result {
            log::warn!("Cannot show the window: {error}");
        }
        return;
    }
    let display_id = display_with_pointer(cx);
    let available = display_size(display_id, cx);
    let origin = point(
        (available.width - content.width) / 2.,
        (available.height - content.height) / 3.,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, content))),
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
    let window = cx.open_window(options, |window, cx| cx.new(|cx| build(window, cx)));
    cx.spawn(async move |cx| {
        let result = window.await;
        cx.update(|cx| {
            cx.default_global::<Opening>().0 -= 1;
            match result {
                Ok(_) => cx.activate(true),
                Err(error) => {
                    log::error!("Cannot open a window: {error}");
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
    is_opening
        || cx.windows().iter().any(|window| {
            window.downcast::<Editor>().is_some()
                || window.downcast::<Preferences>().is_some()
                || window.downcast::<Permission>().is_some()
        })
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

/// Asks in each editor with unsaved annotations, and calls `end` afterwards.
/// All windows stay open if the user cancels.
fn leave(cx: &mut App, end: impl FnOnce(&mut App) + 'static) {
    let editors: Vec<WindowHandle<Editor>> = cx
        .windows()
        .iter()
        .filter_map(|window| window.downcast::<Editor>())
        .collect();
    cx.spawn(async move |cx| {
        for editor in editors {
            // The user can close the window during the question of another one.
            let answer =
                editor.update(cx, |editor, window, cx| editor.ask_before_close(window, cx));
            if let Ok(answer) = answer
                && !answer.await
            {
                return;
            }
        }
        cx.update(|cx| {
            allow_quit();
            end(cx);
        });
    })
    .detach();
}

/// Closes a window. The window can already be closed.
pub fn close<V: 'static>(window: WindowHandle<V>, cx: &mut App) {
    let _ = window.update(cx, |_, window, _| window.remove_window());
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::{actions, fixtures, settings::Settings, theme::Theme};

    #[gpui::test]
    fn a_window_counts_while_it_opens(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Theme::dark());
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
