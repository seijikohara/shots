//! Points and rectangles in the pixels of an image.
//!
//! The origin is the upper left corner of the image, and the y axis points
//! down.

use std::ops::{Add, AddAssign, Mul, Neg, Sub};

use serde::{Deserialize, Serialize};

/// A position or a distance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// The distance to the left edge.
    pub x: f32,
    /// The distance to the top edge.
    pub y: f32,
}

/// Creates a [`Point`].
pub const fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

impl Point {
    /// The upper left corner of the image.
    pub const ZERO: Self = point(0., 0.);

    /// Returns the distance to the origin.
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// Returns the distance to `other`.
    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }

    /// Returns a vector with the same direction and the length 1, or `None` if
    /// the vector has no direction.
    pub fn normalized(self) -> Option<Self> {
        let length = self.length();
        (length > f32::EPSILON).then(|| self * (1. / length))
    }

    /// Returns the vector after a quarter turn.
    pub const fn perpendicular(self) -> Self {
        point(-self.y, self.x)
    }

    /// Returns the scalar product.
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    /// Returns the point at `share` of the way to `other`.
    pub fn lerp(self, other: Self, share: f32) -> Self {
        self + (other - self) * share
    }

    /// Returns whether both coordinates are finite numbers.
    pub const fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Add for Point {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        point(self.x + other.x, self.y + other.y)
    }
}

impl AddAssign for Point {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Sub for Point {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        point(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for Point {
    type Output = Self;

    fn mul(self, factor: f32) -> Self {
        point(self.x * factor, self.y * factor)
    }
}

impl Neg for Point {
    type Output = Self;

    fn neg(self) -> Self {
        point(-self.x, -self.y)
    }
}

/// A width and a height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Size {
    /// The horizontal extent.
    pub width: f32,
    /// The vertical extent.
    pub height: f32,
}

/// Creates a [`Size`].
pub const fn size(width: f32, height: f32) -> Size {
    Size { width, height }
}

/// An area with sides that are parallel to the axes.
///
/// The width and the height are never negative if the rectangle comes from
/// [`Rect::from_corners`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    /// The upper left corner.
    pub origin: Point,
    /// The extent to the right and down.
    pub size: Size,
}

/// Creates a [`Rect`] from the position of its upper left corner and its size.
pub const fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        origin: point(x, y),
        size: size(width, height),
    }
}

impl Rect {
    /// Creates the rectangle between two opposite corners in any order.
    pub fn from_corners(a: Point, b: Point) -> Self {
        let (left, top) = (a.x.min(b.x), a.y.min(b.y));
        rect(left, top, a.x.max(b.x) - left, a.y.max(b.y) - top)
    }

    /// Creates a rectangle around `center`.
    pub fn centered(center: Point, size: Size) -> Self {
        rect(
            center.x - size.width / 2.,
            center.y - size.height / 2.,
            size.width,
            size.height,
        )
    }

    /// Returns the x coordinate of the left edge.
    pub const fn left(self) -> f32 {
        self.origin.x
    }

    /// Returns the y coordinate of the top edge.
    pub const fn top(self) -> f32 {
        self.origin.y
    }

    /// Returns the x coordinate of the right edge.
    pub const fn right(self) -> f32 {
        self.origin.x + self.size.width
    }

    /// Returns the y coordinate of the bottom edge.
    pub const fn bottom(self) -> f32 {
        self.origin.y + self.size.height
    }

    /// Returns the point in the middle.
    pub const fn center(self) -> Point {
        point(
            self.origin.x + self.size.width / 2.,
            self.origin.y + self.size.height / 2.,
        )
    }

    /// Returns the lower right corner.
    pub const fn corner(self) -> Point {
        point(self.right(), self.bottom())
    }

    /// Returns whether the rectangle covers no area.
    pub fn is_empty(self) -> bool {
        self.size.width <= 0. || self.size.height <= 0.
    }

    /// Returns whether `point` is inside or on the edge.
    pub fn contains(self, point: Point) -> bool {
        (self.left()..=self.right()).contains(&point.x)
            && (self.top()..=self.bottom()).contains(&point.y)
    }

    /// Returns whether the two rectangles share an area.
    pub fn intersects(self, other: Self) -> bool {
        self.left() < other.right()
            && other.left() < self.right()
            && self.top() < other.bottom()
            && other.top() < self.bottom()
    }

