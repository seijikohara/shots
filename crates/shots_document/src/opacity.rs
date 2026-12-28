//! Finds the transparent parts of an image.
//!
//! The picture of a window has transparent corners, and an image from a file
//! can be transparent everywhere.

use crate::{
    bitmap::{BYTES_PER_PIXEL, Pixels},
    geometry::{Rect, rect},
};

/// The largest transparent corner of a window in pixels.
const WINDOW_CORNER: f32 = 72.;
/// The largest corner relative to the shorter side. A larger corner belongs to
/// an image with another form, such as a circle.
const CORNER_SHARE: f32 = 0.25;

/// A pixel is visible from this alpha value.
const VISIBLE: u8 = 128;

/// Which parts of an image show the things below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opacity {
    /// No part.
    Opaque,
    /// The four corners, like the round corners of a window.
    Corners,
    /// Any part, but no pixel is invisible outside the corners. The edge of a
    /// window can be translucent.
    Translucent,
    /// Any part, like a logo without a background.
    Transparent,
}

impl Opacity {
    /// Measures the pixels in `area`.
    pub fn of(image: &dyn Pixels, area: Rect) -> Self {
        let lowest = |pixels: &[[u8; BYTES_PER_PIXEL]]| {
            let alphas = pixels.iter().map(|pixel| pixel[3]);
            alphas.min().unwrap_or(u8::MAX)
        };
        let corner = corner_size(area) as usize;
        let last_row = (area.size.height as usize).saturating_sub(1);
        let (mut corners, mut middle) = (u8::MAX, u8::MAX);
        for (index, row) in rows(image, area).enumerate() {
            let is_in_corner = index.min(last_row - index) < corner;
            // The corner is never larger than a half of the row.
            let side = if is_in_corner { corner } else { 0 };
            let (left, rest) = row.split_at(side);
            let (center, right) = rest.split_at(rest.len() - side);
            corners = corners.min(lowest(left)).min(lowest(right));
            middle = middle.min(lowest(center));
        }
        match (corners, middle) {
            (u8::MAX, u8::MAX) => Self::Opaque,
            (_, u8::MAX) => Self::Corners,
            (_, VISIBLE..) => Self::Translucent,
            _ => Self::Transparent,
        }
    }
}

/// Returns the side of the squares that contain the transparent corners of a
/// window, in whole pixels.
pub(crate) fn corner_size(area: Rect) -> f32 {
    let shorter = area.size.width.min(area.size.height);
    WINDOW_CORNER.min(shorter * CORNER_SHARE).max(0.).floor()
}

/// Returns `area` without the invisible pixels at both ends of each row. Equal
/// rows are one part.
pub(crate) fn visible_parts(image: &dyn Pixels, area: Rect) -> Vec<Rect> {
    let is_visible = |pixel: &[u8; BYTES_PER_PIXEL]| pixel[3] >= VISIBLE;
    let mut parts: Vec<Rect> = Vec::new();
    for (index, row) in rows(image, area).enumerate() {
        let (Some(first), Some(last)) = (
            row.iter().position(is_visible),
            row.iter().rposition(is_visible),
        ) else {
            continue;
        };
        let part = rect(
            area.left() + first as f32,
            area.top() + index as f32,
            (last + 1 - first) as f32,
            1.,
        );
        match parts.last_mut() {
            Some(above)
                if above.bottom() == part.top()
                    && above.left() == part.left()
                    && above.right() == part.right() =>
            {
                above.size.height += 1.;
            }
            _ => parts.push(part),
        }
    }
    parts
}

/// Returns the pixels of each row in `area`, which must be inside the image.
fn rows(image: &dyn Pixels, area: Rect) -> impl Iterator<Item = &[[u8; BYTES_PER_PIXEL]]> {
    let area = area.rounded().intersection(image.area());
    let (left, width) = (area.left() as usize, area.size.width as usize);
    let (top, height) = (area.top() as usize, area.size.height as usize);
    let (pixels, _) = image.bytes().as_chunks::<BYTES_PER_PIXEL>();
    let length = image.width();
    (top..top + height).filter_map(move |row| {
        let start = row * length + left;
        pixels.get(start..start + width)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::Bitmap;

    /// Returns an opaque image with other alpha values in some pixels.
    fn image(alphas: &[(usize, usize, u8)]) -> Bitmap {
        const WIDTH: usize = 40;
        let mut image = Bitmap::filled(WIDTH, 200, [9, 9, 9, 255]);
        for &(x, y, alpha) in alphas {
            image.bytes_mut()[(y * WIDTH + x) * BYTES_PER_PIXEL + 3] = alpha;
        }
        image
    }

    #[test]
    fn finds_the_transparent_parts() {
        let all = rect(0., 0., 40., 200.);
        for (alphas, expected) in [
            (&[][..], Opacity::Opaque),
            (&[(0, 0, 0)], Opacity::Corners),
            (&[(39, 199, 0)], Opacity::Corners),
            (&[(9, 9, 0)], Opacity::Corners),
            (&[(10, 0, 0)], Opacity::Transparent),
            (&[(0, 10, 0)], Opacity::Transparent),
            (&[(0, 0, 0), (0, 100, 200)], Opacity::Translucent),
            (&[(20, 100, 0)], Opacity::Transparent),
        ] {
            assert_eq!(Opacity::of(&image(alphas), all), expected, "{alphas:?}");
        }
    }

    #[test]
    fn a_crop_can_remove_the_transparent_part() {
        let image = image(&[(0, 0, 0), (39, 0, 0)]);
        let right = rect(10., 0., 30., 200.);
        assert_eq!(Opacity::of(&image, right), Opacity::Corners);
        let below = rect(0., 1., 40., 199.);
        assert_eq!(Opacity::of(&image, below), Opacity::Opaque);
        assert_eq!(visible_parts(&image, below), [below]);
    }

    #[test]
    fn the_visible_parts_have_no_transparent_ends() {
        let image = image(&[(0, 0, 0), (39, 0, 0), (38, 0, 100), (20, 100, 0)]);
        let parts = visible_parts(&image, rect(0., 0., 40., 200.));
        assert_eq!(parts, [rect(1., 0., 37., 1.), rect(0., 1., 40., 199.)]);
        let empty = Bitmap::filled(4, 4, [0; 4]);
        assert_eq!(visible_parts(&empty, rect(0., 0., 4., 4.)), []);
    }
}
