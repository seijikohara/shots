//! The shapes that a user adds to a screenshot.

use serde::{Deserialize, Serialize};

use crate::{
    color::Color,
    geometry::{Point, Rect, point, snap_to_45_degrees, snap_to_square},
    path::quadratic,
    redaction::Method,
};

/// The font size of a text with the stroke width 1.
const FONT_SIZE: f32 = 6.;
/// The radius of a number with the stroke width 1.
const NUMBER_RADIUS: f32 = 3.6;
/// The radius of a stamp with the stroke width 1.
const STAMP_RADIUS: f32 = 4.8;
/// The smallest stroke width after a change with a handle.
const MIN_WIDTH: f32 = 1.;
/// The largest stroke width after a change with a handle.
const MAX_WIDTH: f32 = 200.;
/// The largest distance between an arrow and the straight line between its
/// ends, as a share of its length.
const MAX_BEND: f32 = 0.8;
/// An arrow is straight if its bend is smaller than this share of its length.
const STRAIGHT_BEND: f32 = 0.03;

/// Identifies an annotation in its document.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct AnnotationId(pub u64);

/// A shape with its style.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    /// Identifies the annotation. The number does not change with the shape.
    pub id: AnnotationId,
    /// The form and the position.
    pub shape: Shape,
    /// The colors and the size of the strokes.
    pub style: Style,
}

/// The form and the position of an annotation in the pixels of the image.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    /// An arrow that becomes wider toward its head.
    Arrow {
        /// The narrow end.
        start: Point,
        /// The tip.
        end: Point,
        /// The distance between the middle of the arrow and the straight line,
        /// as a share of the distance between the ends.
        bend: f32,
    },
    /// A straight line.
    Line {
        /// The first end.
        start: Point,
        /// The second end.
        end: Point,
    },
    /// A rectangle.
    Rectangle {
        /// The area inside the middle of the stroke.
        area: Rect,
        /// Whether the corners are round.
        rounded: bool,
    },
    /// An ellipse.
    Ellipse {
        /// The area around the middle of the stroke.
        area: Rect,
    },
    /// A freehand line.
    Pen {
        /// The positions of the pointer.
        points: Vec<Point>,
    },
    /// A wide, translucent freehand line.
    Highlighter {
        /// The positions of the pointer.
        points: Vec<Point>,
    },
    /// A text with one or more lines.
    Text {
        /// The upper left corner.
        origin: Point,
        /// The content.
        text: String,
    },
    /// A number in a circle, for the steps of an instruction.
    Number {
        /// The middle of the circle.
        center: Point,
        /// The number.
        value: u32,
    },
    /// A symbol in a circle.
    Stamp {
        /// The middle of the circle.
        center: Point,
        /// The symbol.
        stamp: Stamp,
    },
    /// An area that stays bright while the rest of the image becomes dark.
    Spotlight {
        /// The bright area.
        area: Rect,
    },
    /// An area that hides the image.
    Redaction {
        /// The hidden area.
        area: Rect,
        /// How the area hides the image.
        method: Method,
    },
}

/// The symbol of a stamp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Stamp {
    /// A check mark for something that is correct.
    #[default]
    Check,
    /// A cross for something that is wrong.
    Cross,
    /// An exclamation mark for a warning.
    Attention,
    /// A question mark.
    Question,
    /// A heart.
    Heart,
    /// A star.
    Star,
}

impl Stamp {
    /// All stamps in the order of the controls.
    pub const ALL: [Self; 6] = [
        Self::Check,
        Self::Cross,
        Self::Attention,
        Self::Question,
        Self::Heart,
        Self::Star,
    ];

    /// Returns the background color. The color is part of the meaning, so the
    /// user cannot change it.
    pub const fn color(self) -> Color {
        match self {
            Self::Check => Color::rgb(0x1F_B1_41),
            Self::Cross => Color::rgb(0xE5_2D_3C),
            Self::Attention => Color::rgb(0xFF_8A_00),
            Self::Question => Color::rgb(0x0A_7A_FF),
            Self::Heart => Color::rgb(0xFF_2D_55),
            Self::Star => Color::rgb(0xF2_B2_00),
        }
    }
}