    /// Returns the common area. The result is empty if there is none.
    pub fn intersection(self, other: Self) -> Self {
        let left = self.left().max(other.left());
        let top = self.top().max(other.top());
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        rect(left, top, (right - left).max(0.), (bottom - top).max(0.))
    }

    /// Returns the smallest rectangle that contains both.
    pub fn union(self, other: Self) -> Self {
        Self::from_corners(
            point(self.left().min(other.left()), self.top().min(other.top())),
            point(
                self.right().max(other.right()),
                self.bottom().max(other.bottom()),
            ),
        )
    }

    /// Moves every edge away from the center by `distance`. A negative distance
    /// shrinks the rectangle.
    pub fn expanded(self, distance: f32) -> Self {
        rect(
            self.left() - distance,
            self.top() - distance,
            (self.size.width + 2. * distance).max(0.),
            (self.size.height + 2. * distance).max(0.),
        )
    }

    /// Moves the rectangle.
    pub fn translated(self, offset: Point) -> Self {
        Self {
            origin: self.origin + offset,
            ..self
        }
    }

    /// Moves every edge to the nearest whole pixel.
    pub fn rounded(self) -> Self {
        Self::from_corners(
            point(self.left().round(), self.top().round()),
            point(self.right().round(), self.bottom().round()),
        )
    }

    /// Moves the rectangle into `bounds` and shrinks it if it is too large.
    pub fn fitted(self, bounds: Self) -> Self {
        let width = self.size.width.min(bounds.size.width);
        let height = self.size.height.min(bounds.size.height);
        rect(
            self.left().clamp(bounds.left(), bounds.right() - width),
            self.top().clamp(bounds.top(), bounds.bottom() - height),
            width,
            height,
        )
    }

    /// Returns whether all four numbers are finite.
    pub const fn is_finite(self) -> bool {
        self.origin.is_finite() && self.size.width.is_finite() && self.size.height.is_finite()
    }
}

/// Returns `to` moved so that the line from `from` has an angle that is a
/// multiple of 45 degrees.
pub fn snap_to_45_degrees(from: Point, to: Point) -> Point {
    let offset = to - from;
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (offset.y.atan2(offset.x) / step).round() * step;
    let direction = point(angle.cos(), angle.sin());
    from + direction * offset.dot(direction)
}

/// Returns `to` moved so that `from` and the result are the corners of a square.
pub fn snap_to_square(from: Point, to: Point) -> Point {
    let offset = to - from;
    let side = offset.x.abs().max(offset.y.abs());
    from + point(side.copysign(offset.x), side.copysign(offset.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_can_have_any_order() {
        let expected = rect(1., 2., 3., 4.);
        for (a, b) in [
            (point(1., 2.), point(4., 6.)),
            (point(4., 6.), point(1., 2.)),
            (point(4., 2.), point(1., 6.)),
        ] {
            assert_eq!(Rect::from_corners(a, b), expected);
        }
    }

    #[test]
    fn rectangles_without_a_common_area_have_an_empty_intersection() {
        let a = rect(0., 0., 10., 10.);
        assert!(a.intersection(rect(20., 20., 5., 5.)).is_empty());
        assert!(!a.intersects(rect(10., 0., 5., 5.)), "they only touch");
        assert_eq!(a.intersection(rect(5., 6., 10., 10.)), rect(5., 6., 5., 4.));
    }

    #[test]
    fn a_fitted_rectangle_stays_inside() {
        let bounds = rect(0., 0., 100., 50.);
        assert_eq!(
            rect(90., -10., 20., 20.).fitted(bounds),
            rect(80., 0., 20., 20.)
        );
        assert_eq!(rect(5., 5., 200., 200.).fitted(bounds), bounds);
    }

    #[test]
    fn lines_snap_to_the_nearest_diagonal() {
        let snapped = snap_to_45_degrees(Point::ZERO, point(10., 9.));
        assert!((snapped.x - snapped.y).abs() < 1e-4, "{snapped:?}");
        let level = snap_to_45_degrees(point(5., 5.), point(25., 6.));
        assert!((level.y - 5.).abs() < 1e-4, "{level:?}");
    }

    #[test]
    fn squares_follow_the_direction_of_the_pointer() {
        assert_eq!(
            snap_to_square(Point::ZERO, point(-10., 4.)),
            point(-10., 10.)
        );
    }
}
