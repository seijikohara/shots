//! Hides a part of an image.
//!
//! The result replaces the original pixels in the exported image. Pixelated and
//! blurred text can be readable for an attacker who knows the font. Only
//! [`Method::Cover`] removes all information.

use serde::{Deserialize, Serialize};

use crate::{
    bitmap::{BYTES_PER_PIXEL, Bitmap, Pixels},
    geometry::Rect,
};

/// The number of passes that make a box blur look like a Gaussian blur.
const BLUR_PASSES: usize = 3;

/// How a redaction hides the image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Method {
    /// Replaces the image with large squares.
    #[default]
    Pixelate,
    /// Makes the image unsharp.
    Blur,
    /// Paints an opaque rectangle.
    Cover,
}

impl Method {
    /// All methods in the order of the controls.
    pub const ALL: [Self; 3] = [Self::Pixelate, Self::Blur, Self::Cover];
}

/// Returns the part of the image in `area` as squares with the given number of
/// pixels on each side.
pub fn pixelate(image: &dyn Pixels, area: Rect, block: usize) -> Bitmap {
    let mut part = image.cropped(area);
    let (width, height) = (part.width(), part.height());
    let block = block.max(1);
    for top in (0..height).step_by(block) {
        for left in (0..width).step_by(block) {
            let rows = top..(top + block).min(height);
            let columns = left..(left + block).min(width);
            let row_range = |row: usize| {
                let start = row * width;
                (start + columns.start) * BYTES_PER_PIXEL..(start + columns.end) * BYTES_PER_PIXEL
            };
            let mut sums = [0_u64; BYTES_PER_PIXEL];
            for row in rows.clone() {
                for pixel in part.bytes()[row_range(row)].as_chunks().0 {
                    add(&mut sums, pixel);
                }
            }
            let average = average(sums, (rows.len() * columns.len()) as u64);
            for row in rows {
                for pixel in part.bytes_mut()[row_range(row)].as_chunks_mut().0 {
                    *pixel = average;
                }
            }
        }
    }
    part
}

/// Adds a pixel to the sums. A transparent pixel does not change the color.
fn add(sums: &mut [u64; BYTES_PER_PIXEL], pixel: &[u8; BYTES_PER_PIXEL]) {
    let [colors @ .., alpha] = pixel.map(u64::from);
    for (sum, color) in sums.iter_mut().zip(colors) {
        *sum += color * alpha;
    }
    sums[BYTES_PER_PIXEL - 1] += alpha;
}

fn average(sums: [u64; BYTES_PER_PIXEL], count: u64) -> [u8; BYTES_PER_PIXEL] {
    let [colors @ .., alpha] = sums;
    let [blue, green, red] = colors.map(|sum| (sum / alpha.max(1)) as u8);
    [blue, green, red, (alpha / count.max(1)) as u8]
}

/// Returns the part of the image in `area` without details that are smaller
/// than `radius` pixels.
pub fn blur(image: &dyn Pixels, area: Rect, radius: usize) -> Bitmap {
    let mut part = image.cropped(area);
    if part.is_empty() || radius == 0 {
        return part;
    }
    let (width, height) = (part.width(), part.height());
    // Colors with a premultiplied alpha value do not leak out of transparent
    // pixels.
    for pixel in part.bytes_mut().as_chunks_mut::<BYTES_PER_PIXEL>().0 {
        let [colors @ .., alpha] = pixel;
        for color in colors {
            *color = (u16::from(*color) * u16::from(*alpha) / 255) as u8;
        }
    }
    // The same function blurs the rows and the columns, because it also swaps
    // both.
    let mut source = part.into_bytes();
    let mut target = vec![0; source.len()];
    for _ in 0..BLUR_PASSES {
        blur_and_transpose(&source, &mut target, width, radius);
        blur_and_transpose(&target, &mut source, height, radius);
    }
    for pixel in source.as_chunks_mut::<BYTES_PER_PIXEL>().0 {
        let [colors @ .., alpha] = pixel;
        for color in colors {
            *color = (u16::from(*color) * 255 / u16::from(*alpha).max(1)).min(255) as u8;
        }
    }
    Bitmap::new(width, height, source).unwrap_or_else(|| image.cropped(Rect::default()))
}

