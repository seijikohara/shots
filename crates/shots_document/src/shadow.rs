//! Soft shadows below the annotations.
//!
//! The opacity of a shadow depends only on the distance to the shape. A shadow
//! consists of translucent lines with different widths, which the window and
//! the exported image draw in the same way. Letters have too many curves for
//! this method, so their shadow is a small image with the same opacities.

use std::{collections::HashMap, sync::Arc};

use crate::{
    annotation::{Annotation, Shape, Style},
    bitmap::{BYTES_PER_PIXEL, Bitmap},
    color::Color,
    geometry::{Point, Rect, point, rect},
    path::{Path, distance_to_line},
    scene::{Body, Item, letter_halo_width},
    text::TextShaper,
};

/// The distance that a shadow moves down with the stroke width 1.
const OFFSET: f32 = 0.25;
/// The distance between a shape and the end of its shadow with the stroke
/// width 1.
const BLUR: f32 = 1.2;
/// The smallest value for [`BLUR`] in pixels.
const MIN_BLUR: f32 = 5.;
/// The opacity of a shadow in its darkest part.
const OPACITY: f32 = 0.4;
/// The distance between two lines of a shadow in pixels.
const LINE_DISTANCE: f32 = 1.5;
/// The smallest and the largest number of lines in a shadow.
const LINES: (f32, f32) = (4., 12.);
/// The number of pixels between a letter and the end of its shadow in the
/// small image.
const LETTER_BLUR: f32 = 5.;

/// Creates shadows and keeps the images for letters between two frames.
#[derive(Debug, Default)]
pub(crate) struct Shadows {
    letters: HashMap<LetterKey, Letters>,
}

/// The text, the bits of the stroke width, and whether the text has a border.
type LetterKey = (String, u32, bool);

#[derive(Debug)]
struct Letters {
    /// The image with its position relative to the text, or `None` if the text
    /// has no visible letters.
    image: Option<(Rect, Arc<Bitmap>)>,
    is_used: bool,
}

impl Shadows {
    /// Returns the instructions for the shadow of an annotation. They belong
    /// below the instructions from [`draw`](crate::draw).
    pub fn items(&mut self, annotation: &Annotation, shaper: &dyn TextShaper) -> Vec<Item> {
        let style = annotation.style;
        if !style.shadow {
            return Vec::new();
        }
        match &annotation.shape {
            Shape::Text { origin, text } if !style.filled => self
                .letters(text, style, shaper)
                .map(|(area, image)| Item::Image {
                    image,
                    area: area.translated(*origin),
                })
                .into_iter()
                .collect(),
            _ => Body::new(annotation, shaper)
                .map(|body| lines(&body, style))
                .unwrap_or_default(),
        }
    }

    fn letters(
        &mut self,
        text: &str,
        style: Style,
        shaper: &dyn TextShaper,
    ) -> Option<(Rect, Arc<Bitmap>)> {
        let key = (text.to_owned(), style.width.to_bits(), style.outlined);
        let letters = self.letters.entry(key).or_insert_with(|| {
            let outline = &shaper.shape(text, style.font_size()).outline;
            let border = if style.outlined {
                letter_halo_width(style)
            } else {
                0.
            };
            Letters {
                image: letter_image(outline, border, Profile::new(style)),
                is_used: true,
            }
        });
        letters.is_used = true;
        letters.image.clone()
    }

    /// Releases the images that the last frame did not use. Call this function
    /// once at the end of each frame.
    pub fn finish_frame(&mut self) {
        self.letters
            .retain(|_, letters| std::mem::take(&mut letters.is_used));
    }
}

/// The opacity of a shadow at every distance.
#[derive(Clone, Copy, Debug)]
struct Profile {
    /// The distance that the shadow moves down.
    offset: f32,
    /// The distance between the shape and the end of the shadow.
    blur: f32,
}

impl Profile {
    fn new(style: Style) -> Self {
        Self {
            offset: style.width * OFFSET,
            blur: (style.width * BLUR).max(MIN_BLUR),
        }
    }

    /// Returns the opacity for a share of the way from the end of the shadow to
    /// its darkest part.
    fn opacity(share: f32) -> f32 {
        OPACITY * share.powi(2)
    }

    /// Returns the distance to the shape for a share of the same way.
    ///
    /// The darkest part is wider than the offset. Therefore, it reaches the
    /// shape above it, and the area inside the shape needs no color.
    fn distance(self, share: f32) -> f32 {
        self.offset + (self.blur - self.offset) * (1. - share)
    }

