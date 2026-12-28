//! Converts annotations to simple drawing instructions.
//!
//! The window and the exported image execute the same instructions, so both
//! look the same.

use std::sync::Arc;

use crate::{
    annotation::{Annotation, Shape, Stamp, Style, arrow_control},
    bitmap::Bitmap,
    color::Color,
    geometry::{Point, Rect, point, rect},
    path::{Path, Segment, quadratic},
    text::TextShaper,
};

/// The width of the border around a shape, as a share of the stroke width.
const HALO_SHARE: f32 = 0.35;
/// The smallest width of the border around a shape in pixels.
const MIN_HALO: f32 = 1.;
/// The width of the border around letters, as a share of the font size.
const TEXT_HALO_SHARE: f32 = 0.09;
/// The width of a highlighter with the stroke width 1.
const HIGHLIGHTER_WIDTH: f32 = 4.;
/// The opacity of a highlighter.
const HIGHLIGHTER_OPACITY: f32 = 0.4;
/// The radius of a rounded corner with the stroke width 1.
const CORNER_RADIUS: f32 = 3.;
/// The space between a text and the edge of its background, as a share of the
/// font size.
const TEXT_PADDING: f32 = 0.3;
/// The font size in a number, as a share of the radius.
const NUMBER_FONT_SIZE: f32 = 1.25;
/// The font size of a number with three or more digits.
const LONG_NUMBER_FONT_SIZE: f32 = 0.85;
/// The font size of the letter in a stamp, as a share of the radius.
const STAMP_FONT_SIZE: f32 = 1.5;
/// The number of straight parts in the shaft of a bent arrow.
const ARROW_STEPS: u8 = 32;

/// A drawing instruction. The coordinates are pixels of the image.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Fills a path. The nonzero winding rule applies.
    Fill {
        /// The outline.
        path: Path,
        /// The color.
        color: Color,
    },
    /// Draws a line along a path. The ends and the corners are round.
    Stroke {
        /// The middle of the line.
        path: Path,
        /// The color.
        color: Color,
        /// The width.
        width: f32,
    },
    /// Draws an image.
    Image {
        /// The pixels.
        image: Arc<Bitmap>,
        /// The position and the size.
        area: Rect,
    },
}

impl Item {
    /// Returns the area that the instruction changes, or `None` if it draws
    /// nothing.
    pub fn bounds(&self) -> Option<Rect> {
        match self {
            Self::Fill { path, .. } => path.bounds(),
            Self::Stroke { path, width, .. } => Some(path.bounds()?.expanded(width / 2.)),
            Self::Image { area, .. } => Some(*area),
        }
    }

    /// Returns whether `position` is on the drawing or not farther away than
    /// `tolerance`.
    pub fn is_hit(&self, position: Point, tolerance: f32) -> bool {
        match self {
            Self::Fill { path, .. } => {
                path.encloses(position) || path.distance_to(position) <= tolerance
            }
            Self::Stroke { path, width, .. } => {
                path.distance_to(position) <= width / 2. + tolerance
            }
            Self::Image { area, .. } => area.expanded(tolerance).contains(position),
        }
    }
}

/// Returns the instructions for an annotation.
///
/// The result is empty for a redaction and for a spotlight, because they change
/// the image instead of covering it. See [`dimming`] and
/// [`Redactions`](crate::Redactions).
pub fn draw(annotation: &Annotation, shaper: &dyn TextShaper) -> Vec<Item> {
    let style = annotation.style;
    match &annotation.shape {
        &Shape::Arrow { start, end, bend } => draw_arrow(start, end, bend, style),
        &Shape::Line { start, end } => draw_stroke(Path::line(start, end), style),
        &Shape::Rectangle { area, rounded } => {
            let radius = if rounded {
                CORNER_RADIUS * style.width
            } else {
                0.
            };
            draw_area(Path::rectangle(area, radius), style)
        }
        &Shape::Ellipse { area } => draw_area(Path::ellipse(area), style),
        Shape::Pen { points } => draw_stroke(Path::freehand(points), style),
        Shape::Highlighter { points } => vec![Item::Stroke {
            path: Path::freehand(points),
            color: style.color.with_opacity(HIGHLIGHTER_OPACITY),
            width: HIGHLIGHTER_WIDTH * style.width,
        }],
        Shape::Text { origin, text } => draw_text(*origin, text, style, shaper),
        &Shape::Number { center, value } => draw_number(center, value, style, shaper),
        &Shape::Stamp { center, stamp } => draw_stamp(center, stamp, style, shaper),
        Shape::Spotlight { .. } | Shape::Redaction { .. } => Vec::new(),
    }
}

