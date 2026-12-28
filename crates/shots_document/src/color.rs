//! Colors in the sRGB color space.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A color with straight, not premultiplied, alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Color {
    /// The red channel.
    pub red: u8,
    /// The green channel.
    pub green: u8,
    /// The blue channel.
    pub blue: u8,
    /// The opacity. 255 is opaque.
    pub alpha: u8,
}

/// Explains why a text is not a [`Color`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a color in the format #RRGGBB or #RRGGBBAA")]
pub struct ParseColorError(String);

impl Color {
    /// Opaque white.
    pub const WHITE: Self = Self::rgb(0xFF_FF_FF);
    /// Opaque black.
    pub const BLACK: Self = Self::rgb(0x00_00_00);

    /// The colors that the user can select for an annotation.
    ///
    /// The first color is the default. Each color stays visible on light and on
    /// dark screenshots.
    pub const PALETTE: [Self; 8] = [
        Self::rgb(0xFF_2D_55),
        Self::rgb(0xFF_8A_00),
        Self::rgb(0xFF_CC_00),
        Self::rgb(0x1F_B1_41),
        Self::rgb(0x0A_7A_FF),
        Self::rgb(0x9B_4D_F0),
        Self::rgb(0x11_14_18),
        Self::WHITE,
    ];

    /// Creates an opaque color from a number such as `0xFF2D55`.
    pub const fn rgb(hex: u32) -> Self {
        let [_, red, green, blue] = hex.to_be_bytes();
        Self {
            red,
            green,
            blue,
            alpha: 255,
        }
    }

    /// Returns the color with the given opacity between 0 and 1.
    pub fn with_opacity(self, opacity: f32) -> Self {
        Self {
            alpha: (opacity.clamp(0., 1.) * 255.).round() as u8,
            ..self
        }
    }

    /// Returns the brightness that a person perceives, between 0 and 1.
    pub fn brightness(self) -> f32 {
        let [red, green, blue] = [self.red, self.green, self.blue].map(f32::from);
        (0.299 * red + 0.587 * green + 0.114 * blue) / 255.
    }

    /// Returns black or white, whichever is easier to read on this color.
    pub fn contrasting(self) -> Self {
        /// Yellow gets black text, and orange gets white text.
        const THRESHOLD: f32 = 0.7;
        if self.brightness() > THRESHOLD {
            Self::rgb(0x11_14_18)
        } else {
            Self::WHITE
        }
    }

    /// Returns the bytes in the order blue, green, red, alpha, which the
    /// [bitmaps](crate::Bitmap) use.
    pub const fn to_bgra(self) -> [u8; 4] {
        [self.blue, self.green, self.red, self.alpha]
    }
}

impl fmt::Display for Color {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            red,
            green,
            blue,
            alpha,
        } = self;
        write!(formatter, "#{red:02X}{green:02X}{blue:02X}")?;
        if *alpha == u8::MAX {
            return Ok(());
        }
        write!(formatter, "{alpha:02X}")
    }
}

impl From<Color> for String {
    fn from(color: Color) -> Self {
        color.to_string()
    }
}

impl TryFrom<String> for Color {
    type Error = ParseColorError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let parse = || {
            let digits = text.strip_prefix('#')?;
            if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            let number = u32::from_str_radix(digits, 16).ok()?;
            match digits.len() {
                6 => Some(Self::rgb(number)),
                8 => {
                    let [red, green, blue, alpha] = number.to_be_bytes();
                    Some(Self {
                        red,
                        green,
                        blue,
                        alpha,
                    })
                }
                _ => None,
            }
        };
        parse().ok_or(ParseColorError(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_format_keeps_the_color() {
        for color in [
            Color::PALETTE[0],
            Color::BLACK,
            Color::WHITE.with_opacity(0.5),
        ] {
            assert_eq!(Color::try_from(String::from(color)), Ok(color));
        }
    }

    #[test]
    fn rejects_texts_that_are_not_colors() {
        for text in ["", "#", "FF2D55", "#FF2D5", "#+F2D55", "#GG2D55", "#赤赤"] {
            assert!(Color::try_from(text.to_owned()).is_err(), "{text}");
        }
    }

    #[test]
    fn text_on_a_light_color_is_dark() {
        assert_ne!(Color::WHITE.contrasting(), Color::WHITE);
        assert_ne!(Color::rgb(0xFF_CC_00).contrasting(), Color::WHITE);
        assert_eq!(Color::rgb(0xFF_2D_55).contrasting(), Color::WHITE);
        assert_eq!(Color::BLACK.contrasting(), Color::WHITE);
    }
}