/// The colors and the size of an annotation.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Style {
    /// The main color.
    pub color: Color,
    /// The width of the strokes in pixels. The size of texts, numbers, and
    /// stamps also depends on this value.
    pub width: f32,
    /// Whether the color fills the shape. A filled text has a background.
    pub filled: bool,
    /// Whether a white border separates the shape from the image.
    pub outlined: bool,
    /// Whether the shape has a shadow. A highlighter, a spotlight, and a
    /// redaction never have one.
    pub shadow: bool,
}

impl Style {
    /// Returns the font size of a text.
    pub fn font_size(self) -> f32 {
        self.width * FONT_SIZE
    }

    /// Returns the radius of a number.
    pub fn number_radius(self) -> f32 {
        self.width * NUMBER_RADIUS
    }

    /// Returns the radius of a stamp.
    pub fn stamp_radius(self) -> f32 {
        self.width * STAMP_RADIUS
    }

    fn scaled(self, factor: f32) -> Self {
        Self {
            width: (self.width * factor).clamp(MIN_WIDTH, MAX_WIDTH),
            ..self
        }
    }
}

/// A part of a selected annotation that the user can drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(missing_docs, reason = "the names describe the positions")]
pub enum Handle {
    Start,
    End,
    /// The middle of an arrow. It changes the bend.
    Bend,
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl Handle {
    /// The handles in the corners of a rectangle.
    pub const CORNERS: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomRight,
        Self::BottomLeft,
    ];

    /// The handles in the corners and on the edges of a rectangle.
    pub const BOX: [Self; 8] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomRight,
        Self::BottomLeft,
        Self::Top,
        Self::Right,
        Self::Bottom,
        Self::Left,
    ];

    /// Returns the position on the edge of `area`. A handle that does not
    /// belong to a rectangle is in the center.
    pub fn position(self, area: Rect) -> Point {
        let center = area.center();
        let x = match self {
            Self::TopLeft | Self::Left | Self::BottomLeft => area.left(),
            Self::TopRight | Self::Right | Self::BottomRight => area.right(),
            _ => center.x,
        };
        let y = match self {
            Self::TopLeft | Self::Top | Self::TopRight => area.top(),
            Self::BottomLeft | Self::Bottom | Self::BottomRight => area.bottom(),
            _ => center.y,
        };
        point(x, y)
    }

    /// Returns the handle on the other side of the center.
    pub const fn opposite(self) -> Self {
        match self {
            Self::Start => Self::End,
            Self::End => Self::Start,
            Self::Bend => Self::Bend,
            Self::TopLeft => Self::BottomRight,
            Self::Top => Self::Bottom,
            Self::TopRight => Self::BottomLeft,
            Self::Right => Self::Left,
            Self::BottomRight => Self::TopLeft,
            Self::Bottom => Self::Top,
            Self::BottomLeft => Self::TopRight,
            Self::Left => Self::Right,
        }
    }

    /// Returns `area` after the user moved this handle to `to`. With
    /// `is_square`, a corner keeps the width and the height equal.
    pub fn resize(self, area: Rect, to: Point, is_square: bool) -> Rect {
        let anchor = self.opposite().position(area);
        match self {
            Self::Top | Self::Bottom => {
                Rect::from_corners(point(area.left(), anchor.y), point(area.right(), to.y))
            }
            Self::Left | Self::Right => {
                Rect::from_corners(point(anchor.x, area.top()), point(to.x, area.bottom()))
            }
            Self::Start | Self::End | Self::Bend => area,
            _ if is_square => Rect::from_corners(anchor, snap_to_square(anchor, to)),
            _ => Rect::from_corners(anchor, to),
        }
    }
}