/// Returns the area that an annotation covers.
pub fn bounds(annotation: &Annotation, shaper: &dyn TextShaper) -> Rect {
    match &annotation.shape {
        Shape::Spotlight { area } | Shape::Redaction { area, .. } => *area,
        // The area does not depend on the letters, so the frame of a text does
        // not move while the user types.
        Shape::Text { origin, text } => {
            let font_size = annotation.style.font_size();
            let size = shaper.shape(text, font_size).size;
            let area = rect(origin.x, origin.y, size.width, size.height);
            if annotation.style.filled {
                area.expanded(font_size * TEXT_PADDING)
            } else {
                area
            }
        }
        _ => draw(annotation, shaper)
            .iter()
            .filter_map(Item::bounds)
            .reduce(Rect::union)
            .unwrap_or_default(),
    }
}

/// Returns the color of the border that separates `color` from the image.
fn halo_color(color: Color) -> Color {
    if color == Color::WHITE {
        color.contrasting()
    } else {
        Color::WHITE
    }
}

fn halo_width(style: Style) -> f32 {
    (style.width * HALO_SHARE).max(MIN_HALO)
}

fn draw_stroke(path: Path, style: Style) -> Vec<Item> {
    let mut items = Vec::with_capacity(2);
    if style.outlined {
        items.push(Item::Stroke {
            path: path.clone(),
            color: halo_color(style.color),
            width: style.width + 2. * halo_width(style),
        });
    }
    items.push(Item::Stroke {
        path,
        color: style.color,
        width: style.width,
    });
    items
}

fn draw_area(path: Path, style: Style) -> Vec<Item> {
    let mut items = draw_stroke(path.clone(), style);
    if style.filled {
        items.push(Item::Fill {
            path,
            color: style.color,
        });
    }
    items
}

fn draw_arrow(start: Point, end: Point, bend: f32, style: Style) -> Vec<Item> {
    let Some(path) = arrow_outline(start, end, bend, style.width) else {
        return Vec::new();
    };
    // The additional line gives the arrow round corners.
    let rounding = style.width * 0.4;
    let mut items = Vec::with_capacity(3);
    if style.outlined {
        items.push(Item::Stroke {
            path: path.clone(),
            color: halo_color(style.color),
            width: rounding + 2. * halo_width(style),
        });
    }
    items.push(Item::Stroke {
        path: path.clone(),
        color: style.color,
        width: rounding,
    });
    items.push(Item::Fill {
        path,
        color: style.color,
    });
    items
}

/// Returns the outline of an arrow. The shaft becomes wider toward the head.
fn arrow_outline(start: Point, end: Point, bend: f32, width: f32) -> Option<Path> {
    /// The length of the head with the stroke width 1.
    const HEAD_LENGTH: f32 = 4.6;
    /// The distance between the shaft and the ends of the head.
    const HEAD_HALF_WIDTH: f32 = 2.2;
    /// The head is a little shorter where it touches the shaft.
    const NOTCH: f32 = 0.82;
    /// Half the width of the shaft at the start and at the head.
    const SHAFT: (f32, f32) = (0.18, 0.72);
    /// The largest share of the head in the length of a short arrow.
    const MAX_HEAD_SHARE: f32 = 0.6;

    let control = arrow_control(start, end, bend);
    let curve: Vec<Point> = (0..=ARROW_STEPS)
        .map(|step| {
            quadratic(
                start,
                control,
                end,
                f32::from(step) / f32::from(ARROW_STEPS),
            )
        })
        .collect();
    let length: f32 = curve.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
    if length <= f32::EPSILON {
        return None;
    }
    // A short arrow is thinner, so its head does not hide the whole shaft.
    let width = width.min(length * MAX_HEAD_SHARE / HEAD_LENGTH);
    let head_length = width * HEAD_LENGTH;

    let base = point_at(&curve, length - head_length);
    let direction = (end - base).normalized()?;
    let side = direction.perpendicular();
    let joint = length - head_length * NOTCH;

    let mut left = Vec::new();
    let mut right = Vec::new();
    let steps = if bend == 0. { 1 } else { ARROW_STEPS };
    for step in 0..=steps {
        let share = f32::from(step) / f32::from(steps);
        let distance = joint * share;
        let position = point_at(&curve, distance);
        let normal = if bend == 0. {
            side
        } else {
            let ahead = point_at(&curve, distance + length / f32::from(ARROW_STEPS));
            (ahead - position).normalized()?.perpendicular()
        };
        let half = width * (SHAFT.0 + (SHAFT.1 - SHAFT.0) * share);
        left.push(position + normal * half);
        right.push(position - normal * half);
    }
    left.push(base + side * (width * HEAD_HALF_WIDTH));
    left.push(end);
    left.push(base - side * (width * HEAD_HALF_WIDTH));
    left.extend(right.into_iter().rev());
    Some(Path::polygon(&left))
}

