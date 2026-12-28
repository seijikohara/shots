//! Reads and writes image files.

use std::{ptr, sync::Arc};

use objc2_core_foundation::{
    CFData, CFDictionary, CFMutableData, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect,
    CGSize,
};
use objc2_core_graphics::{
    CGContext, CGDataConsumer, CGImage, CGPDFContextBeginPage, CGPDFContextClose,
    CGPDFContextCreate, CGPDFContextEndPage,
};
use objc2_image_io::{
    CGImageDestination, CGImageSource, kCGImageDestinationLossyCompressionQuality,
    kCGImagePropertyDPIHeight, kCGImagePropertyDPIWidth, kCGImagePropertyOrientation,
    kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform,
    kCGImageSourceThumbnailMaxPixelSize,
};
use shots_document::{Bitmap, Item, MAX_SCALE, Rect};

use crate::{
    Error,
    convert::{bitmap, cg_image, check_size},
    render::draw_items,
};

/// The resolution of an image with one pixel for each point.
const POINTS_PER_INCH: f64 = 72.;
/// The quality of JPEG and HEIC files. The files are small, and text has no
/// visible artifacts.
const QUALITY: f64 = 0.92;

/// A file format for images.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Encoding {
    /// Contains exact pixels and transparency.
    #[default]
    Png,
    /// Every app can read this format. It has no transparency.
    Jpeg,
    /// Creates smaller files than JPEG.
    Heic,
}

impl Encoding {
    const fn type_identifier(self) -> &'static str {
        match self {
            Self::Png => "public.png",
            Self::Jpeg => "public.jpeg",
            Self::Heic => "public.heic",
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Heic => "HEIC",
        }
    }
}

/// Creates the content of an image file. `scale` is the number of pixels for
/// each point, so other apps show the image in its original size.
///
/// # Errors
///
/// Returns an error if macOS cannot write the format.
pub fn encode(image: Bitmap, encoding: Encoding, scale: f32) -> Result<Vec<u8>, Error> {
    let failure = || Error::Encoding(encoding.name());
    let image = if encoding == Encoding::Jpeg {
        without_transparency(image)
    } else {
        image
    };
    let image = cg_image(Arc::new(image))?;
    let data = CFMutableData::new(None, 0).ok_or_else(failure)?;
    let format = CFString::from_static_str(encoding.type_identifier());
    // SAFETY: Null is a valid value for the options.
    let destination =
        unsafe { CGImageDestination::with_data(&data, &format, 1, None) }.ok_or_else(failure)?;
    let resolution = CFNumber::new_f64(f64::from(scale) * POINTS_PER_INCH);
    let quality = CFNumber::new_f64(QUALITY);
    // SAFETY: The constants are valid strings during the whole runtime.
    let keys = unsafe {
        [
            kCGImagePropertyDPIWidth,
            kCGImagePropertyDPIHeight,
            kCGImageDestinationLossyCompressionQuality,
        ]
    };
    let values: [&CFType; 3] = [&resolution, &resolution, &quality];
    let properties = CFDictionary::from_slices(&keys, &values);
    // SAFETY: Each property has a value of the documented type.
    let is_complete = unsafe {
        destination.add_image(&image, Some(properties.as_opaque()));
        destination.finalize()
    };
    if is_complete {
        Ok(data.to_vec())
    } else {
        Err(failure())
    }
}

/// Puts the image on a white background.
fn without_transparency(mut image: Bitmap) -> Bitmap {
    for [colors @ .., alpha] in image.bytes_mut().as_chunks_mut::<4>().0 {
        let opacity = u16::from(*alpha);
        for color in colors {
            *color = ((u16::from(*color) * opacity + 255 * (255 - opacity)) / 255) as u8;
        }
        *alpha = 255;
    }
    image
}

/// Creates a PDF document with one page. The annotations stay sharp at every
/// size.
///
/// `scale` is the number of pixels for each point.
///
/// # Errors
///
/// Returns an error if macOS cannot create the document.
pub fn encode_pdf(items: &[Item], canvas: Rect, scale: f32) -> Result<Vec<u8>, Error> {
    const FAILURE: Error = Error::Encoding("PDF");
    let data = CFMutableData::new(None, 0).ok_or(FAILURE)?;
    let consumer = CGDataConsumer::with_cf_data(Some(&data)).ok_or(FAILURE)?;
    let page = CGRect::new(
        CGPoint::ZERO,
        CGSize::new(
            f64::from(canvas.size.width / scale),
            f64::from(canvas.size.height / scale),
        ),
    );
    // SAFETY: `page` lives longer than the call.
    let context =
        unsafe { CGPDFContextCreate(Some(&consumer), &raw const page, None) }.ok_or(FAILURE)?;
    // SAFETY: The context creates a PDF document, and null is a valid value for
    // the page information.
    unsafe { CGPDFContextBeginPage(Some(&context), None) };
    CGContext::clip_to_rect(Some(&context), page);
    let result = draw_items(&context, items, canvas, 1. / scale);
    CGPDFContextEndPage(Some(&context));
    CGPDFContextClose(Some(&context));
    result.map(|()| data.to_vec())
}