    fn share(self, distance: f32) -> f32 {
        ((self.blur - distance) / (self.blur - self.offset)).clamp(0., 1.)
    }
}

fn lines(body: &Body, style: Style) -> Vec<Item> {
    if body.path.is_empty() {
        return Vec::new();
    }
    let profile = Profile::new(style);
    let path = body.path.translated(point(0., profile.offset));
    let width = body.width + if style.outlined { 2. * body.halo } else { 0. };
    let count = (profile.blur / LINE_DISTANCE)
        .ceil()
        .clamp(LINES.0, LINES.1);
    // Each line covers the next ones, which are narrower. All lines together
    // have the opacity of the profile.
    (1..=count as u8)
        .map(|line| {
            let share = f32::from(line) / count;
            let outside = Profile::opacity(f32::from(line - 1) / count);
            let opacity = 1. - (1. - Profile::opacity(share)) / (1. - outside);
            Item::Stroke {
                path: path.clone(),
                color: Color::BLACK.with_opacity(opacity),
                width: width + 2. * profile.distance(share),
            }
        })
        .collect()
}

/// Returns the shadow of letters as an image with its area.
fn letter_image(outline: &Path, border: f32, profile: Profile) -> Option<(Rect, Arc<Bitmap>)> {
    let cell = (profile.blur / LETTER_BLUR).max(1.);
    let reach = border + profile.blur;
    // The additional cell keeps the edge of the image transparent.
    let area = outline.bounds()?.expanded(reach + cell);
    let columns = (area.size.width / cell).ceil() as usize;
    let rows = (area.size.height / cell).ceil() as usize;

    let mut distances = vec![f32::INFINITY; columns * rows];
    let contours = outline.flattened();
    for line in contours.iter().flat_map(|contour| contour.windows(2)) {
        let (from, to) = (line[0], line[1]);
        // Only the cells near the line can have a shadow.
        let near = Rect::from_corners(from, to).expanded(reach);
        let index = |position: f32, start: f32| ((position - start) / cell).max(0.) as usize;
        for row in index(near.top(), area.top())..=index(near.bottom(), area.top()).min(rows - 1) {
            let first = index(near.left(), area.left());
            let last = index(near.right(), area.left()).min(columns - 1);
            for column in first..=last {
                let center = area.origin
                    + Point {
                        x: (column as f32 + 0.5) * cell,
                        y: (row as f32 + 0.5) * cell,
                    };
                let distance = &mut distances[row * columns + column];
                *distance = distance.min(distance_to_line(center, from, to));
            }
        }
    }
    let bytes: Vec<u8> = distances
        .into_iter()
        .flat_map(|distance| {
            let opacity = Profile::opacity(profile.share(distance - border));
            Color::BLACK.with_opacity(opacity).to_bgra()
        })
        .collect();
    debug_assert_eq!(bytes.len(), columns * rows * BYTES_PER_PIXEL);
    let image = Bitmap::new(columns, rows, bytes)?;
    let area = rect(
        area.left(),
        area.top() + profile.offset,
        columns as f32 * cell,
        rows as f32 * cell,
    );
    Some((area, Arc::new(image)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        annotation::AnnotationId, bitmap::Pixels as _, redaction::Method, scene::draw, text::Boxes,
    };

    const STYLE: Style = Style {
        color: Color::PALETTE[0],
        width: 4.,
        filled: false,
        outlined: true,
        shadow: true,
    };

    fn annotation(shape: Shape, style: Style) -> Annotation {
        Annotation {
            id: AnnotationId(1),
            shape,
            style,
        }
    }

    fn line(style: Style) -> Annotation {
        let (start, end) = (point(0., 0.), point(9., 9.));
        annotation(Shape::Line { start, end }, style)
    }

    fn text(style: Style) -> Annotation {
        let shape = Shape::Text {
            origin: point(50., 40.),
            text: "ab".into(),
        };
        annotation(shape, style)
    }

    #[test]
    fn a_shadow_becomes_lighter_toward_its_end() {
        for (width, outlined) in [(1., false), (4., true), (24., true)] {
            let line = line(Style {
                width,
                outlined,
                ..STYLE
            });
            let shadow = Shadows::default().items(&line, &Boxes);
            let (mut last_width, mut light) = (f32::INFINITY, 1.);
            for item in &shadow {
                let Item::Stroke { color, width, .. } = item else {
                    panic!("the shadow of a line consists of lines: {item:?}");
                };
                assert!(*width < last_width, "each line covers the next one");
                last_width = *width;
                light *= 1. - f32::from(color.alpha) / 255.;
            }
            assert!((1. - light - OPACITY).abs() < 0.02, "{light}");

            let shape = draw(&line, &Boxes)[0].bounds().unwrap();
            let darkest = shadow.last().and_then(Item::bounds).unwrap();
            assert!(darkest.top() <= shape.top() + 1e-3);
            assert!(darkest.bottom() > shape.bottom());
        }
    }

    #[test]
    fn letters_and_lines_have_the_same_opacity() {
        let profile = Profile::new(STYLE);
        let border = 2.;
        let outline = Path::rectangle(rect(10., 10., 60., 40.), 0.);
        let (area, image) = letter_image(&outline, border, profile).unwrap();
        let mut body = Body::new(&line(STYLE), &Boxes).unwrap();
        (body.path, body.width, body.halo) = (outline, 0., border);
        let lines = lines(&body, STYLE);
        let cell = (profile.blur / LETTER_BLUR).max(1.);
        for y in [51., 53., 54., 55., 57.] {
            let position = point(40., y);
            let light: f32 = lines
                .iter()
                .filter(|line| line.is_hit(position, 0.))
                .map(|line| match line {
                    Item::Stroke { color, .. } => 1. - f32::from(color.alpha) / 255.,
                    _ => 1.,
                })
                .product();
            let column = ((position.x - area.left()) / cell) as usize;
            let row = ((position.y - area.top()) / cell) as usize;
            let [.., alpha] = image.pixel(column, row).unwrap();
            let difference = (1. - light) - f32::from(alpha) / 255.;
            assert!(difference.abs() < 0.12, "{y}: {difference}");
        }
    }

    #[test]
    fn the_shadow_of_letters_moves_with_the_text() {
        let mut shadows = Shadows::default();
        let mut image = |annotation: &Annotation| {
            let items = shadows.items(annotation, &Boxes);
            shadows.finish_frame();
            match items.as_slice() {
                [Item::Image { image, area }] => (image.clone(), *area),
                other => panic!("the shadow of a text is one image: {other:?}"),
            }
        };
        let mut text = text(STYLE);
        let (first, area) = image(&text);
        text = text.translated(point(7., 3.));
        let (moved, moved_area) = image(&text);
        assert!(Arc::ptr_eq(&first, &moved), "a move needs no new image");
        assert_eq!(moved_area, area.translated(point(7., 3.)));
        text.style.width = 5.;
        assert!(!Arc::ptr_eq(&first, &image(&text).0));
        shadows.finish_frame();
        shadows.finish_frame();
        assert!(shadows.letters.is_empty());
    }

    #[test]
    fn the_edge_of_an_image_is_transparent() {
        let items = Shadows::default().items(&text(STYLE), &Boxes);
        let [Item::Image { image, .. }] = items.as_slice() else {
            panic!("the shadow of a text is one image: {items:?}");
        };
        let alphas: Vec<u8> = image.bytes().chunks(4).map(|pixel| pixel[3]).collect();
        let columns = image.width();
        assert!(alphas.iter().any(|alpha| *alpha > 90));
        assert!(alphas[..columns].iter().all(|alpha| *alpha == 0));
        assert!(alphas.iter().step_by(columns).all(|alpha| *alpha == 0));
    }

    #[test]
    fn a_text_without_letters_has_no_shadow() {
        let empty = Shape::Text {
            origin: Point::ZERO,
            text: String::new(),
        };
        let items = Shadows::default().items(&annotation(empty, STYLE), &Boxes);
        assert_eq!(items, []);
    }

    #[test]
    fn a_translucent_shape_has_no_shadow() {
        let area = rect(0., 0., 20., 10.);
        let points = vec![point(0., 0.), point(9., 9.)];
        for shape in [
            Shape::Highlighter { points },
            Shape::Spotlight { area },
            Shape::Redaction {
                area,
                method: Method::Cover,
            },
        ] {
            let items = Shadows::default().items(&annotation(shape, STYLE), &Boxes);
            assert_eq!(items, []);
        }
    }
}
