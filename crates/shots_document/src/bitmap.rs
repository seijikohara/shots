//! Pixels in memory.

use std::fmt;

use crate::geometry::{Rect, rect};

/// The number of bytes for one pixel.
pub const BYTES_PER_PIXEL: usize = 4;

/// Read access to an image.
///
/// The trait allows the window and the document to share one buffer. A
/// screenshot of a large display needs more than 30 MB.
///
/// The pixels are in the sRGB color space. Each one has the bytes blue, green,
/// red, and alpha. The colors are not multiplied by the alpha value. The rows
/// follow each other without a gap, and the top row is the first one.
pub trait Pixels {
    /// Returns the number of columns.
    fn width(&self) -> usize;

    /// Returns the number of rows.
    fn height(&self) -> usize;

    /// Returns the bytes of all pixels.
    fn bytes(&self) -> &[u8];

    /// Returns the area of the whole image.
    fn area(&self) -> Rect {
        rect(0., 0., self.width() as f32, self.height() as f32)
    }

    /// Returns the bytes of the pixel in the given column and row, or `None`
    /// outside the image.
    fn pixel(&self, x: usize, y: usize) -> Option<[u8; BYTES_PER_PIXEL]> {
        if x >= self.width() || y >= self.height() {
            return None;
        }
        let start = (y * self.width() + x) * BYTES_PER_PIXEL;
        self.bytes()
            .get(start..start + BYTES_PER_PIXEL)?
            .try_into()
            .ok()
    }

    /// Copies a part of the image. The result contains only the pixels inside
    /// the image, and it is empty if there are none.
    fn cropped(&self, area: Rect) -> Bitmap {
        let area = area.rounded().intersection(self.area());
        let (left, top) = (area.left() as usize, area.top() as usize);
        let (width, height) = (area.size.width as usize, area.size.height as usize);
        let mut bytes = Vec::with_capacity(width * height * BYTES_PER_PIXEL);
        for row in top..top + height {
            let start = (row * self.width() + left) * BYTES_PER_PIXEL;
            bytes.extend_from_slice(&self.bytes()[start..start + width * BYTES_PER_PIXEL]);
        }
        Bitmap {
            width,
            height,
            bytes,
        }
    }

    /// Returns the image with half the width and half the height.
    ///
    /// The window shows this copy if the zoom is low. The copy needs a quarter
    /// of the memory, and small text does not flicker.
    fn halved(&self) -> Bitmap {
        let (width, height) = (self.width().div_ceil(2), self.height().div_ceil(2));
        let mut bytes = Vec::with_capacity(width * height * BYTES_PER_PIXEL);
        let stride = self.width() * BYTES_PER_PIXEL;
        if stride == 0 {
            return Bitmap::filled(0, 0, [0; BYTES_PER_PIXEL]);
        }
        for rows in self.bytes().chunks(2 * stride) {
            let (upper, lower) = rows.split_at(stride);
            // The last row and the last column have no neighbor.
            let lower = if lower.is_empty() { upper } else { lower };
            let (upper, _) = upper.as_chunks::<BYTES_PER_PIXEL>();
            let (lower, _) = lower.as_chunks::<BYTES_PER_PIXEL>();
            for (above, below) in upper.chunks(2).zip(lower.chunks(2)) {
                let (a, b) = (above[0], above[above.len() - 1]);
                let (c, d) = (below[0], below[below.len() - 1]);
                bytes.extend_from_slice(&average([a, b, c, d]));
            }
        }
        Bitmap {
            width,
            height,
            bytes,
        }
    }
}

/// Returns the average of four pixels. A transparent pixel does not change the
/// color.
fn average(pixels: [[u8; BYTES_PER_PIXEL]; 4]) -> [u8; BYTES_PER_PIXEL] {
    let alpha: u32 = pixels.iter().map(|pixel| u32::from(pixel[3])).sum();
    let channel = |index: usize| {
        let sum: u32 = pixels
            .iter()
            .map(|pixel| u32::from(pixel[index]) * u32::from(pixel[3]))
            .sum();
        ((sum + alpha / 2) / alpha.max(1)) as u8
    };
    [channel(0), channel(1), channel(2), ((alpha + 2) / 4) as u8]
}

