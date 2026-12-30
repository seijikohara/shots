//! Draws the instructions of a document with Core Graphics.

use std::sync::Arc;

use objc2_core_foundation::CGFloat;
use objc2_core_graphics::{CGContext, CGInterpolationQuality, CGLineCap, CGLineJoin};
use shots_document::{Bitmap, Color, Item, Path, Rect, Segment};

use crate::{
    Error,
    convert::{cg_image, cg_rect, draw_bitmap},
};

/// Draws `items` to a new image that shows the area `canvas`.
///
/// `scale` is the number of pixels in the result for one pixel of the document.
///
/// # Errors
///
/// Returns an error if the image is too large.
pub fn render(items: &[Item], canvas: Rect, scale: f32) -> Result<Bitmap, Error> {
    let width = (canvas.size.width * scale).round().max(1.);
    let height = (canvas.size.height * scale).round().max(1.);
    let mut result = Ok(());
    let bitmap = draw_bitmap(width as usize, height as usize, |context| {
        // The size of the image is a whole number. Without this change, the
        // first row and the last column can be translucent.
        CGContext::scale_ctm(
            Some(context),
            (width / (canvas.size.width * scale)).into(),
            (height / (canvas.size.height * scale)).into(),
        );
        result = draw_items(context, items, canvas, scale);
    })?;
    result.map(|()| bitmap)
}

/// Draws `items` in a context with its origin in the lower left corner.
pub fn draw_items(
    context: &CGContext,
    items: &[Item],
    canvas: Rect,
    scale: f32,
) -> Result<(), Error> {
    let context = Some(context);
    let scale = CGFloat::from(scale);
    CGContext::save_g_state(context);
    // Afterwards, the origin is the upper left corner of the image, and the y
    // axis points down.
    CGContext::scale_ctm(context, scale, -scale);
    CGContext::translate_ctm(
        context,
        -CGFloat::from(canvas.left()),
        -CGFloat::from(canvas.bottom()),
    );
    CGContext::set_line_cap(context, CGLineCap::Round);
    CGContext::set_line_join(context, CGLineJoin::Round);
    CGContext::set_interpolation_quality(context, CGInterpolationQuality::High);
    let result = items.iter().try_for_each(|item| draw_item(context, item));
    CGContext::restore_g_state(context);
    result
}

fn draw_item(context: Option<&CGContext>, item: &Item) -> Result<(), Error> {
    match item {
        Item::Fill { path, color } => {
            let [red, green, blue, alpha] = channels(*color);
            CGContext::set_rgb_fill_color(context, red, green, blue, alpha);
            add_path(context, path);
            CGContext::fill_path(context);
        }
        Item::Stroke { path, color, width } => {
            let [red, green, blue, alpha] = channels(*color);
            CGContext::set_rgb_stroke_color(context, red, green, blue, alpha);
            CGContext::set_line_width(context, (*width).into());
            add_path(context, path);
            CGContext::stroke_path(context);
        }
        Item::Image { image, area } => draw_image(context, image, *area)?,
    }
    Ok(())
}

fn draw_image(context: Option<&CGContext>, image: &Arc<Bitmap>, area: Rect) -> Result<(), Error> {
    if image.is_empty() {
        return Ok(());
    }
    let image = cg_image(image.clone())?;
    // Core Graphics draws images with the first row at the largest y value.
    CGContext::save_g_state(context);
    CGContext::translate_ctm(context, 0., (area.top() + area.bottom()).into());
    CGContext::scale_ctm(context, 1., -1.);
    CGContext::draw_image(context, cg_rect(area), Some(&image));
    CGContext::restore_g_state(context);
    Ok(())
}

fn channels(color: Color) -> [CGFloat; 4] {
    [color.red, color.green, color.blue, color.alpha].map(|channel| CGFloat::from(channel) / 255.)
}