impl Annotation {
    /// Returns the annotation at another position.
    #[must_use]
    pub fn translated(&self, offset: Point) -> Self {
        let mut moved = self.clone();
        match &mut moved.shape {
            Shape::Arrow { start, end, .. } | Shape::Line { start, end } => {
                *start += offset;
                *end += offset;
            }
            Shape::Rectangle { area, .. }
            | Shape::Ellipse { area }
            | Shape::Spotlight { area }
            | Shape::Redaction { area, .. } => area.origin += offset,
            Shape::Pen { points } | Shape::Highlighter { points } => {
                for point in points {
                    *point += offset;
                }
            }
            Shape::Text { origin, .. } => *origin += offset,
            Shape::Number { center, .. } | Shape::Stamp { center, .. } => *center += offset,
        }
        moved
    }

    /// Returns the handles and their positions. `bounds` is the area that the
    /// annotation covers.
    pub fn handles(&self, bounds: Rect) -> Vec<(Handle, Point)> {
        let on = |handles: &[Handle], area: Rect| {
            handles
                .iter()
                .map(|&handle| (handle, handle.position(area)))
                .collect()
        };
        match &self.shape {
            &Shape::Arrow { start, end, bend } => vec![
                (Handle::Start, start),
                (Handle::End, end),
                (Handle::Bend, arrow_middle(start, end, bend)),
            ],
            &Shape::Line { start, end } => vec![(Handle::Start, start), (Handle::End, end)],
            Shape::Rectangle { area, .. }
            | Shape::Ellipse { area }
            | Shape::Spotlight { area }
            | Shape::Redaction { area, .. } => on(&Handle::BOX, *area),
            Shape::Pen { .. }
            | Shape::Highlighter { .. }
            | Shape::Text { .. }
            | Shape::Number { .. }
            | Shape::Stamp { .. } => on(&Handle::CORNERS, bounds),
        }
    }

    /// Returns the annotation after the user moved `handle` to `to`.
    ///
    /// `bounds` is the area that the annotation covered before. With
    /// `is_constrained`, lines snap to multiples of 45 degrees and rectangles
    /// become squares.
    #[must_use]
    pub fn with_handle_at(
        &self,
        handle: Handle,
        to: Point,
        is_constrained: bool,
        bounds: Rect,
    ) -> Self {
        let mut changed = self.clone();
        match &mut changed.shape {
            Shape::Arrow { start, end, bend } if handle == Handle::Bend => {
                *bend = bend_through(*start, *end, to);
            }
            Shape::Arrow { start, end, .. } | Shape::Line { start, end } => {
                let (moved, fixed) = match handle {
                    Handle::Start => (start, *end),
                    _ => (end, *start),
                };
                *moved = if is_constrained {
                    snap_to_45_degrees(fixed, to)
                } else {
                    to
                };
            }
            Shape::Rectangle { area, .. }
            | Shape::Ellipse { area }
            | Shape::Spotlight { area }
            | Shape::Redaction { area, .. } => *area = handle.resize(*area, to, is_constrained),
            Shape::Pen { points } | Shape::Highlighter { points } => {
                // The area contains the stroke, which keeps its width.
                let stroke = points
                    .iter()
                    .map(|point| point.x - bounds.left())
                    .fold(f32::INFINITY, f32::min);
                let target = handle.resize(bounds, to, is_constrained).expanded(-stroke);
                let bounds = bounds.expanded(-stroke);
                let share = |value: f32, start: f32, length: f32| {
                    if length > 0. {
                        (value - start) / length
                    } else {
                        0.5
                    }
                };
                for point in points {
                    let x = share(point.x, bounds.left(), bounds.size.width);
                    let y = share(point.y, bounds.top(), bounds.size.height);
                    *point = target.origin
                        + crate::geometry::point(x * target.size.width, y * target.size.height);
                }
            }
            Shape::Text { origin, .. } => {
                let anchor = handle.opposite().position(bounds);
                let factor = scale_factor(anchor, handle.position(bounds), to);
                let style = self.style.scaled(factor);
                // The limits of the size can change the factor.
                let factor = style.width / self.style.width;
                *origin = anchor + (*origin - anchor) * factor;
                changed.style = style;
            }
            Shape::Number { center, .. } | Shape::Stamp { center, .. } => {
                let factor = scale_factor(*center, handle.position(bounds), to);
                changed.style = self.style.scaled(factor);
            }
        }
        changed
    }

