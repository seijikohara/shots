//! Outlines of shapes.
//!
//! The window and the exported image draw the same paths, so they look the
//! same.

use crate::geometry::{Point, Rect, point};

/// The distance of the control points that approximates a quarter circle with
/// the radius 1.
const CIRCLE: f32 = 0.552_284_8;

/// The number of lines that replace a curve for measurements.
const CURVE_STEPS: u8 = 12;
/// The number of lines that replace a curve if a small difference is
/// acceptable.
const COARSE_CURVE_STEPS: u8 = 2;
/// The largest number of points that one line replaces. The limit keeps the
/// time proportional to the number of points.
const MAX_SKIPPED: usize = 16;

/// A part of a [`Path`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    /// Starts a new contour.
    Move(Point),
    /// Draws a straight line.
    Line(Point),
    /// Draws a quadratic Bézier curve with a control point and an end.
    Quad(Point, Point),
    /// Draws a cubic Bézier curve with two control points and an end.
    Cubic(Point, Point, Point),
    /// Returns to the start of the contour.
    Close,
}

impl Segment {
    fn map(self, map: impl Fn(Point) -> Point) -> Self {
        match self {
            Self::Move(to) => Self::Move(map(to)),
            Self::Line(to) => Self::Line(map(to)),
            Self::Quad(control, to) => Self::Quad(map(control), map(to)),
            Self::Cubic(first, second, to) => Self::Cubic(map(first), map(second), map(to)),
            Self::Close => Self::Close,
        }
    }
}

/// A sequence of lines and curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    segments: Vec<Segment>,
}

impl Path {
    /// Creates an empty path.
    pub const fn new() -> Self {
        Self {
            segments: Vec::new(),
        }
    }

    /// Returns the parts of the path.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Returns whether the path draws nothing.
    pub const fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// Adds a part.
    pub fn push(&mut self, segment: Segment) {
        self.segments.push(segment);
    }

    /// Adds all parts of `other`.
    pub fn extend(&mut self, other: &Self) {
        self.segments.extend_from_slice(&other.segments);
    }

    /// Creates a straight line.
    pub fn line(from: Point, to: Point) -> Self {
        Self::polyline(&[from, to])
    }

    /// Creates an open contour through `points`.
    pub fn polyline(points: &[Point]) -> Self {
        let mut points = points.iter().copied();
        let mut path = Self::new();
        path.segments.extend(points.next().map(Segment::Move));
        path.segments.extend(points.map(Segment::Line));
        path
    }

    /// Creates a closed contour through `points`.
    pub fn polygon(points: &[Point]) -> Self {
        let mut path = Self::polyline(points);
        if !path.is_empty() {
            path.push(Segment::Close);
        }
        path
    }

    /// Creates a soft curve near the points of a freehand line.
    pub fn freehand(points: &[Point]) -> Self {
        let (&[first, ..], &[.., last]) = (points, points) else {
            return Self::new();
        };
        let mut path = Self::new();
        path.push(Segment::Move(first));
        // Each curve ends in the middle between two points, so the direction
        // does not change suddenly.
        for pair in points[1..].windows(2) {
            path.push(Segment::Quad(pair[0], pair[0].lerp(pair[1], 0.5)));
        }
        path.push(Segment::Line(last));
        path
    }

    /// Creates a rectangle with rounded corners. The radius 0 creates sharp
    /// corners.
    pub fn rectangle(rect: Rect, radius: f32) -> Self {
        let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
        let radius = radius.min(rect.size.width / 2.).min(rect.size.height / 2.);
        if radius <= 0. {
            return Self::polygon(&[
                point(left, top),
                point(right, top),
                point(right, bottom),
                point(left, bottom),
            ]);
        }
        let near = radius * (1. - CIRCLE);
        let segments = vec![
            Segment::Move(point(left + radius, top)),
            Segment::Line(point(right - radius, top)),
            Segment::Cubic(
                point(right - near, top),
                point(right, top + near),
                point(right, top + radius),
            ),
            Segment::Line(point(right, bottom - radius)),
            Segment::Cubic(
                point(right, bottom - near),
                point(right - near, bottom),
                point(right - radius, bottom),
            ),
            Segment::Line(point(left + radius, bottom)),
            Segment::Cubic(
                point(left + near, bottom),
                point(left, bottom - near),
                point(left, bottom - radius),
            ),
            Segment::Line(point(left, top + radius)),
            Segment::Cubic(
                point(left, top + near),
                point(left + near, top),
                point(left + radius, top),
            ),
            Segment::Close,
        ];
        Self { segments }
    }