fn add_path(context: Option<&CGContext>, path: &Path) {
    CGContext::begin_path(context);
    for segment in path.segments() {
        match *segment {
            Segment::Move(to) => CGContext::move_to_point(context, to.x.into(), to.y.into()),
            Segment::Line(to) => CGContext::add_line_to_point(context, to.x.into(), to.y.into()),
            Segment::Quad(control, to) => CGContext::add_quad_curve_to_point(
                context,
                control.x.into(),
                control.y.into(),
                to.x.into(),
                to.y.into(),
            ),
            Segment::Cubic(first, second, to) => CGContext::add_curve_to_point(
                context,
                first.x.into(),
                first.y.into(),
                second.x.into(),
                second.y.into(),
                to.x.into(),
                to.y.into(),
            ),
            Segment::Close => CGContext::close_path(context),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shots_document::{Pixels as _, point, rect};

    const RED: Color = Color::rgb(0xFF_00_00);

    /// An image with a different color in every pixel.
    fn image(width: usize, height: usize) -> Arc<Bitmap> {
        let bytes = (0..height)
            .flat_map(|y| (0..width).flat_map(move |x| [(x * 9) as u8, (y * 9) as u8, 40, 255]))
            .collect();
        Arc::new(Bitmap::new(width, height, bytes).unwrap())
    }

    #[test]
    fn an_image_without_annotations_keeps_every_pixel() {
        let original = image(24, 16);
        let items = [Item::Image {
            image: original.clone(),
            area: rect(0., 0., 24., 16.),
        }];
        let result = render(&items, rect(0., 0., 24., 16.), 1.).unwrap();
        assert!(result == *original);
    }

    #[test]
    fn the_canvas_selects_the_visible_part() {
        let original = image(24, 16);
        let items = [Item::Image {
            image: original.clone(),
            area: rect(0., 0., 24., 16.),
        }];
        let result = render(&items, rect(-2., 3., 10., 5.), 1.).unwrap();
        assert_eq!((result.width(), result.height()), (10, 5));
        assert_eq!(result.pixel(0, 0), Some([0, 0, 0, 0]));
        assert_eq!(result.pixel(2, 0), original.pixel(0, 3));
        assert_eq!(result.pixel(9, 4), original.pixel(7, 7));
    }

    #[test]
    fn shapes_have_the_same_orientation_as_the_image() {
        let items = [Item::Fill {
            path: Path::rectangle(rect(2., 1., 4., 3.), 0.),
            color: RED,
        }];
        let result = render(&items, rect(0., 0., 10., 10.), 1.).unwrap();
        assert_eq!(result.pixel(2, 1), Some([0, 0, 255, 255]));
        assert_eq!(result.pixel(5, 3), Some([0, 0, 255, 255]));
        assert_eq!(result.pixel(2, 4), Some([0, 0, 0, 0]));
        assert_eq!(result.pixel(1, 1), Some([0, 0, 0, 0]));
    }

    #[test]
    fn a_translucent_line_has_the_same_opacity_where_it_crosses_itself() {
        let points = [
            point(5., 5.),
            point(35., 35.),
            point(35., 5.),
            point(5., 35.),
        ];
        let items = [Item::Stroke {
            path: Path::polyline(&points),
            color: RED.with_opacity(0.5),
            width: 6.,
        }];
        let result = render(&items, rect(0., 0., 40., 40.), 1.).unwrap();
        let [.., crossing] = result.pixel(20, 20).unwrap();
        let [.., single] = result.pixel(35, 20).unwrap();
        assert_eq!(crossing, single);
    }

    #[test]
    fn a_smaller_image_with_an_odd_size_has_no_translucent_edge() {
        let area = rect(0., 0., 41., 21.);
        let image = Arc::new(Bitmap::filled(41, 21, [10, 20, 30, 255]));
        let result = render(&[Item::Image { image, area }], area, 0.5).unwrap();
        assert_eq!((result.width(), result.height()), (21, 11));
        let alpha = result.bytes().chunks(4).map(|pixel| pixel[3]);
        assert_eq!(alpha.min(), Some(u8::MAX));
    }

    #[test]
    fn a_smaller_scale_creates_a_smaller_image() {
        let items = [Item::Image {
            image: Arc::new(Bitmap::filled(20, 10, [9, 8, 7, 255])),
            area: rect(0., 0., 20., 10.),
        }];
        let result = render(&items, rect(0., 0., 20., 10.), 0.5).unwrap();
        assert_eq!((result.width(), result.height()), (10, 5));
        assert_eq!(result.pixel(5, 2), Some([9, 8, 7, 255]));
    }
}