    /// Returns whether all numbers are usable. A damaged file can contain other
    /// numbers.
    pub fn is_usable(&self) -> bool {
        (MIN_WIDTH..=MAX_WIDTH).contains(&self.style.width)
            && match &self.shape {
                Shape::Arrow { start, end, bend } => {
                    start.is_finite() && end.is_finite() && bend.is_finite()
                }
                Shape::Line { start, end } => start.is_finite() && end.is_finite(),
                Shape::Rectangle { area, .. }
                | Shape::Ellipse { area }
                | Shape::Spotlight { area }
                | Shape::Redaction { area, .. } => area.is_finite(),
                Shape::Pen { points } | Shape::Highlighter { points } => {
                    points.iter().all(|point| point.is_finite())
                }
                Shape::Text { origin, .. } => origin.is_finite(),
                Shape::Number { center, .. } | Shape::Stamp { center, .. } => center.is_finite(),
            }
    }
}

/// Returns how much the distance to `anchor` changed.
fn scale_factor(anchor: Point, from: Point, to: Point) -> f32 {
    let before = anchor.distance(from);
    if before <= f32::EPSILON {
        return 1.;
    }
    // A pointer on the other side of the anchor must not enlarge the shape.
    let direction = (from - anchor) * (1. / before);
    ((to - anchor).dot(direction) / before).max(0.)
}

/// Returns the control point of the curve that an arrow follows.
pub(crate) fn arrow_control(start: Point, end: Point, bend: f32) -> Point {
    start.lerp(end, 0.5) + (end - start).perpendicular() * (2. * bend)
}

/// Returns the middle of an arrow.
fn arrow_middle(start: Point, end: Point, bend: f32) -> Point {
    quadratic(start, arrow_control(start, end, bend), end, 0.5)
}