    /// Creates the largest ellipse inside `rect`.
    pub fn ellipse(rect: Rect) -> Self {
        let center = rect.center();
        let (x, y) = (rect.size.width / 2., rect.size.height / 2.);
        let (near_x, near_y) = (x * CIRCLE, y * CIRCLE);
        let at = |dx: f32, dy: f32| center + point(dx, dy);
        let segments = vec![
            Segment::Move(at(x, 0.)),
            Segment::Cubic(at(x, near_y), at(near_x, y), at(0., y)),
            Segment::Cubic(at(-near_x, y), at(-x, near_y), at(-x, 0.)),
            Segment::Cubic(at(-x, -near_y), at(-near_x, -y), at(0., -y)),
            Segment::Cubic(at(near_x, -y), at(x, -near_y), at(x, 0.)),
            Segment::Close,
        ];
        Self { segments }
    }

    /// Creates a circle.
    pub fn circle(center: Point, radius: f32) -> Self {
        let side = 2. * radius;
        Self::ellipse(Rect::centered(center, crate::geometry::size(side, side)))
    }

    /// Returns the path after every point moved.
    pub fn map(&self, map: impl Fn(Point) -> Point) -> Self {
        Self {
            segments: self
                .segments
                .iter()
                .map(|segment| segment.map(&map))
                .collect(),
        }
    }

    /// Returns the path at another position.
    pub fn translated(&self, offset: Point) -> Self {
        self.map(|point| point + offset)
    }

    /// Returns the contours as straight lines, for measurements.
    pub fn flattened(&self) -> Vec<Vec<Point>> {
        self.flattened_with(CURVE_STEPS)
    }

    /// Returns few straight lines near the path. Every line replaces only
    /// points that are closer to it than `tolerance`.
    pub(crate) fn simplified(&self, tolerance: f32) -> Self {
        let mut path = Self::new();
        for contour in self.flattened_with(COARSE_CURVE_STEPS) {
            let mut points: Vec<Point> = contour.first().copied().into_iter().collect();
            let mut start = 0;
            for end in 2..contour.len() {
                let is_near = |point: &Point| {
                    distance_to_line(*point, contour[start], contour[end]) <= tolerance
                };
                let skipped = &contour[start + 1..end];
                if skipped.len() >= MAX_SKIPPED || !skipped.iter().all(is_near) {
                    start = end - 1;
                    points.push(contour[start]);
                }
            }
            points.extend(contour.last());
            path.extend(&Self::polyline(&points));
        }
        path
    }

    /// Replaces each curve with a number of straight lines.
    fn flattened_with(&self, steps: u8) -> Vec<Vec<Point>> {
        let mut contours: Vec<Vec<Point>> = Vec::new();
        for &segment in &self.segments {
            if let Segment::Move(to) = segment {
                contours.push(vec![to]);
                continue;
            }
            let Some(contour) = contours.last_mut() else {
                continue;
            };
            let (Some(&start), Some(&from)) = (contour.first(), contour.last()) else {
                continue;
            };
            match segment {
                Segment::Move(_) => {}
                Segment::Line(to) => contour.push(to),
                Segment::Quad(control, to) => contour.extend((1..=steps).map(|step| {
                    let share = f32::from(step) / f32::from(steps);
                    quadratic(from, control, to, share)
                })),
                Segment::Cubic(first, second, to) => {
                    contour.extend((1..=steps).map(|step| {
                        let share = f32::from(step) / f32::from(steps);
                        cubic(from, first, second, to, share)
                    }));
                }
                Segment::Close => contour.push(start),
            }
        }
        contours
    }

    /// Returns the smallest rectangle around the path, or `None` for an empty
    /// path. The width of a stroke is not part of the result.
    pub fn bounds(&self) -> Option<Rect> {
        self.flattened()
            .into_iter()
            .flatten()
            .map(|point| Rect::from_corners(point, point))
            .reduce(Rect::union)
    }

    /// Returns the shortest distance from `position` to the line of the path.
    pub fn distance_to(&self, position: Point) -> f32 {
        self.flattened()
            .iter()
            .flat_map(|contour| contour.windows(2))
            .map(|pair| distance_to_line(position, pair[0], pair[1]))
            .fold(f32::INFINITY, f32::min)
    }

