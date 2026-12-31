//! Draws the instructions of a document in a window.

use std::{collections::HashMap, sync::Arc};

use gpui_kit::{
    Bounds, FillOptions, FillRule, Hsla, LineCap, LineJoin, PathBuilder, PathStyle, Pixels,
    RenderImage, StrokeOptions, Window, point, px, size,
};
use shots_document::{Bitmap, Color, Item, Path, Point, Rect, Segment};

use crate::picture::render_image;

/// The relation between the pixels of an image and the points of a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The position of the upper left pixel of the image in the window.
    pub origin: gpui_kit::Point<Pixels>,
    /// The number of points for each pixel.
    pub zoom: f32,
}

impl View {
    /// Converts a position in the image to a position in the window.
    pub fn to_window(self, position: Point) -> gpui_kit::Point<Pixels> {
        self.origin + point(px(position.x * self.zoom), px(position.y * self.zoom))
    }

    /// Converts a position in the window to a position in the image.
    pub fn to_image(self, position: gpui_kit::Point<Pixels>) -> Point {
        let offset = position - self.origin;
        shots_document::point(offset.x.as_f32() / self.zoom, offset.y.as_f32() / self.zoom)
    }

    /// Converts an area in the image to an area in the window.
    pub fn area(self, area: Rect) -> Bounds<Pixels> {
        Bounds::new(
            self.to_window(area.origin),
            size(
                px(area.size.width * self.zoom),
                px(area.size.height * self.zoom),
            ),
        )
    }
}

/// Converts a color for the window.
pub fn hsla(color: Color) -> Hsla {
    let [red, green, blue, alpha] =
        [color.red, color.green, color.blue, color.alpha].map(|value| f32::from(value) / 255.);
    gpui_kit::Rgba {
        r: red,
        g: green,
        b: blue,
        a: alpha,
    }
    .into()
}

/// Draws instructions and keeps the converted images between two frames.
#[derive(Debug, Default)]
pub struct Painter {
    /// The key is the address of the bitmap, which the value keeps alive.
    images: HashMap<usize, Entry>,
}

#[derive(Debug)]
struct Entry {
    _source: Arc<Bitmap>,
    image: Arc<RenderImage>,
    is_used: bool,
}

impl Painter {
    /// Draws the instructions in their order.
    pub fn paint(&mut self, items: &[Item], view: View, window: &mut Window) {
        for item in items {
            match item {
                Item::Fill { path, color } => {
                    let options = FillOptions {
                        fill_rule: FillRule::NonZero,
                    };
                    paint_path(path, PathStyle::Fill(options), *color, view, window);
                }
                Item::Stroke { path, color, width } => {
                    let options = StrokeOptions {
                        line_width: width * view.zoom,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..StrokeOptions::default()
                    };
                    paint_path(path, PathStyle::Stroke(options), *color, view, window);
                }
                Item::Image { image, area } => {
                    let image = self.image(image);
                    paint_image(image, view.area(*area), view.area(*area), window);
                }
            }
        }
    }

    fn image(&mut self, source: &Arc<Bitmap>) -> Arc<RenderImage> {
        let entry = self
            .images
            .entry(Arc::as_ptr(source).addr())
            .or_insert_with(|| Entry {
                _source: source.clone(),
                image: render_image(Bitmap::clone(source)),
                is_used: true,
            });
        entry.is_used = true;
        entry.image.clone()
    }

    /// Releases the images that the last frame did not use. Call this function
    /// once at the end of each frame.
    pub fn finish_frame(&mut self, window: &mut Window) {
        self.images.retain(|_, entry| {
            let is_used = std::mem::take(&mut entry.is_used);
            if !is_used {
                release(entry.image.clone(), window);
            }
            is_used
        });
    }
}

/// Draws the part of an image that is inside `clip`.
pub fn paint_image(
    image: Arc<RenderImage>,
    clip: Bounds<Pixels>,
    area: Bounds<Pixels>,
    window: &mut Window,
) {
    const FIRST_FRAME: usize = 0;
    let result = window.paint_image(clip, area, Default::default(), image, FIRST_FRAME, false);
    if let Err(error) = result {
        log::error!("An image is not visible: {error}");
    }
}

/// Removes an image from the graphics memory.
pub fn release(image: Arc<RenderImage>, window: &mut Window) {
    if let Err(error) = window.drop_image(image) {
        log::warn!("An image stays in memory: {error}");
    }
}

fn paint_path(path: &Path, style: PathStyle, color: Color, view: View, window: &mut Window) {
    let mut builder = PathBuilder::default().with_style(style);
    let at = |position: Point| view.to_window(position);
    for segment in path.segments() {
        match *segment {
            Segment::Move(to) => builder.move_to(at(to)),
            Segment::Line(to) => builder.line_to(at(to)),
            Segment::Quad(control, to) => builder.curve_to(at(to), at(control)),
            Segment::Cubic(first, second, to) => {
                builder.cubic_bezier_to(at(to), at(first), at(second));
            }
            Segment::Close => builder.close(),
        }
    }
    match builder.build() {
        Ok(path) => window.paint_path(path, hsla(color)),
        Err(error) => log::warn!("A shape is not visible: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use shots_document::rect;

    use super::*;

    #[test]
    fn positions_convert_in_both_directions() {
        let view = View {
            origin: point(px(20.), px(30.)),
            zoom: 0.5,
        };
        let position = shots_document::point(100., 40.);
        assert_eq!(view.to_window(position), point(px(70.), px(50.)));
        assert_eq!(view.to_image(view.to_window(position)), position);
        assert_eq!(
            view.area(rect(0., 0., 10., 20.)),
            Bounds::new(view.origin, size(px(5.), px(10.)))
        );
    }
}
