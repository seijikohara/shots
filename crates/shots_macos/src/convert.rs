//! Conversions between the images of the document and Core Graphics.

use std::{ffi::c_void, ptr, sync::Arc};

use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGContext,
    CGDataProvider, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use shots_document::{BYTES_PER_PIXEL, Bitmap, Pixels as _, Rect};

use crate::Error;

const BITS_PER_CHANNEL: usize = 8;
/// The largest number of pixels of an image. An image with this size needs 1 GB.
/// A small file can contain an image that needs more memory than the Mac has.
const MAX_PIXELS: usize = 1 << 28;

/// Returns the color space of all images.
pub fn srgb() -> Option<CFRetained<CGColorSpace>> {
    // SAFETY: The constant is a valid string during the whole runtime.
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
}

/// Converts a rectangle without a change of the direction of the y axis.
pub fn cg_rect(rect: Rect) -> CGRect {
    CGRect::new(
        CGPoint::new(rect.left().into(), rect.top().into()),
        CGSize::new(rect.size.width.into(), rect.size.height.into()),
    )
}

/// Converts a rectangle without a change of the direction of the y axis.
pub fn from_cg_rect(rect: CGRect) -> Rect {
    shots_document::rect(
        rect.origin.x as f32,
        rect.origin.y as f32,
        rect.size.width as f32,
        rect.size.height as f32,
    )
}

/// Returns an error if an image with this size has no pixels or too many pixels.
pub fn check_size(width: usize, height: usize) -> Result<(), Error> {
    match width.checked_mul(height) {
        Some(0) => Err(Error::Empty),
        Some(1..=MAX_PIXELS) => Ok(()),
        _ => Err(Error::TooLarge),
    }
}

/// Calls `draw` with a context that writes to a new image. The origin of the
/// context is the lower left corner.
///
/// # Errors
///
/// Returns an error if the image has no pixels or too many pixels.
pub fn draw_bitmap(
    width: usize,
    height: usize,
    draw: impl FnOnce(&CGContext),
) -> Result<Bitmap, Error> {
    check_size(width, height)?;
    let stride = width * BYTES_PER_PIXEL;
    let mut bytes = vec![0_u8; stride * height];
    let layout = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    // SAFETY: The buffer contains `height` rows with `stride` bytes. The context
    // does not live longer than the buffer, and nothing else uses the buffer
    // before the context is gone.
    let context = unsafe {
        CGBitmapContextCreate(
            bytes.as_mut_ptr().cast(),
            width,
            height,
            BITS_PER_CHANNEL,
            stride,
            srgb().as_deref(),
            layout,
        )
    }
    .ok_or(Error::TooLarge)?;
    draw(&context);
    drop(context);
    remove_premultiplication(&mut bytes);
    Bitmap::new(width, height, bytes).ok_or(Error::TooLarge)
}

/// Divides the colors by the alpha value.
fn remove_premultiplication(bytes: &mut [u8]) {
    for pixel in bytes.as_chunks_mut::<BYTES_PER_PIXEL>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for color in &mut pixel[..3] {
            *color = ((u16::from(*color) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

/// Copies the pixels of an image.
pub fn bitmap(image: &CGImage) -> Result<Bitmap, Error> {
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    draw_bitmap(width, height, |context| {
        let size = CGSize::new(width as f64, height as f64);
        CGContext::draw_image(Some(context), CGRect::new(CGPoint::ZERO, size), Some(image));
    })
}

/// Creates an image that shares the pixels of `bitmap`.
///
/// # Errors
///
/// Returns an error if the image has no pixels.
pub fn cg_image(bitmap: Arc<Bitmap>) -> Result<CFRetained<CGImage>, Error> {
    // Core Graphics reads the buffer even if its length is zero. The pointer of
    // an empty buffer is not readable.
    if bitmap.is_empty() {
        return Err(Error::Empty);
    }
    let (width, height) = (bitmap.width(), bitmap.height());
    let (bytes, length) = (bitmap.bytes().as_ptr(), bitmap.bytes().len());
    let info = Arc::into_raw(bitmap).cast_mut().cast::<c_void>();
    // SAFETY: The buffer is not empty. `info` keeps the bytes alive until Core
    // Graphics calls `release_bitmap`. Nothing changes the bytes, because the reference is
    // shared.
    let provider =
        unsafe { CGDataProvider::with_data(info, bytes.cast(), length, Some(release_bitmap)) }
            .ok_or(Error::TooLarge)?;
    let layout = CGImageAlphaInfo::First.0 | CGImageByteOrderInfo::Order32Little.0;
    // SAFETY: The provider has enough bytes for the size, and null is a valid
    // value for `decode`.
    unsafe {
        CGImage::new(
            width,
            height,
            BITS_PER_CHANNEL,
            BITS_PER_CHANNEL * BYTES_PER_PIXEL,
            width * BYTES_PER_PIXEL,
            srgb().as_deref(),
            CGBitmapInfo(layout),
            Some(&provider),
            ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .ok_or(Error::TooLarge)
}

unsafe extern "C-unwind" fn release_bitmap(
    info: *mut c_void,
    _data: std::ptr::NonNull<c_void>,
    _size: usize,
) {
    // SAFETY: `info` comes from `Arc::into_raw` in `cg_image`, and Core Graphics
    // calls this function only once.
    drop(unsafe { Arc::from_raw(info.cast_const().cast::<Bitmap>()) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversion_keeps_every_pixel() {
        let pixels = [
            [10, 20, 30, 255],
            [200, 100, 50, 255],
            [0, 0, 0, 0],
            [255, 255, 255, 255],
            [80, 160, 240, 128],
            [7, 7, 7, 255],
        ];
        let original = Bitmap::new(3, 2, pixels.concat()).unwrap();
        let image = cg_image(Arc::new(original.clone())).unwrap();
        let copy = bitmap(&image).unwrap();
        for y in 0..2 {
            for x in 0..3 {
                let (a, b) = (original.pixel(x, y).unwrap(), copy.pixel(x, y).unwrap());
                let is_equal = a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1);
                assert!(is_equal, "({x}, {y}): {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn rejects_sizes_that_are_not_usable() {
        for (width, height) in [(0, 0), (0, 5), (5, 0)] {
            let empty = Bitmap::filled(width, height, [0; BYTES_PER_PIXEL]);
            assert!(matches!(cg_image(Arc::new(empty)), Err(Error::Empty)));
            let result = draw_bitmap(width, height, |_| {});
            assert!(matches!(result, Err(Error::Empty)));
        }
        for (width, height) in [(usize::MAX, 2), (MAX_PIXELS, 2), (MAX_PIXELS + 1, 1)] {
            let result = draw_bitmap(width, height, |_| {});
            assert!(matches!(result, Err(Error::TooLarge)));
        }
    }

    #[test]
    fn core_graphics_releases_the_pixels() {
        let original = Arc::new(Bitmap::filled(4, 4, [1, 2, 3, 255]));
        let image = cg_image(original.clone()).unwrap();
        assert_eq!(Arc::strong_count(&original), 2);
        drop(image);
        assert_eq!(Arc::strong_count(&original), 1);
    }
}