    /// Returns whether `position` is inside the filled path.
    pub fn encloses(&self, position: Point) -> bool {
        let winding: i32 = self
            .flattened()
            .iter()
            .flat_map(|contour| contour.windows(2))
            .map(|pair| crossing(position, pair[0], pair[1]))
            .sum();
        winding != 0
    }
}

/// Returns a point on a quadratic Bézier curve.
pub(crate) fn quadratic(from: Point, control: Point, to: Point, share: f32) -> Point {
    from.lerp(control, share)
        .lerp(control.lerp(to, share), share)
}

fn cubic(from: Point, first: Point, second: Point, to: Point, share: f32) -> Point {
    quadratic(from, first, second, share).lerp(quadratic(first, second, to, share), share)
}

/// Returns the shortest distance from `position` to a straight line.
fn distance_to_line(position: Point, from: Point, to: Point) -> f32 {
    position.distance(nearest_on_line(position, from, to))
}

/// Returns the point on a straight line that is closest to `position`.
pub(crate) fn nearest_on_line(position: Point, from: Point, to: Point) -> Point {
    let line = to - from;
    let length_squared = line.dot(line);
    if length_squared <= f32::EPSILON {
        return from;
    }
    let share = ((position - from).dot(line) / length_squared).clamp(0., 1.);
    from.lerp(to, share)
}

/// Returns 1 or -1 if a horizontal ray to the right of `position` crosses the
/// line, depending on the direction of the line.
fn crossing(position: Point, from: Point, to: Point) -> i32 {
    let is_down = from.y <= position.y && to.y > position.y;
    let is_up = to.y <= position.y && from.y > position.y;
    if !is_down && !is_up {
        return 0;
    }
    let x = from.x + (position.y - from.y) / (to.y - from.y) * (to.x - from.x);
    match x > position.x {
        true if is_down => 1,
        true => -1,
        false => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::rect;

    #[test]
    fn the_bounds_contain_the_whole_ellipse() {
        let area = rect(10., 20., 100., 60.);
        let bounds = Path::ellipse(area).bounds().unwrap();
        for (actual, expected) in [
            (bounds.left(), 10.),
            (bounds.top(), 20.),
            (bounds.right(), 110.),
            (bounds.bottom(), 80.),
        ] {
            assert!((actual - expected).abs() < 0.01, "{bounds:?}");
        }
        assert_eq!(Path::new().bounds(), None);
    }

    #[test]
    fn a_circle_has_the_same_radius_in_every_direction() {
        let circle = Path::circle(Point::ZERO, 100.);
        for contour in circle.flattened() {
            for position in contour {
                assert!((position.length() - 100.).abs() < 0.05, "{position:?}");
            }
        }
    }

    #[test]
    fn the_corners_are_outside_a_rounded_rectangle() {
        let area = rect(0., 0., 100., 100.);
        assert!(Path::rectangle(area, 0.).encloses(point(1., 1.)));
        assert!(!Path::rectangle(area, 20.).encloses(point(1., 1.)));
        assert!(Path::rectangle(area, 20.).encloses(point(50., 50.)));
        // A radius that is too large creates a circle.
        assert!(!Path::rectangle(area, 500.).encloses(point(10., 10.)));
    }

    #[test]
    fn measures_the_distance_to_the_nearest_line() {
        let path = Path::polyline(&[point(0., 0.), point(10., 0.), point(10., 10.)]);
        assert_eq!(path.distance_to(point(5., 3.)), 3.);
        assert_eq!(path.distance_to(point(14., 5.)), 4.);
        assert_eq!(path.distance_to(point(-3., -4.)), 5.);
        assert_eq!(Path::new().distance_to(Point::ZERO), f32::INFINITY);
    }

    #[test]
    fn a_freehand_line_starts_and_ends_at_the_pointer() {
        let points = [point(0., 0.), point(5., 9.), point(12., 3.), point(20., 4.)];
        let contour = &Path::freehand(&points).flattened()[0];
        assert_eq!(contour.first(), points.first());
        assert_eq!(contour.last(), points.last());
        assert!(Path::freehand(&[]).is_empty());
        assert_eq!(Path::freehand(&points[..1]).segments().len(), 2);
    }
}
