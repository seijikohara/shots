//! Explains how to allow the app to record the screen.

use std::time::Duration;

use gpui_kit::{
    App, Context, FocusHandle, Render, Subscription, Task, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
    },
    div,
    prelude::*,
    px, size, text,
};
use shots_macos::{has_screen_access, open_screen_access_settings, request_screen_access};

use crate::{
    assets::IconName,
    theme::{BODY, TITLE, follow_appearance},
    ui::{
        components::{close_window, window_root},
        toast,
    },
    windows,
};

const SIZE: gpui_kit::Size<gpui_kit::Pixels> = size(px(460.), px(330.));
/// The time between two checks of the permission.
const CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// The steps for the user.
const STEPS: [&str; 3] = [
    "Open the System Settings with the button below.",
    "Turn on Shots under Screen & System Audio Recording. \
     If Shots is already on, first remove it from the list. An update causes this state.",
    "Restart Shots. macOS applies the permission after a restart.",
];

/// The window with the explanation.
pub struct Permission {
    focus: FocusHandle,
    _check: Task<()>,
    _appearance: Subscription,
}

/// Shows the window. It closes when the app has the permission.
pub fn show(cx: &mut App) {
    // The first call adds the app to the list in the System Settings.
    request_screen_access();
    windows::show_single(
        "Allow Shots to Record the Screen",
        SIZE,
        cx,
        Permission::new,
    );
}

impl Permission {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let check = cx.spawn_in(window, async move |_, cx| {
            while !has_screen_access() {
                cx.background_executor().timer(CHECK_INTERVAL).await;
            }
            let _ = cx.update(|window, cx| {
                window.remove_window();
                toast::show_shortcut_hint(cx);
            });
        });
        Self {
            focus,
            _check: check,
            _appearance: follow_appearance(window, cx),
        }
    }
}

impl Render for Permission {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let steps = STEPS.iter().zip(1_usize..).map(|(step, number)| {
            div()
                .flex()
                .gap_2()
                .child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .text_color(theme.muted_foreground)
                        // VoiceOver reads the steps in their order without the number.
                        .child(format!("{number}.")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(text!(id = ("step", number), *step)),
                )
        });
        window_root(theme)
            .track_focus(&self.focus)
            .on_action(close_window)
            .flex()
            .flex_col()
            .gap_3()
            .p_6()
            .text_size(BODY)
            .child(
                div()
                    .text_size(TITLE)
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(text!("Shots needs access to the screen")),
            )
            .child(div().text_color(theme.muted_foreground).child(text!(
                "macOS asks for this permission before an app can take a picture of the screen. \
                 Shots has no network functions, so your screenshots stay on this Mac."
            )))
            .child(div().flex().flex_col().gap_1p5().children(steps))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("restart")
                            .label("Restart Shots")
                            .outline()
                            .small()
                            .on_click(|_, _, cx| windows::restart(cx)),
                    )
                    .child(
                        Button::new("open-settings")
                            .label("Open System Settings")
                            .icon(Icon::new(IconName::Shield))
                            .primary()
                            .small()
                            .on_click(|_, _, _| open_screen_access_settings()),
                    ),
            )
    }
}
