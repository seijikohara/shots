//! Stateless building blocks that several windows use.

use gpui_kit::{
    App, Div, MouseButton, Window,
    component::{ActiveTheme as _, Theme},
    div,
    prelude::*,
    px, relative,
};

use crate::{
    actions::{CONTROLS_CONTEXT, CloseWindow, Minimize, WINDOW_CONTEXT, Zoom},
    theme::{BODY, shadow},
};

/// The version of the app. `script/bundle` passes the version of a published
/// build to the compiler.
pub const VERSION: &str = match option_env!("SHOTS_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// Identifies the build. `script/bundle` passes the value to the compiler.
pub const BUILD: Option<&str> = option_env!("SHOTS_BUILD");

/// Creates the root element of a window, with the commands and the text style
/// that every window has.
///
/// The commands work only if this element or an element inside it has the
/// keyboard focus. Each window adds its own handler of [`CloseWindow`], because
/// an element runs only its first handler of a command.
pub fn window_root(theme: &Theme) -> Div {
    div()
        .key_context(WINDOW_CONTEXT)
        .on_action(|_: &Minimize, window, _| window.minimize_window())
        .on_action(|_: &Zoom, window, _| window.zoom_window())
        .size_full()
        .bg(theme.background)
        .text_color(theme.foreground)
        .text_size(BODY)
        .line_height(relative(1.4))
}

/// Closes a window that has nothing to save.
pub fn close_window(_: &CloseWindow, window: &mut Window, _: &mut App) {
    window.remove_window();
}

/// Creates a row for controls on a surface that moves the window or that has
/// keys of its own.
///
/// The controls of the library pass the press of the button to the surface below
/// them, and their Return key would reach the key bindings of the editor.
pub fn controls() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .key_context(CONTROLS_CONTEXT)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Creates a surface that appears above other content.
///
/// The library has no component for the surface alone. The surface also appears
/// in windows without `Root`, which the popover of the library needs.
pub fn floating(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .rounded(px(7.))
        .shadow(vec![gpui_kit::BoxShadow {
            color: shadow(cx),
            offset: gpui_kit::point(px(0.), px(4.)),
            blur_radius: px(14.),
            spread_radius: px(0.),
            inset: false,
        }])
        .text_color(theme.foreground)
}