/// Replaces each pixel with the average of its neighbors in the row, and turns
/// the rows into columns.
fn blur_and_transpose(source: &[u8], target: &mut [u8], width: usize, radius: usize) {
    let (source, _) = source.as_chunks::<BYTES_PER_PIXEL>();
    let (target, _) = target.as_chunks_mut::<BYTES_PER_PIXEL>();
    let height = source.len() / width;
    let count = (2 * radius + 1) as u32;
    for (y, row) in source.chunks_exact(width).enumerate() {
        // Outside the row, the first and the last pixel repeat.
        let at = |x: isize| row[x.clamp(0, width as isize - 1) as usize].map(u32::from);
        let reach = radius as isize;
        let mut sums = [0_u32; BYTES_PER_PIXEL];
        for x in -reach..=reach {
            for (sum, value) in sums.iter_mut().zip(at(x)) {
                *sum += value;
            }
        }
        for x in 0..width {
            target[x * height + y] = sums.map(|sum| (sum / count) as u8);
            let (entering, leaving) = (at(x as isize + reach + 1), at(x as isize - reach));
            for ((sum, entering), leaving) in sums.iter_mut().zip(entering).zip(leaving) {
                *sum = *sum + entering - leaving;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::rect;

    /// Black and white columns, like the strokes of a text.
    fn stripes(width: usize, height: usize) -> Bitmap {
        let bytes = (0..width * height)
            .flat_map(|index| {
                let value = if index % width % 2 == 0 { 0 } else { 255 };
                [value, value, value, 255]
            })
            .collect();
        Bitmap::new(width, height, bytes).unwrap()
    }

    #[test]
    fn every_square_has_one_color() {
        let image = stripes(20, 20);
        let result = pixelate(&image, rect(2., 2., 16., 16.), 8);
        assert_eq!((result.width(), result.height()), (16, 16));
        for (x, y) in [(0, 0), (7, 7), (8, 0), (15, 15)] {
            assert_eq!(result.pixel(x, y), Some([127, 127, 127, 255]));
        }
    }

    #[test]
    fn the_last_squares_can_be_smaller() {
        let image = Bitmap::filled(10, 10, [10, 20, 30, 255]);
        let result = pixelate(&image, rect(0., 0., 10., 10.), 7);
        assert!(result.bytes().chunks(4).all(|p| p == [10, 20, 30, 255]));
    }

    #[test]
    fn a_blur_removes_small_details() {
        let image = stripes(40, 40);
        let result = blur(&image, rect(0., 0., 40., 40.), 6);
        for (x, y) in [(20, 20), (21, 20), (10, 30)] {
            let [value, ..] = result.pixel(x, y).unwrap();
            assert!((100..=155).contains(&value), "({x}, {y}): {value}");
        }
    }

    #[test]
    fn a_blur_keeps_a_plain_image_and_its_size() {
        let image = Bitmap::filled(30, 12, [10, 200, 30, 255]);
        let result = blur(&image, rect(0., 0., 30., 12.), 5);
        assert_eq!((result.width(), result.height()), (30, 12));
        assert!(result.bytes().chunks(4).all(|p| p == [10, 200, 30, 255]));
    }

    #[test]
    fn a_blur_can_be_larger_than_the_area() {
        let image = stripes(4, 3);
        let result = blur(&image, rect(0., 0., 4., 3.), 50);
        assert_eq!((result.width(), result.height()), (4, 3));
        assert!(blur(&image, rect(9., 9., 4., 3.), 5).is_empty());
    }

    #[test]
    fn transparent_pixels_do_not_change_the_color() {
        let mut image = Bitmap::filled(2, 1, [200, 100, 50, 255]);
        image.bytes_mut()[4..].fill(0);
        let result = pixelate(&image, rect(0., 0., 2., 1.), 2);
        assert_eq!(result.pixel(0, 0), Some([200, 100, 50, 127]));
    }
}
