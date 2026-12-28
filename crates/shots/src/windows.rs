//! Opens the windows of the app.

use std::path::PathBuf;

use gpui::{
    ActivationPolicy, App, AppContext as _, Bounds, Context, DisplayId, Pixels, Render, Size,
    TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, point, px, size,
};
use shots_document::State;
use shots_macos::pointer_display;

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

/// Opens a window and moves the app to the front.
fn open<V: Render + 'static>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) {
    // An app without a Dock icon has no menu bar and is not in the app switcher.
    cx.set_activation_policy(ActivationPolicy::Regular);
    let window = cx.open_window(options, |window, cx| cx.new(|cx| build(window, cx)));
    cx.spawn(async move |cx| {
        let result = window.await;
        cx.update(|cx| match result {
            Ok(_) => cx.activate(true),
            Err(error) => {
                log::error!("Cannot open a window: {error}");
                update_activation_policy(cx);
            }
        });
    })
    .detach();
}

/// Shows the app in the Dock only while it has a normal window.
pub fn follow_open_windows(cx: &mut App) {
    update_activation_policy(cx);
    cx.on_window_closed(|cx, _| update_activation_policy(cx))
        .detach();
}

fn update_activation_policy(cx: &mut App) {
    let has_normal_window = cx.windows().iter().any(|window| {
        window.downcast::<Editor>().is_some()
            || window.downcast::<Preferences>().is_some()
            || window.downcast::<Permission>().is_some()
    });
    cx.set_activation_policy(if has_normal_window {
        ActivationPolicy::Regular
    } else {
        ActivationPolicy::Accessory
    });
}

/// Closes a window. The window can already be closed.
pub fn close<V: 'static>(window: WindowHandle<V>, cx: &mut App) {
    let _ = window.update(cx, |_, window, _| window.remove_window());
}

#[cfg(test)]
mod tests {
    use super::*;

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
