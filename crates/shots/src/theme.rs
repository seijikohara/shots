//! The colors and the text sizes.
//!
//! The screenshot is the only colorful part of a window. Everything around it
//! is a neutral gray, like the desk of a print shop, so the interface does not
//! change how the colors of the screenshot look. The file `theme.json` contains
//! the colors of the components. This module adds the colors that only the
//! drawings of the app use.
//!
//! Selections, handles, and crop marks use one light blue. Print shops drew
//! guides in this color, because their cameras could not see it. The same is
//! true here: nothing in this color is part of an exported image.

use std::rc::Rc;

use gpui_kit::{
    App, Context, FontFeatures, Global, Hsla, Rems, Subscription, Window, WindowAppearance,
    component::{ActiveTheme as _, Theme, ThemeConfig, ThemeMode, ThemeSet},
    rems, rgb,
};

/// The text size of titles.
pub const TITLE: Rems = rems(1.);
/// The text size of texts and controls.
pub const BODY: Rems = rems(0.8125);
/// The text size of secondary information.
pub const CAPTION: Rems = rems(0.71875);

const THEMES: &str = include_str!("../assets/theme.json");

/// The themes of the light and the dark appearance.
struct Themes {
    light: Rc<ThemeConfig>,
    dark: Rc<ThemeConfig>,
}

impl Global for Themes {}

/// Installs the colors, and selects the current appearance of macOS.
///
/// Call the function once, after `gpui_kit::init`.
pub fn init(cx: &mut App) {
    let (light, dark) = load();
    cx.set_global(Themes {
        light: Rc::new(light),
        dark: Rc::new(dark),
    });
    apply(cx.window_appearance(), cx);
}

/// Changes the colors to an appearance.
pub fn apply(appearance: WindowAppearance, cx: &mut App) {
    let themes = cx.global::<Themes>();
    let (light, dark) = (themes.light.clone(), themes.dark.clone());
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    Theme::change(appearance, None, cx);
}

fn load() -> (ThemeConfig, ThemeConfig) {
    let set: ThemeSet = serde_json::from_str(THEMES).expect("the embedded themes are valid");
    let find = |mode| {
        set.themes
            .iter()
            .find(|theme| theme.mode == mode)
            .expect("the file contains both themes")
            .clone()
    };
    (find(ThemeMode::Light), find(ThemeMode::Dark))
}

/// Keeps the theme in step with the appearance of macOS. The view of every
/// normal window needs a subscription, because macOS reports the change to each
/// window.
pub fn follow_appearance<T: 'static>(window: &mut Window, cx: &mut Context<T>) -> Subscription {
    cx.observe_window_appearance(window, |_, window, cx| {
        let appearance = window.appearance();
        if cx.theme().mode != ThemeMode::from(appearance) {
            apply(appearance, cx);
            cx.refresh_windows();
        }
    })
}

/// The color of guides on top of a screenshot. It has the same value in both
/// appearances, because the screenshot does not change.
pub fn guide() -> Hsla {
    color(0x2B_B5_E8)
}

/// Returns the color of the surface behind the screenshot.
pub fn desk(cx: &App) -> Hsla {
    color(if cx.theme().is_dark() {
        0x3E_44_49
    } else {
        0xC6_CB_CF
    })
}

/// Returns the color of the shadow below a floating surface.
pub fn shadow(cx: &App) -> Hsla {
    if cx.theme().is_dark() {
        gpui_kit::black().opacity(0.4)
    } else {
        color(0x1D_23_28).opacity(0.2)
    }
}

/// Gives every digit the same width, so changing values do not shift.
pub fn tabular_digits() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".to_owned(), 1)]))
}

fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Rgba, TestAppContext};

    use super::*;

    /// The contrast that WCAG 2 requires for small text.
    const MIN_TEXT_CONTRAST: f32 = 4.5;
    /// The contrast that WCAG 2 requires for controls.
    const MIN_CONTROL_CONTRAST: f32 = 3.;

    fn luminance(color: Hsla) -> f32 {
        let Rgba { r, g, b, .. } = color.into();
        let [r, g, b] = [r, g, b].map(|channel| {
            if channel <= 0.040_45 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[gpui_kit::test]
    fn texts_and_controls_are_visible(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            init(cx);
            for appearance in [WindowAppearance::Dark, WindowAppearance::Light] {
                apply(appearance, cx);
                let theme = cx.theme();
                for (color, background, minimum) in [
                    (theme.foreground, theme.background, MIN_TEXT_CONTRAST),
                    (theme.foreground, theme.accent, MIN_TEXT_CONTRAST),
                    (theme.foreground, theme.secondary_active, MIN_TEXT_CONTRAST),
                    (theme.foreground, theme.sidebar, MIN_TEXT_CONTRAST),
                    (theme.foreground, theme.sidebar_accent, MIN_TEXT_CONTRAST),
                    (theme.muted_foreground, theme.background, MIN_TEXT_CONTRAST),
                    (theme.muted_foreground, theme.sidebar, MIN_TEXT_CONTRAST),
                    (theme.muted_foreground, theme.popover, MIN_TEXT_CONTRAST),
                    (theme.danger, theme.background, MIN_TEXT_CONTRAST),
                    (theme.danger_foreground, theme.danger, MIN_TEXT_CONTRAST),
                    (theme.link, theme.background, MIN_TEXT_CONTRAST),
                    (theme.primary_foreground, theme.primary, MIN_TEXT_CONTRAST),
                    (theme.ring, theme.background, MIN_CONTROL_CONTRAST),
                    (theme.switch, theme.background, MIN_CONTROL_CONTRAST),
                ] {
                    let contrast = contrast(color, background);
                    assert!(
                        contrast >= minimum,
                        "{appearance:?}: {color} on {background}: {contrast}"
                    );
                }
            }
        });
    }
}
