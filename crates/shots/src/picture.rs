//! A screenshot in memory.

use std::sync::Arc;

use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};
use shots_document::{Bitmap, Pixels, Rect, Size, size};
use shots_macos::Capture;

/// An image that the document and the window share.
///
/// A copy is cheap, because all copies use the same pixels.
#[derive(Clone, Debug)]
pub struct Picture {
    image: Arc<RenderImage>,
    /// The number of pixels for each point.
    scale: f32,
}

impl Picture {
    /// Creates a picture without a copy of the pixels.
    pub fn new(bitmap: Bitmap, scale: f32) -> Self {
        Self {
            image: render_image(bitmap),
            scale,
        }
    }

    /// Returns the image for the window.
    pub fn image(&self) -> &Arc<RenderImage> {
        &self.image
    }

    /// Returns the number of pixels for each point.
    pub const fn scale(&self) -> f32 {
        self.scale
    }

    /// Returns the size in pixels.
    pub fn size(&self) -> Size {
        size(self.width() as f32, self.height() as f32)
    }

    /// Returns a copy of a part of the picture.
    pub fn part(&self, area: Rect) -> Self {
        Self::new(self.cropped(area), self.scale)
    }
}

impl From<Capture> for Picture {
    fn from(capture: Capture) -> Self {
        Self::new(capture.image, capture.scale)
    }
}

impl Pixels for Picture {
    fn width(&self) -> usize {
        self.image.size(0).width.0.unsigned_abs() as usize
    }

    fn height(&self) -> usize {
        self.image.size(0).height.0.unsigned_abs() as usize
    }

    fn bytes(&self) -> &[u8] {
        self.image.as_bytes(0).unwrap_or_default()
    }
}

/// Converts a bitmap for the window. Both have the same order of bytes.
pub fn render_image(bitmap: Bitmap) -> Arc<RenderImage> {
    let (width, height) = (bitmap.width() as u32, bitmap.height() as u32);
    let buffer = RgbaImage::from_raw(width, height, bitmap.into_bytes()).unwrap_or_default();
    Arc::new(RenderImage::new([Frame::new(buffer)]))
}

/// The copies of a picture for low zoom factors.
///
/// Only one copy exists at a time. A window with a large screenshot therefore
/// needs little graphics memory.
#[derive(Debug, Default)]
pub struct Thumbnail(Option<(u32, Arc<RenderImage>)>);

impl Thumbnail {
    /// The largest number of times that the size of a copy is divided by two.
    const MAX_REDUCTIONS: u32 = 5;

    /// Returns an image that has at least one pixel for each pixel on the
    /// display. `density` is the number of pixels on the display for one pixel
    /// of the picture.
    ///
    /// The second value is an image that the window does not need any more.
    pub fn image(
        &mut self,
        picture: &Picture,
        density: f32,
    ) -> (Arc<RenderImage>, Option<Arc<RenderImage>>) {
        let reductions = Self::reductions(density);
        if let Some((current, image)) = &self.0
            && *current == reductions
        {
            return (image.clone(), None);
        }
        let image = match reductions {
            0 => picture.image().clone(),
            _ => {
                let half = picture.halved();
                render_image((1..reductions).fold(half, |image, _| image.halved()))
            }
        };
        let old = self.0.replace((reductions, image.clone()));
        (image, old.map(|(_, image)| image))
    }

    fn reductions(density: f32) -> u32 {
        // A small tolerance prevents a change at the exact factor.
        let factor = (1. / density.max(f32::EPSILON)).log2() + 0.01;
        (factor.max(0.) as u32).min(Self::MAX_REDUCTIONS)
    }
}

#[cfg(test)]
mod tests {
    use shots_document::rect;

    use super::*;

    #[test]
    fn a_picture_shares_its_pixels() {
        let bitmap = Bitmap::filled(8, 4, [1, 2, 3, 255]);
        let address = bitmap.bytes().as_ptr();
        let picture = Picture::new(bitmap, 2.);
        assert_eq!(picture.bytes().as_ptr(), address);
        assert_eq!(picture.clone().bytes().as_ptr(), address);
        assert_eq!(picture.size(), size(8., 4.));
        assert_eq!(picture.part(rect(1., 1., 3., 2.)).size(), size(3., 2.));
    }

    #[test]
    fn a_thumbnail_has_enough_pixels() {
        for (density, expected) in [(2., 0), (1., 0), (0.6, 0), (0.5, 1), (0.26, 1), (0.2, 2)] {
            assert_eq!(Thumbnail::reductions(density), expected, "{density}");
        }
        assert_eq!(Thumbnail::reductions(0.), Thumbnail::MAX_REDUCTIONS);
    }

    #[test]
    fn only_one_thumbnail_exists() {
        let picture = Picture::new(Bitmap::filled(64, 32, [1, 2, 3, 255]), 1.);
        let mut thumbnail = Thumbnail::default();
        let (full, old) = thumbnail.image(&picture, 1.);
        assert!(Arc::ptr_eq(&full, picture.image()) && old.is_none());
        let (small, old) = thumbnail.image(&picture, 0.25);
        assert_eq!(small.size(0).width.0, 16);
        assert!(old.is_some_and(|old| Arc::ptr_eq(&old, &full)));
        let (same, old) = thumbnail.image(&picture, 0.24);
        assert!(Arc::ptr_eq(&same, &small) && old.is_none());
    }
}
