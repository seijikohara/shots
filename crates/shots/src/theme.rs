//! Colors of the user interface.
//!
//! The screenshot is the only colorful part of a window. Everything around it
//! is a neutral gray, like the desk of a print shop, so the interface does not
//! change how the colors of the screenshot look.
//!
//! Selections, handles, and crop marks use one light blue. Print shops drew
//! guides in this color, because their cameras could not see it. The same is
//! true here: nothing in this color is part of an exported image.

use gpui::{App, Context, FontFeatures, Global, Hsla, Subscription, Window, WindowAppearance, rgb};

/// The color of guides on top of a screenshot. It has the same value in both
/// appearances, because the screenshot does not change.
pub fn guide() -> Hsla {
    color(0x2B_B5_E8)
}

/// The colors of one appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// The surface behind the screenshot.
    pub desk: Hsla,
    /// The background of bars and windows.
    pub panel: Hsla,
    /// The background of controls.
    pub control: Hsla,
    /// The background of a control below the pointer.
    pub hover: Hsla,
    /// The background of tooltips and messages.
    pub floating: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    /// The background of the active tool. The icon has the color of the panel.
    pub active: Hsla,
    pub focus_ring: Hsla,
    pub critical: Hsla,
    pub shadow: Hsla,
}

impl Global for Theme {}

impl Theme {
    /// Returns the theme that matches the appearance of macOS.
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            desk: color(0x3E_44_49),
            panel: color(0x22_26_29),
            control: color(0xEB_EE_F0).opacity(0.1),
            hover: color(0xEB_EE_F0).opacity(0.07),
            floating: color(0x2E_33_37),
            border: color(0x34_3A_3F),
            text: color(0xEB_EE_F0),
            text_muted: color(0xA3_AC_B3),
            active: color(0xEB_EE_F0),
            focus_ring: color(0x6F_CD_F0),
            critical: color(0xF2_7D_74),
            shadow: gpui::black().opacity(0.4),
        }
    }

    pub fn light() -> Self {
        Self {
            desk: color(0xC6_CB_CF),
            panel: color(0xF4_F5_F6),
            control: color(0x1D_23_28).opacity(0.08),
            hover: color(0x1D_23_28).opacity(0.05),
            floating: color(0xFF_FF_FF),
            border: color(0xD6_DA_DD),
            text: color(0x1D_23_28),
            text_muted: color(0x55_60_69),
            active: color(0x1D_23_28),
            focus_ring: color(0x0B_7F_AB),
            critical: color(0xBE_2B_2B),
            shadow: color(0x1D_23_28).opacity(0.2),
        }
    }
}

/// Access to the current theme.
pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

/// Keeps the theme in step with the appearance of macOS. The root view of every
/// window needs a subscription, because macOS reports the change to each window.
pub fn follow_appearance<T: 'static>(window: &mut Window, cx: &mut Context<T>) -> Subscription {
    cx.observe_window_appearance(window, |_, window, cx| {
        let theme = Theme::for_appearance(window.appearance());
        if *cx.theme() != theme {
            cx.set_global(theme);
            cx.refresh_windows();
        }
    })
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
    use gpui::Rgba;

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

    #[test]
    fn texts_and_controls_are_visible() {
        for theme in [Theme::dark(), Theme::light()] {
            for (color, background, minimum) in [
                (theme.text, theme.panel, MIN_TEXT_CONTRAST),
                (theme.text_muted, theme.panel, MIN_TEXT_CONTRAST),
                (theme.text_muted, theme.floating, MIN_TEXT_CONTRAST),
                (theme.critical, theme.panel, MIN_TEXT_CONTRAST),
                (theme.panel, theme.active, MIN_TEXT_CONTRAST),
                (theme.focus_ring, theme.panel, MIN_CONTROL_CONTRAST),
            ] {
                let contrast = contrast(color, background);
                assert!(contrast >= minimum, "{color} on {background}: {contrast}");
            }
        }
    }
}