/// Returns the point after `distance` on a line of straight parts.
fn point_at(line: &[Point], distance: f32) -> Point {
    let mut rest = distance.max(0.);
    for pair in line.windows(2) {
        let length = pair[0].distance(pair[1]);
        if rest <= length && length > 0. {
            return pair[0].lerp(pair[1], rest / length);
        }
        rest -= length;
    }
    line.last().copied().unwrap_or_default()
}

fn draw_text(origin: Point, text: &str, style: Style, shaper: &dyn TextShaper) -> Vec<Item> {
    let font_size = style.font_size();
    let layout = shaper.shape(text, font_size);
    let outline = layout.outline.translated(origin);
    let mut items = Vec::new();
    let color = if style.filled {
        let area = rect(origin.x, origin.y, layout.size.width, layout.size.height);
        let path = Path::rectangle(
            area.expanded(font_size * TEXT_PADDING),
            font_size * TEXT_PADDING,
        );
        if style.outlined {
            items.push(Item::Stroke {
                path: path.clone(),
                color: halo_color(style.color),
                width: 2. * halo_width(style),
            });
        }
        items.push(Item::Fill {
            path,
            color: style.color,
        });
        style.color.contrasting()
    } else {
        if style.outlined {
            items.push(Item::Stroke {
                path: outline.clone(),
                color: halo_color(style.color),
                width: 2. * font_size * TEXT_HALO_SHARE,
            });
        }
        style.color
    };
    items.push(Item::Fill {
        path: outline,
        color,
    });
    items.extend(layout.pictures.iter().map(|(area, image)| Item::Image {
        image: image.clone(),
        area: area.translated(origin),
    }));
    items
}

/// Returns a circle with the border of the style.
fn draw_disc(center: Point, radius: f32, color: Color, style: Style) -> Vec<Item> {
    let path = Path::circle(center, radius);
    let mut items = Vec::new();
    if style.outlined {
        items.push(Item::Stroke {
            path: path.clone(),
            color: halo_color(color),
            width: 2. * halo_width(style),
        });
    }
    items.push(Item::Fill { path, color });
    items
}

/// Returns a letter with its visible middle at `center`.
fn draw_centered(
    center: Point,
    text: &str,
    font_size: f32,
    color: Color,
    shaper: &dyn TextShaper,
) -> Option<Item> {
    let outline = &shaper.shape(text, font_size).outline;
    let offset = center - outline.bounds()?.center();
    Some(Item::Fill {
        path: outline.translated(offset),
        color,
    })
}

fn draw_number(center: Point, value: u32, style: Style, shaper: &dyn TextShaper) -> Vec<Item> {
    let radius = style.number_radius();
    let text = value.to_string();
    let share = if text.len() < 3 {
        NUMBER_FONT_SIZE
    } else {
        LONG_NUMBER_FONT_SIZE
    };
    let mut items = draw_disc(center, radius, style.color, style);
    let color = style.color.contrasting();
    items.extend(draw_centered(center, &text, radius * share, color, shaper));
    items
}

fn draw_stamp(center: Point, stamp: Stamp, style: Style, shaper: &dyn TextShaper) -> Vec<Item> {
    let radius = style.stamp_radius();
    let at = |x: f32, y: f32| center + point(x, y) * radius;
    let stroke = |path: Path| Item::Stroke {
        path,
        color: Color::WHITE,
        width: radius * 0.22,
    };
    let fill = |path: Path| Item::Fill {
        path,
        color: Color::WHITE,
    };
    let letter =
        |text: &str| draw_centered(center, text, radius * STAMP_FONT_SIZE, Color::WHITE, shaper);
    let mut items = draw_disc(center, radius, stamp.color(), style);
    match stamp {
        Stamp::Check => items.push(stroke(Path::polyline(&[
            at(-0.42, 0.04),
            at(-0.12, 0.34),
            at(0.44, -0.30),
        ]))),
        Stamp::Cross => {
            let mut cross = Path::line(at(-0.34, -0.34), at(0.34, 0.34));
            cross.extend(&Path::line(at(0.34, -0.34), at(-0.34, 0.34)));
            items.push(stroke(cross));
        }
        Stamp::Attention => items.extend(letter("!")),
        Stamp::Question => items.extend(letter("?")),
        Stamp::Heart => items.push(fill(heart(at))),
        Stamp::Star => items.push(fill(star(at))),
    }
    items
}

