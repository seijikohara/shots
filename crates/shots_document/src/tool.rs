//! Creates annotations with the pointer.

use crate::{
    annotation::{Shape, Stamp},
    geometry::{Point, Rect, snap_to_45_degrees, snap_to_square},
    redaction::Method,
};

/// The shortest distance in pixels between two points of a freehand line.
const MIN_STEP: f32 = 1.5;

/// The action of the pointer in the editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tool {
    /// Selects and moves annotations.
    Select,
    /// Selects the visible part of the image.
    Crop,
    /// Draws an arrow.
    #[default]
    Arrow,
    /// Draws a straight line.
    Line,
    /// Draws a rectangle.
    Rectangle,
    /// Draws an ellipse.
    Ellipse,
    /// Draws a freehand line.
    Pen,
    /// Marks a part of the image with a translucent color.
    Highlighter,
    /// Adds a text.
    Text,
    /// Adds the next number.
    Number,
    /// Adds a symbol.
    Stamp,
    /// Makes the image dark outside an area.
    Spotlight,
    /// Hides an area.
    Redact,
    /// Changes the area around the image. The pointer selects annotations.
    Backdrop,
}

/// The settings that apply only to some tools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToolOptions {
    /// Whether new rectangles have round corners.
    pub rounded: bool,
    /// The symbol of new stamps.
    pub stamp: Stamp,
    /// How new redactions hide the image.
    pub method: Method,
}

impl Tool {
    /// Returns the shape that the tool starts at `position`, or `None` if the
    /// tool creates no annotation. `number` is the value of a new number.
    pub fn shape_at(self, position: Point, options: ToolOptions, number: u32) -> Option<Shape> {
        let (start, end) = (position, position);
        let area = Rect::from_corners(position, position);
        Some(match self {
            Self::Select | Self::Crop | Self::Backdrop => return None,
            Self::Arrow => Shape::Arrow {
                start,
                end,
                bend: 0.,
            },
            Self::Line => Shape::Line { start, end },
            Self::Rectangle => Shape::Rectangle {
                area,
                rounded: options.rounded,
            },
            Self::Ellipse => Shape::Ellipse { area },
            Self::Pen => Shape::Pen {
                points: vec![position],
            },
            Self::Highlighter => Shape::Highlighter {
                points: vec![position],
            },
            Self::Text => Shape::Text {
                origin: position,
                text: String::new(),
            },
            Self::Number => Shape::Number {
                center: position,
                value: number,
            },
            Self::Stamp => Shape::Stamp {
                center: position,
                stamp: options.stamp,
            },
            Self::Spotlight => Shape::Spotlight { area },
            Self::Redact => Shape::Redaction {
                area,
                method: options.method,
            },
        })
    }
}

impl Shape {
    /// Changes a new shape while the user drags from `start` to `to`.
    ///
    /// With `is_constrained`, lines snap to multiples of 45 degrees and
    /// rectangles become squares.
    pub fn drag(&mut self, start: Point, to: Point, is_constrained: bool) {
        let line_end = if is_constrained {
            snap_to_45_degrees(start, to)
        } else {
            to
        };
        match self {
            Self::Arrow { end, .. } | Self::Line { end, .. } => *end = line_end,
            Self::Rectangle { area, .. }
            | Self::Ellipse { area }
            | Self::Spotlight { area }
            | Self::Redaction { area, .. } => {
                let corner = if is_constrained {
                    snap_to_square(start, to)
                } else {
                    to
                };
                *area = Rect::from_corners(start, corner);
            }
            Self::Pen { points } | Self::Highlighter { points } => {
                if is_constrained {
                    *points = vec![start, line_end];
                } else if points
                    .last()
                    .is_none_or(|last| last.distance(to) >= MIN_STEP)
                {
                    points.push(to);
                }
            }
            Self::Text {
                origin: position, ..
            }
            | Self::Number {
                center: position, ..
            }
            | Self::Stamp {
                center: position, ..
            } => *position = to,
        }
    }

    /// Returns whether the shape is too small to be intentional. A click
    /// without a movement creates such a shape.
    pub fn is_negligible(&self, min_size: f32) -> bool {
        match self {
            Self::Arrow { start, end, .. } | Self::Line { start, end } => {
                start.distance(*end) < min_size
            }
            Self::Rectangle { area, .. }
            | Self::Ellipse { area }
            | Self::Spotlight { area }
            | Self::Redaction { area, .. } => {
                area.size.width < min_size || area.size.height < min_size
            }
            Self::Pen { points } | Self::Highlighter { points } => points.is_empty(),
            Self::Text { text, .. } => text.trim().is_empty(),
            Self::Number { .. } | Self::Stamp { .. } => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{point, rect};

    fn drag(tool: Tool, to: Point, is_constrained: bool) -> Shape {
        let start = point(10., 10.);
        let mut shape = tool.shape_at(start, ToolOptions::default(), 3).unwrap();
        shape.drag(start, to, is_constrained);
        shape
    }

    #[test]
    fn a_drag_in_any_direction_creates_an_area() {
        let area = rect(4., 10., 6., 20.);
        let shape = drag(Tool::Ellipse, point(4., 30.), false);
        assert_eq!(shape, Shape::Ellipse { area });
        let shape = drag(Tool::Ellipse, point(4., 30.), true);
        let area = rect(-10., 10., 20., 20.);
        assert_eq!(shape, Shape::Ellipse { area });
    }

    #[test]
    fn a_click_creates_no_area_but_a_number() {
        let click = point(10., 10.);
        for tool in [Tool::Arrow, Tool::Rectangle, Tool::Redact, Tool::Text] {
            assert!(drag(tool, click, false).is_negligible(3.), "{tool:?}");
        }
        for tool in [Tool::Number, Tool::Stamp, Tool::Pen] {
            assert!(!drag(tool, click, false).is_negligible(3.), "{tool:?}");
        }
    }

    #[test]
    fn a_freehand_line_ignores_tiny_movements() {
        let mut shape = drag(Tool::Pen, point(10.5, 10.), false);
        assert!(matches!(&shape, Shape::Pen { points } if points.len() == 1));
        shape.drag(point(10., 10.), point(14., 10.), false);
        assert!(matches!(&shape, Shape::Pen { points } if points.len() == 2));
    }

    #[test]
    fn a_constrained_highlighter_is_straight() {
        let shape = drag(Tool::Highlighter, point(60., 12.), true);
        let Shape::Highlighter { points } = shape else {
            panic!("the tool creates a highlighter");
        };
        assert_eq!(points.len(), 2);
        assert!((points[1].y - 10.).abs() < 1e-3);
    }

    #[test]
    fn some_tools_create_nothing() {
        for tool in [Tool::Select, Tool::Crop, Tool::Backdrop] {
            assert_eq!(tool.shape_at(Point::ZERO, ToolOptions::default(), 1), None);
        }
    }
}
