//! Guides on top of a screenshot. They are never part of an exported image.

use gpui_kit::{Bounds, Hsla, Pixels, Point, Window, fill, point, px, size};

use crate::theme::guide;

/// The distance between a corner and its marks.
const GAP: Pixels = px(4.);
/// The length of a mark.
const LENGTH: Pixels = px(14.);
const THICKNESS: Pixels = px(1.);

/// Draws marks outside the corners of an area, like the marks where a print
/// shop cuts the paper. A dark edge makes them visible on every image.
pub fn paint_crop_marks(area: Bounds<Pixels>, window: &mut Window) {
    let edge = gpui_kit::black().opacity(0.45);
    for (color, extra) in [(edge, px(1.)), (gpui_kit::white(), px(0.))] {
        for (x, outward_x) in [(area.left(), -1.), (area.right(), 1.)] {
            for (y, outward_y) in [(area.top(), -1.), (area.bottom(), 1.)] {
                let horizontal = line(point(x + GAP * outward_x, y), LENGTH * outward_x, px(0.));
                let vertical = line(point(x, y + GAP * outward_y), px(0.), LENGTH * outward_y);
                for mark in [horizontal, vertical] {
                    window.paint_quad(fill(mark.dilate(extra), color));
                }
            }
        }
    }
}

/// Returns a thin rectangle from `start` in one direction.
fn line(start: Point<Pixels>, width: Pixels, height: Pixels) -> Bounds<Pixels> {
    let half = THICKNESS / 2.;
    let end = start + point(width, height);
    Bounds::from_corners(
        point(start.x.min(end.x), start.y.min(end.y)) - point(half, half),
        point(start.x.max(end.x), start.y.max(end.y)) + point(half, half),
    )
}

/// Draws the border of an area.
pub fn paint_frame(area: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    window.paint_quad(gpui_kit::outline(area, color, gpui_kit::BorderStyle::Solid));
}

/// Draws the point that changes the size of a shape.
pub fn paint_handle(center: Point<Pixels>, window: &mut Window) {
    const RADIUS: Pixels = px(4.5);
    let area = Bounds::new(
        center - point(RADIUS, RADIUS),
        size(RADIUS * 2., RADIUS * 2.),
    );
    window.paint_quad(gpui_kit::quad(
        area,
        RADIUS,
        gpui_kit::white(),
        px(1.5),
        guide(),
        gpui_kit::BorderStyle::Solid,
    ));
}

/// Makes everything between `outer` and `inner` dark.
pub fn paint_shade(
    outer: Bounds<Pixels>,
    inner: Option<Bounds<Pixels>>,
    color: Hsla,
    window: &mut Window,
) {
    let Some(inner) = inner.map(|inner| inner.intersect(&outer)) else {
        window.paint_quad(fill(outer, color));
        return;
    };
    let strips = [
        (outer.origin, point(outer.right(), inner.top())),
        (point(outer.left(), inner.bottom()), outer.bottom_right()),
        (
            point(outer.left(), inner.top()),
            point(inner.left(), inner.bottom()),
        ),
        (
            point(inner.right(), inner.top()),
            point(outer.right(), inner.bottom()),
        ),
    ];
    for (start, end) in strips {
        window.paint_quad(fill(Bounds::from_corners(start, end), color));
    }
}