fn heart(at: impl Fn(f32, f32) -> Point) -> Path {
    let mut path = Path::new();
    path.push(Segment::Move(at(0., 0.52)));
    path.push(Segment::Cubic(
        at(-0.75, 0.05),
        at(-0.56, -0.5),
        at(-0.25, -0.44),
    ));
    path.push(Segment::Cubic(
        at(-0.12, -0.42),
        at(-0.03, -0.32),
        at(0., -0.22),
    ));
    path.push(Segment::Cubic(
        at(0.03, -0.32),
        at(0.12, -0.42),
        at(0.25, -0.44),
    ));
    path.push(Segment::Cubic(at(0.56, -0.5), at(0.75, 0.05), at(0., 0.52)));
    path.push(Segment::Close);
    path
}

fn star(at: impl Fn(f32, f32) -> Point) -> Path {
    const CORNERS: u8 = 10;
    const RADII: [f32; 2] = [0.62, 0.27];
    let corners: Vec<Point> = (0..CORNERS)
        .map(|corner| {
            let angle = std::f32::consts::TAU * f32::from(corner) / f32::from(CORNERS);
            let radius = RADII[usize::from(corner % 2)];
            at(radius * angle.sin(), -radius * angle.cos())
        })
        .collect();
    Path::polygon(&corners)
}