/// Reads an image file. Returns the image and the number of pixels for each
/// point.
///
/// # Errors
///
/// Returns an error if the data is not an image or if the image is too large.
pub fn decode(data: &[u8]) -> Result<(Bitmap, f32), Error> {
    let data = CFData::from_bytes(data);
    // SAFETY: Null is a valid value for the options.
    let source = unsafe { CGImageSource::with_data(&data, None) }.ok_or(Error::UnreadableImage)?;
    // SAFETY: Null is a valid value for the options.
    let image = unsafe { source.image_at_index(0, None) }.ok_or(Error::UnreadableImage)?;
    let properties = Properties::new(&source);
    // SAFETY: The constants are valid strings during the whole runtime.
    let (orientation, resolution) =
        unsafe { (kCGImagePropertyOrientation, kCGImagePropertyDPIWidth) };
    let (width, height) = (CGImage::width(Some(&image)), CGImage::height(Some(&image)));
    check_size(width, height)?;
    let is_rotated = properties
        .number(orientation)
        .is_some_and(|value| value > 1.);
    let result = if is_rotated {
        bitmap(&*rotated(&source, width.max(height)).ok_or(Error::UnreadableImage)?)?
    } else {
        bitmap(&image)?
    };
    let scale = properties.number(resolution).map_or(1., |resolution| {
        (resolution / POINTS_PER_INCH).round() as f32
    });
    Ok((result, scale.clamp(1., MAX_SCALE)))
}

/// Returns the image in the orientation of the camera.
fn rotated(
    source: &CGImageSource,
    longer_side: usize,
) -> Option<CFRetained<objc2_core_graphics::CGImage>> {
    let size = CFNumber::new_f64(longer_side as f64);
    let yes = CFNumber::new_i32(1);
    // SAFETY: The constants are valid strings during the whole runtime.
    let keys = unsafe {
        [
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
            kCGImageSourceThumbnailMaxPixelSize,
        ]
    };
    let values: [&CFType; 3] = [&yes, &yes, &size];
    let options = CFDictionary::from_slices(&keys, &values);
    // SAFETY: Each option has a value of the documented type.
    unsafe { source.thumbnail_at_index(0, Some(options.as_opaque())) }
}

/// The metadata of an image.
struct Properties(Option<CFRetained<CFDictionary>>);

impl Properties {
    fn new(source: &CGImageSource) -> Self {
        // SAFETY: Null is a valid value for the options.
        Self(unsafe { source.properties_at_index(0, None) })
    }

    fn number(&self, key: &CFString) -> Option<f64> {
        let dictionary = self.0.as_ref()?;
        // SAFETY: The key is a valid object, and the dictionary contains only
        // Core Foundation objects.
        let value = unsafe {
            dictionary
                .value(ptr::from_ref(key).cast())
                .cast::<CFType>()
                .as_ref()
        }?;
        value.downcast_ref::<CFNumber>()?.as_f64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shots_document::{Color, Path, Pixels as _, rect};

    fn image() -> Bitmap {
        let bytes = (0..32 * 20_u32)
            .flat_map(|index| [(index % 32 * 8) as u8, (index / 32 * 12) as u8, 90, 255])
            .collect();
        Bitmap::new(32, 20, bytes).unwrap()
    }

    #[test]
    fn a_png_file_keeps_the_pixels_and_the_scale() {
        let file = encode(image(), Encoding::Png, 2.).unwrap();
        assert!(file.starts_with(b"\x89PNG"));
        let (read, scale) = decode(&file).unwrap();
        assert!(read == image());
        assert_eq!(scale, 2.);
    }

    #[test]
    fn an_empty_image_is_an_error() {
        let empty = Bitmap::filled(0, 5, [0; 4]);
        for encoding in [Encoding::Png, Encoding::Jpeg, Encoding::Heic] {
            let result = encode(empty.clone(), encoding, 1.);
            assert!(matches!(result, Err(Error::Empty)), "{encoding:?}");
        }
    }

    #[test]
    fn a_png_file_keeps_the_transparency() {
        let original = Bitmap::filled(4, 4, [0, 0, 0, 0]);
        let file = encode(original.clone(), Encoding::Png, 1.).unwrap();
        let (read, scale) = decode(&file).unwrap();
        assert!(read == original);
        assert_eq!(scale, 1.);
    }

    #[test]
    fn the_other_formats_are_similar_to_the_original() {
        for encoding in [Encoding::Jpeg, Encoding::Heic] {
            let file = encode(image(), encoding, 2.).unwrap();
            let (read, scale) = decode(&file).unwrap();
            assert_eq!((read.width(), read.height()), (32, 20), "{encoding:?}");
            assert_eq!(scale, 2., "{encoding:?}");
            let difference: u32 = read
                .bytes()
                .iter()
                .zip(image().bytes())
                .map(|(a, b)| u32::from(a.abs_diff(*b)))
                .sum();
            let average = difference as f32 / read.bytes().len() as f32;
            assert!(average < 6., "{encoding:?}: {average}");
        }
    }

    #[test]
    fn a_jpeg_file_has_a_white_background() {
        let file = encode(Bitmap::filled(16, 16, [0; 4]), Encoding::Jpeg, 1.).unwrap();
        let (read, _) = decode(&file).unwrap();
        let [blue, green, red, alpha] = read.pixel(8, 8).unwrap();
        assert!(blue > 250 && green > 250 && red > 250 && alpha == 255);
    }

    #[test]
    fn a_pdf_document_has_a_page_in_the_size_of_the_canvas() {
        let items = [Item::Fill {
            path: Path::rectangle(rect(0., 0., 50., 50.), 0.),
            color: Color::PALETTE[0],
        }];
        let file = encode_pdf(&items, rect(0., 0., 400., 200.), 2.).unwrap();
        assert!(file.starts_with(b"%PDF"));
        let text = String::from_utf8_lossy(&file);
        assert!(text.contains("[0 0 200 100]"), "{text}");
    }

    #[test]
    fn rejects_data_that_is_not_an_image() {
        for data in [&b""[..], b"text", b"\x89PNG\r\n\x1a\n"] {
            assert!(matches!(decode(data), Err(Error::UnreadableImage)));
        }
    }
}
