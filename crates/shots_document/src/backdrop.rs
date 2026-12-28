//! A colored area around the screenshot.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{
    bitmap::{BYTES_PER_PIXEL, Bitmap},
    color::Color,
    geometry::{Rect, point, rect},
    opacity::WINDOW_CORNER,
};

/// The opacity of the shadow in its darkest part.
const SHADOW_OPACITY: f32 = 0.45;
/// The blur of the shadow, as a share of the padding.
const SHADOW_BLUR: f32 = 0.28;
/// The distance that the shadow moves down, as a share of the padding.
const SHADOW_OFFSET: f32 = 0.14;

/// The settings of the area around the screenshot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Backdrop {
    /// The colors.
    pub fill: Fill,
    /// The distance between the screenshot and the edge in pixels.
    pub padding: f32,
    /// The radius of the corners of the screenshot in pixels.
    pub corner_radius: f32,
    /// Whether the screenshot has a shadow.
    pub shadow: bool,
}

/// The colors of a [`Backdrop`]. The first color is in the upper left corner,
/// and the second color is in the lower right corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fill(pub Color, pub Color);

impl Fill {
    /// The fills that the user can select.
    pub const PRESETS: [Self; 8] = [
        Self::gradient(0x5B_8D_EF, 0xB0_6A_E8),
        Self::gradient(0xFF_7E_5F, 0xFE_B4_7B),
        Self::gradient(0x11_99_8E, 0x7F_E8_A5),
        Self::gradient(0xF4_5B_8B, 0x7A_4B_D8),
        Self::gradient(0x23_2A_3B, 0x4B_5B_7A),
        Self::gradient(0xE9_EC_F2, 0xC9_D1_DE),
        Self::gradient(0xFF_FF_FF, 0xFF_FF_FF),
        Self::gradient(0x15_17_1C, 0x15_17_1C),
    ];

    const fn gradient(first: u32, second: u32) -> Self {
        Self(Color::rgb(first), Color::rgb(second))
    }
}

/// The position of the images from [`frame`] in the drawing order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// The images cover the corners of the screenshot. This makes the corners
    /// round.
    Above,
    /// The images are visible through the transparent corners of the
    /// screenshot. Windows have such corners.
    Below,
    /// One image is visible through all parts of the screenshot.
    Behind,
}