/// Returns the instruction that makes everything in `area` dark except the
/// `spotlights`, or `None` if there are no spotlights in the area.
pub fn dimming(area: Rect, spotlights: &[Rect]) -> Option<Item> {
    /// Text outside the spotlights stays readable.
    const OPACITY: f32 = 0.55;

    let spotlights: Vec<Rect> = spotlights
        .iter()
        .map(|spotlight| spotlight.intersection(area))
        .filter(|spotlight| !spotlight.is_empty())
        .collect();
    if spotlights.is_empty() {
        return None;
    }
    // The edges divide the image into rows. In each row, the dark parts are the
    // gaps between the spotlights. Spotlights can overlap.
    let mut edges: Vec<f32> = spotlights
        .iter()
        .flat_map(|spotlight| [spotlight.top(), spotlight.bottom()])
        .chain([area.top(), area.bottom()])
        .collect();
    edges.sort_by(f32::total_cmp);

    let mut path = Path::new();
    for pair in edges.windows(2) {
        let (top, bottom) = (pair[0], pair[1]);
        if bottom <= top {
            continue;
        }
        let mut bright: Vec<Rect> = spotlights
            .iter()
            .copied()
            .filter(|spotlight| spotlight.top() <= top && spotlight.bottom() >= bottom)
            .collect();
        bright.sort_by(|a, b| a.left().total_cmp(&b.left()));
        let mut left = area.left();
        for spotlight in bright
            .into_iter()
            .chain([rect(area.right(), top, 0., bottom - top)])
        {
            if spotlight.left() > left {
                let gap = Rect::from_corners(point(left, top), point(spotlight.left(), bottom));
                path.extend(&Path::rectangle(gap, 0.));
            }
            left = left.max(spotlight.right());
        }
    }
    Some(Item::Fill {
        path,
        color: Color::BLACK.with_opacity(OPACITY),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{annotation::AnnotationId, redaction::Method, text::Boxes};

    fn annotation(shape: Shape) -> Annotation {
        Annotation {
            id: AnnotationId(1),
            shape,
            style: Style {
                color: Color::PALETTE[0],
                width: 4.,
                filled: false,
                outlined: false,
            },
        }
    }

    #[test]
    fn an_arrow_ends_at_the_pointer() {
        for bend in [0., 0.3, -0.5] {
            let arrow = annotation(Shape::Arrow {
                start: point(10., 50.),
                end: point(210., 50.),
                bend,
            });
            let items = draw(&arrow, &Boxes);
            let Some(Item::Fill { path, .. }) = items.last() else {
                panic!("an arrow is a filled path");
            };
            assert!(path.distance_to(point(210., 50.)) < 0.01, "bend {bend}");
            assert!(path.distance_to(point(10., 50.)) < 2., "bend {bend}");
        }
    }

    #[test]
    fn a_short_arrow_keeps_its_length() {
        let arrow = annotation(Shape::Arrow {
            start: point(0., 0.),
            end: point(6., 0.),
            bend: 0.,
        });
        let area = bounds(&arrow, &Boxes);
        assert!(area.size.width < 9., "{area:?}");
        let nothing = annotation(Shape::Arrow {
            start: point(5., 5.),
            end: point(5., 5.),
            bend: 0.,
        });
        assert!(draw(&nothing, &Boxes).is_empty());
    }

    #[test]
    fn the_border_is_below_the_shape() {
        let mut line = annotation(Shape::Line {
            start: point(0., 0.),
            end: point(9., 9.),
        });
        line.style.outlined = true;
        let items = draw(&line, &Boxes);
        let widths: Vec<(Color, f32)> = items
            .iter()
            .filter_map(|item| match item {
                Item::Stroke { color, width, .. } => Some((*color, *width)),
                _ => None,
            })
            .collect();
        assert_eq!(widths[0].0, Color::WHITE);
        assert!(widths[0].1 > widths[1].1);

        line.style.color = Color::WHITE;
        let Item::Stroke { color, .. } = &draw(&line, &Boxes)[0] else {
            panic!("a line is a stroke");
        };
        assert_ne!(*color, Color::WHITE, "the border must be visible");
    }

    #[test]
    fn the_number_is_in_the_middle_of_its_circle() {
        for value in [1, 42, 1234] {
            let center = point(100., 80.);
            let items = draw(&annotation(Shape::Number { center, value }), &Boxes);
            let digits = items[1].bounds().unwrap();
            assert!(digits.center().distance(center) < 1e-3);
            let disc = items[0].bounds().unwrap();
            assert_eq!(disc.union(digits), disc, "{value} fits into the circle");
        }
    }

    #[test]
    fn every_stamp_has_a_symbol_inside_its_circle() {
        for stamp in Stamp::ALL {
            let center = point(50., 50.);
            let items = draw(&annotation(Shape::Stamp { center, stamp }), &Boxes);
            let disc = items[0].bounds().unwrap();
            let symbol = items[1].bounds().unwrap();
            assert_eq!(disc.union(symbol), disc, "{stamp:?}");
        }
    }

    #[test]
    fn only_the_line_of_an_empty_rectangle_reacts_to_the_pointer() {
        let area = rect(0., 0., 100., 100.);
        let mut rectangle = annotation(Shape::Rectangle {
            area,
            rounded: false,
        });
        let is_hit = |annotation: &Annotation, position: Point| {
            draw(annotation, &Boxes)
                .iter()
                .any(|item| item.is_hit(position, 2.))
        };
        assert!(is_hit(&rectangle, point(3., 50.)));
        assert!(!is_hit(&rectangle, point(50., 50.)));
        rectangle.style.filled = true;
        assert!(is_hit(&rectangle, point(50., 50.)));
    }

    #[test]
    fn changes_of_the_image_have_no_instructions() {
        let area = rect(0., 0., 10., 10.);
        for shape in [
            Shape::Spotlight { area },
            Shape::Redaction {
                area,
                method: Method::Blur,
            },
        ] {
            assert!(draw(&annotation(shape), &Boxes).is_empty());
        }
    }

    #[test]
    fn overlapping_spotlights_stay_bright() {
        let image = rect(0., 0., 100., 100.);
        let spotlights = [rect(10., 10., 40., 40.), rect(30., 30., 40., 40.)];
        let Some(Item::Fill { path, .. }) = dimming(image, &spotlights) else {
            panic!("spotlights make the image dark");
        };
        for x in (1..100).step_by(3) {
            for y in (1..100).step_by(3) {
                let position = point(x as f32 + 0.5, y as f32 + 0.5);
                let is_bright = spotlights.iter().any(|area| area.contains(position));
                assert_eq!(path.encloses(position), !is_bright, "{position:?}");
            }
        }
        assert_eq!(dimming(image, &[]), None);
    }

    #[test]
    fn a_spotlight_outside_the_image_changes_nothing() {
        let image = rect(0., 0., 100., 100.);
        let outside = rect(150., 10., 50., 10.);
        assert_eq!(dimming(image, &[outside]), None);
        let inside = rect(10., 10., 20., 20.);
        assert_eq!(
            dimming(image, &[inside, outside]),
            dimming(image, &[inside])
        );
    }
}