/// Returns the bend of an arrow with its middle near `middle`.
fn bend_through(start: Point, end: Point, middle: Point) -> f32 {
    let line = end - start;
    let length_squared = line.dot(line);
    if length_squared <= f32::EPSILON {
        return 0.;
    }
    let bend = (middle - start.lerp(end, 0.5)).dot(line.perpendicular()) / length_squared;
    if bend.abs() < STRAIGHT_BEND {
        0.
    } else {
        bend.clamp(-MAX_BEND, MAX_BEND)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::rect;

    const STYLE: Style = Style {
        color: Color::PALETTE[0],
        width: 4.,
        filled: false,
        outlined: true,
        shadow: true,
    };

    fn annotation(shape: Shape) -> Annotation {
        Annotation {
            id: AnnotationId(1),
            shape,
            style: STYLE,
        }
    }

    fn arrow(bend: f32) -> Annotation {
        annotation(Shape::Arrow {
            start: point(0., 0.),
            end: point(100., 0.),
            bend,
        })
    }

    #[test]
    fn the_middle_handle_bends_an_arrow() {
        let bent = arrow(0.).with_handle_at(Handle::Bend, point(50., 30.), false, Rect::default());
        let Shape::Arrow { bend, .. } = bent.shape else {
            panic!("the shape changed its kind");
        };
        assert!((bend - 0.3).abs() < 1e-5, "{bend}");
        let (_, middle) = bent.handles(Rect::default())[2];
        assert!(middle.distance(point(50., 30.)) < 1e-3, "{middle:?}");
    }

    #[test]
    fn a_small_bend_becomes_a_straight_arrow() {
        let bent = arrow(0.4).with_handle_at(Handle::Bend, point(50., 2.), false, Rect::default());
        assert_eq!(bent, arrow(0.));
    }

    #[test]
    fn the_ends_snap_to_an_angle() {
        let changed = arrow(0.).with_handle_at(Handle::End, point(90., 4.), true, Rect::default());
        let Shape::Arrow { start, end, .. } = changed.shape else {
            panic!("the shape changed its kind");
        };
        assert_eq!(start, point(0., 0.));
        assert!(end.y.abs() < 1e-3, "{end:?}");
    }

    #[test]
    fn a_corner_can_cross_the_opposite_corner() {
        let area = rect(10., 10., 20., 20.);
        let resized = Handle::BottomRight.resize(area, point(0., 5.), false);
        assert_eq!(resized, rect(0., 5., 10., 5.));
        assert_eq!(
            Handle::Left.resize(area, point(20., 99.), false),
            rect(20., 10., 10., 20.)
        );
        assert_eq!(
            Handle::BottomRight.resize(area, point(50., 30.), true),
            rect(10., 10., 40., 40.)
        );
    }

    #[test]
    fn the_opposite_corner_of_a_text_stays_in_place() {
        let text = annotation(Shape::Text {
            origin: point(10., 10.),
            text: "Text".into(),
        });
        let bounds = rect(10., 10., 40., 20.);
        let larger = text.with_handle_at(Handle::BottomRight, point(90., 50.), false, bounds);
        assert!((larger.style.width - 8.).abs() < 1e-4);
        assert_eq!(larger.shape, text.shape);

        let larger = text.with_handle_at(Handle::TopLeft, point(-30., -10.), false, bounds);
        assert!((larger.style.width - 8.).abs() < 1e-4);
        assert!(matches!(
            larger.shape,
            Shape::Text { origin, .. } if origin.distance(point(-30., -10.)) < 1e-3
        ));
    }

    #[test]
    fn a_shape_keeps_a_visible_size() {
        let number = annotation(Shape::Number {
            center: point(0., 0.),
            value: 1,
        });
        let bounds = rect(-10., -10., 20., 20.);
        for to in [point(0., 0.), point(-80., -80.)] {
            let smaller = number.with_handle_at(Handle::BottomRight, to, false, bounds);
            assert_eq!(smaller.style.width, MIN_WIDTH, "{to:?}");
        }
    }

    #[test]
    fn a_freehand_line_fills_its_new_area() {
        let pen = annotation(Shape::Pen {
            points: vec![point(0., 0.), point(10., 20.)],
        });
        let resized = pen.with_handle_at(
            Handle::BottomRight,
            point(20., 10.),
            false,
            rect(0., 0., 10., 20.),
        );
        assert_eq!(
            resized.shape,
            Shape::Pen {
                points: vec![point(0., 0.), point(20., 10.)]
            }
        );

        let level = annotation(Shape::Pen {
            points: vec![point(0., 5.), point(10., 5.)],
        });
        let resized = level.with_handle_at(
            Handle::BottomRight,
            point(20., 10.),
            false,
            rect(0., 5., 10., 0.),
        );
        assert!(resized.is_usable());
    }

    #[test]
    fn the_opposite_corner_of_a_thick_line_does_not_move() {
        let marker = annotation(Shape::Highlighter {
            points: vec![point(0., 0.), point(200., 50.)],
        });
        let stroke = 16.;
        let resized = marker.with_handle_at(
            Handle::BottomRight,
            point(400. + stroke, 100. + stroke),
            false,
            rect(0., 0., 200., 50.).expanded(stroke),
        );
        let points = vec![point(0., 0.), point(400., 100.)];
        assert_eq!(resized.shape, Shape::Highlighter { points });
    }

    #[test]
    fn a_translation_moves_every_shape() {
        let offset = point(3., -4.);
        let area = rect(1., 2., 3., 4.);
        let moved = area.translated(offset);
        for (shape, expected) in [
            (Shape::Ellipse { area }, Shape::Ellipse { area: moved }),
            (Shape::Spotlight { area }, Shape::Spotlight { area: moved }),
            (
                Shape::Number {
                    center: point(0., 0.),
                    value: 7,
                },
                Shape::Number {
                    center: offset,
                    value: 7,
                },
            ),
        ] {
            assert_eq!(annotation(shape).translated(offset).shape, expected);
        }
    }

    #[test]
    fn detects_numbers_that_are_not_finite() {
        assert!(arrow(0.).is_usable());
        assert!(!arrow(f32::NAN).is_usable());
        let area = rect(0., 0., f32::INFINITY, 1.);
        assert!(!annotation(Shape::Ellipse { area }).is_usable());
        let mut flat = arrow(0.);
        flat.style.width = 0.;
        assert!(!flat.is_usable());
    }
}