/// Returns up to four images that surround the screenshot in `area`.
///
/// The images contain the gradient, the shadow, and the round corners, so the
/// drawing code needs only images. The middle has an image only if it is
/// visible, which saves memory.
pub fn frame(backdrop: Backdrop, area: Rect, layer: Layer) -> Vec<(Rect, Arc<Bitmap>)> {
    let painter = Painter::new(backdrop, area, layer);
    let outer = area.expanded(backdrop.padding);
    if layer == Layer::Behind {
        return vec![(outer, Arc::new(painter.paint(outer)))];
    }
    // The upper and the lower part contain the corners.
    let radius = painter.radius.ceil();
    let height = backdrop.padding + radius;
    [
        rect(outer.left(), outer.top(), outer.size.width, height),
        rect(
            outer.left(),
            area.bottom() - radius,
            outer.size.width,
            height,
        ),
        rect(
            outer.left(),
            area.top() + radius,
            backdrop.padding,
            area.size.height - 2. * radius,
        ),
        rect(
            area.right(),
            area.top() + radius,
            backdrop.padding,
            area.size.height - 2. * radius,
        ),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .map(|part| (part, Arc::new(painter.paint(part))))
    .collect()
}

struct Painter {
    backdrop: Backdrop,
    area: Rect,
    outer: Rect,
    radius: f32,
    layer: Layer,
}

impl Painter {
    fn new(backdrop: Backdrop, area: Rect, layer: Layer) -> Self {
        let shorter = area.size.width.min(area.size.height);
        let radius = match layer {
            Layer::Above => backdrop.corner_radius,
            Layer::Below | Layer::Behind => WINDOW_CORNER as f32,
        };
        Self {
            backdrop,
            area,
            outer: area.expanded(backdrop.padding),
            radius: radius.min(shorter / 2.).max(0.),
            layer,
        }
    }

    fn paint(&self, part: Rect) -> Bitmap {
        let (width, height) = (part.size.width as usize, part.size.height as usize);
        // The horizontal and the vertical share of the shadow are independent,
        // so the slow function runs only once for each column and each row.
        let shadow_x: Vec<f32> = (0..width)
            .map(|x| {
                let x = part.left() + x as f32 + 0.5;
                self.shadow(x, self.area.left(), self.area.right())
            })
            .collect();
        let offset = self.backdrop.padding * SHADOW_OFFSET;
        let (top, bottom) = (self.area.top() + offset, self.area.bottom() + offset);

        let mut bytes = Vec::with_capacity(width * height * BYTES_PER_PIXEL);
        for row in 0..height {
            let y = part.top() + row as f32 + 0.5;
            let shadow_y = self.shadow(y, top, bottom);
            for (column, shadow_x) in shadow_x.iter().enumerate() {
                let x = part.left() + column as f32 + 0.5;
                let light = 1. - SHADOW_OPACITY * shadow_x * shadow_y;
                let [blue, green, red] = self.gradient(x, y).map(|value| (value * light) as u8);
                let alpha = (255. * self.coverage(x, y)).round() as u8;
                bytes.extend_from_slice(&[blue, green, red, alpha]);
            }
        }
        Bitmap::new(width, height, bytes)
            .unwrap_or_else(|| Bitmap::filled(0, 0, [0; BYTES_PER_PIXEL]))
    }

    /// Returns the color of the background as blue, green, and red.
    fn gradient(&self, x: f32, y: f32) -> [f32; 3] {
        let across = (x - self.outer.left()) / self.outer.size.width;
        let down = (y - self.outer.top()) / self.outer.size.height;
        let share = ((across + down) / 2.).clamp(0., 1.);
        let Fill(first, second) = self.backdrop.fill;
        let [first, second] = [first, second].map(|color| [color.blue, color.green, color.red]);
        std::array::from_fn(|channel| {
            let (first, second) = (f32::from(first[channel]), f32::from(second[channel]));
            // The addition rounds the result to the nearest number.
            first + (second - first) * share + 0.5
        })
        .map(|value: f32| value.min(255.))
    }

    /// Returns how much of the shadow is at a position on one axis.
    fn shadow(&self, position: f32, start: f32, end: f32) -> f32 {
        let blur = self.backdrop.padding * SHADOW_BLUR;
        if !self.backdrop.shadow || blur <= 0. {
            return 0.;
        }
        let step = |distance: f32| 0.5 + 0.5 * error_function(distance / blur);
        (step(position - start) - step(position - end)).clamp(0., 1.)
    }

    /// Returns which share of a pixel is outside the screenshot.
    fn coverage(&self, x: f32, y: f32) -> f32 {
        if self.layer != Layer::Above {
            return 1.;
        }
        let inner = self.area.expanded(-self.radius);
        let nearest = point(
            x.clamp(inner.left(), inner.right()),
            y.clamp(inner.top(), inner.bottom()),
        );
        (point(x, y).distance(nearest) - self.radius + 0.5).clamp(0., 1.)
    }
}

/// Approximates the integral of the normal distribution. The error is smaller
/// than 0.0005.
fn error_function(x: f32) -> f32 {
    const COEFFICIENTS: [f32; 4] = [0.278_393, 0.230_389, 0.000_972, 0.078_108];
    let size = x.abs();
    let sum = COEFFICIENTS
        .iter()
        .rev()
        .fold(0., |sum, coefficient| (sum + coefficient) * size)
        + 1.;
    (1. - sum.powi(-4)).copysign(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::Pixels as _;

    const BACKDROP: Backdrop = Backdrop {
        fill: Fill(Color::rgb(0xFF_00_00), Color::rgb(0x00_00_FF)),
        padding: 20.,
        corner_radius: 8.,
        shadow: false,
    };

    /// Returns the pixel at a position of the canvas.
    fn pixel(parts: &[(Rect, Arc<Bitmap>)], x: f32, y: f32) -> Option<[u8; 4]> {
        parts
            .iter()
            .find(|(area, _)| area.contains(point(x + 0.5, y + 0.5)))
            .and_then(|(area, image)| {
                image.pixel((x - area.left()) as usize, (y - area.top()) as usize)
            })
    }

    #[test]
    fn the_images_cover_everything_but_the_screenshot() {
        let area = rect(0., 0., 60., 40.);
        let parts = frame(BACKDROP, area, Layer::Above);
        for x in -20..80 {
            for y in -20..60 {
                let (x, y) = (x as f32, y as f32);
                let alpha = pixel(&parts, x, y).map_or(0, |[.., alpha]| alpha);
                let is_inside = area.contains(point(x + 0.5, y + 0.5));
                let is_corner = !(8. ..52.).contains(&x) && !(8. ..32.).contains(&y);
                match (is_inside, is_corner) {
                    (true, false) => assert_eq!(alpha, 0, "({x}, {y})"),
                    (false, _) => assert_eq!(alpha, 255, "({x}, {y})"),
                    (true, true) => {}
                }
            }
        }
        assert_eq!(
            pixel(&parts, 0., 0.).unwrap()[3],
            255,
            "the corner is round"
        );
    }

    #[test]
    fn the_gradient_starts_and_ends_in_opposite_corners() {
        let parts = frame(BACKDROP, rect(0., 0., 60., 40.), Layer::Above);
        let [blue, _, red, _] = pixel(&parts, -20., -20.).unwrap();
        assert!(red > 250 && blue < 5, "{red} {blue}");
        let [blue, _, red, _] = pixel(&parts, 79., 59.).unwrap();
        assert!(red < 5 && blue > 250, "{red} {blue}");
    }

    #[test]
    fn the_shadow_is_darkest_below_the_screenshot() {
        let white = Backdrop {
            fill: Fill(Color::WHITE, Color::WHITE),
            shadow: true,
            ..BACKDROP
        };
        let parts = frame(white, rect(0., 0., 60., 40.), Layer::Above);
        let brightness = |x, y| pixel(&parts, x, y).unwrap()[0];
        assert!(brightness(30., 41.) < brightness(30., -2.));
        assert!(brightness(30., 41.) < brightness(30., 58.));
        assert!(brightness(-20., -20.) > 250);
    }

    #[test]
    fn the_background_is_visible_through_transparent_corners() {
        let area = rect(0., 0., 300., 200.);
        let parts = frame(BACKDROP, area, Layer::Below);
        for (x, y) in [(0., 0.), (299., 0.), (299., 199.), (20., 20.)] {
            assert_eq!(pixel(&parts, x, y).unwrap()[3], 255, "({x}, {y})");
        }
        assert_eq!(pixel(&parts, 150., 100.), None);
    }

    #[test]
    fn the_background_is_visible_through_every_part() {
        let area = rect(0., 0., 300., 200.);
        let parts = frame(BACKDROP, area, Layer::Behind);
        for (x, y) in [(-20., -20.), (0., 0.), (150., 100.), (319., 219.)] {
            assert_eq!(pixel(&parts, x, y).unwrap()[3], 255, "({x}, {y})");
        }
    }

    #[test]
    fn a_small_screenshot_has_a_smaller_radius() {
        for area in [rect(0., 0., 4., 4.), rect(5., 5., 1., 30.)] {
            let parts = frame(BACKDROP, area, Layer::Above);
            assert!(pixel(&parts, -10., -10.).is_some());
        }
    }

    #[test]
    fn the_error_function_matches_known_values() {
        for (x, expected) in [(0., 0.), (0.5, 0.520_5), (1., 0.842_7), (-2., -0.995_3)] {
            let actual = error_function(x);
            assert!((actual - expected).abs() < 6e-4, "{x}: {actual}");
        }
    }
}