/// An image that owns its pixels.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    width: usize,
    height: usize,
    bytes: Vec<u8>,
}

impl Bitmap {
    /// Creates an image from its pixels. Returns `None` if the number of bytes
    /// does not match the size.
    pub fn new(width: usize, height: usize, bytes: Vec<u8>) -> Option<Self> {
        let expected = width.checked_mul(height)?.checked_mul(BYTES_PER_PIXEL)?;
        (bytes.len() == expected).then_some(Self {
            width,
            height,
            bytes,
        })
    }

    /// Creates an image in which every pixel has the same bytes.
    pub fn filled(width: usize, height: usize, pixel: [u8; BYTES_PER_PIXEL]) -> Self {
        Self {
            width,
            height,
            bytes: pixel.repeat(width * height),
        }
    }

    /// Returns the bytes of all pixels for a change.
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    /// Returns the bytes of all pixels without a copy.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Returns whether the image has no pixels.
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

impl Pixels for Bitmap {
    fn width(&self) -> usize {
        self.width
    }

    fn height(&self) -> usize {
        self.height
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl fmt::Debug for Bitmap {
    /// Writes only the size, because a log must not contain a screenshot.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Bitmap({} x {})", self.width, self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(width: u8, height: u8) -> Bitmap {
        let bytes = (0..width * height)
            .flat_map(|number| [number, 0, 0, 255])
            .collect();
        Bitmap::new(width.into(), height.into(), bytes).unwrap()
    }

    #[test]
    fn a_crop_contains_the_pixels_of_the_area() {
        let image = numbered(4, 3);
        let part = image.cropped(rect(1., 1., 2., 2.));
        assert_eq!((part.width(), part.height()), (2, 2));
        let numbers: Vec<u8> = part.bytes().iter().copied().step_by(4).collect();
        assert_eq!(numbers, [5, 6, 9, 10]);
    }

    #[test]
    fn a_crop_ends_at_the_edge_of_the_image() {
        let image = numbered(4, 3);
        let part = image.cropped(rect(3., 2., 10., 10.));
        assert_eq!((part.width(), part.height()), (1, 1));
        assert!(image.cropped(rect(50., 50., 5., 5.)).is_empty());
        assert!(image.cropped(rect(-9., -9., 5., 5.)).is_empty());
    }

    #[test]
    fn the_number_of_bytes_must_match_the_size() {
        assert!(Bitmap::new(2, 2, vec![0; 16]).is_some());
        assert!(Bitmap::new(2, 2, vec![0; 15]).is_none());
        assert!(Bitmap::new(usize::MAX, 2, Vec::new()).is_none());
    }

    #[test]
    fn reads_single_pixels() {
        let image = numbered(4, 3);
        assert_eq!(image.pixel(2, 1), Some([6, 0, 0, 255]));
        assert_eq!(image.pixel(4, 0), None);
        assert_eq!(image.pixel(0, 3), None);
    }

    #[test]
    fn half_of_an_image_contains_the_average_colors() {
        let half = numbered(4, 2).halved();
        assert_eq!((half.width(), half.height()), (2, 1));
        assert_eq!(half.pixel(0, 0), Some([3, 0, 0, 255]));
        assert_eq!(half.pixel(1, 0), Some([5, 0, 0, 255]));

        let odd = numbered(3, 3).halved();
        assert_eq!((odd.width(), odd.height()), (2, 2));
        assert_eq!(odd.pixel(1, 1), Some([8, 0, 0, 255]));
    }

    #[test]
    fn the_debug_output_contains_no_pixels() {
        assert_eq!(format!("{:?}", numbered(4, 3)), "Bitmap(4 x 3)");
    }
}
