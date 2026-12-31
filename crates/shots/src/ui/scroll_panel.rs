//! The panel that ends a capture while the user scrolls.

use gpui_kit::{
    App, Bounds, Context, DisplayId, Pixels, Point, Render, Size, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    component::{
        Sizable as _,
        button::{Button, ButtonVariants as _},
    },
    div, point,
    prelude::*,
    px, size,
};
use shots_document::Unclear;
use shots_macos::NativeWindow;

use crate::{
    capture,
    scroll::Status,
    theme::{BODY, tabular_digits},
    ui::components::floating,
    windows,
};

/// The size of the window with the space for the shadow of the panel.
pub const SIZE: Size<Pixels> = size(px(400.), px(68.));
/// The distance to the area.
const MARGIN: Pixels = px(8.);
/// The height of the largest menu bar. A panel must not cover it.
const MENU_BAR: Pixels = px(38.);

/// The state of a capture while the user scrolls.
///
/// The app draws the panel, because the notifications of the library appear only
/// inside a window of the app.
pub struct ScrollPanel {
    status: Status,
}

impl ScrollPanel {
    pub fn new(status: Status) -> Self {
        Self { status }
    }

    pub fn set_status(&mut self, status: Status, cx: &mut Context<Self>) {
        self.status = status;
        cx.notify();
    }

    /// Returns what the user must do.
    fn text(&self) -> String {
        match self.status.unclear {
            None => format!("Scroll slowly. Height: {} px", self.status.height),
            Some(Unclear::NoOverlap) => "Position lost. Scroll back slowly".to_owned(),
            // After a return, the same content causes the same problem again.
            Some(Unclear::Repetition | Unclear::Empty) => {
                "Position lost. Select a larger area".to_owned()
            }
        }
    }
}

/// Opens the panel near `area`, in points of the display.
pub async fn open(
    area: Bounds<Pixels>,
    display_id: Option<DisplayId>,
    cx: &mut gpui_kit::AsyncApp,
) -> gpui_kit::Result<WindowHandle<ScrollPanel>> {
    let window = cx.update(|cx: &mut App| {
        let origin = origin(area, windows::display_size(display_id, cx));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, SIZE))),
            titlebar: None,
            kind: WindowKind::PopUp,
            display_id,
            is_movable: false,
            show: false,
            focus: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..WindowOptions::default()
        };
        cx.open_window(options, |_, cx| {
            cx.new(|_| ScrollPanel::new(Status::default()))
        })
    });
    let window = window.await?;
    let native = window.update(cx, |_, window, _| NativeWindow::new(window))?;
    if let Some(native) = native {
        native.float_above_windows();
    }
    Ok(window)
}

/// Returns the position of the panel. The panel is outside the area if the
/// display has enough space.
fn origin(area: Bounds<Pixels>, display: Size<Pixels>) -> Point<Pixels> {
    let center = |start: Pixels, length: Pixels, own: Pixels, limit: Pixels| {
        (start + (length - own) / 2.).clamp(px(0.), (limit - own).max(px(0.)))
    };
    let x = center(area.left(), area.size.width, SIZE.width, display.width);
    let y = center(area.top(), area.size.height, SIZE.height, display.height);
    let below = point(x, area.bottom() + MARGIN);
    let above = point(x, area.top() - MARGIN - SIZE.height);
    let right = point(area.right() + MARGIN, y);
    let left = point(area.left() - MARGIN - SIZE.width, y);
    let display = Bounds::new(
        point(px(0.), MENU_BAR),
        size(display.width, display.height - MENU_BAR),
    );
    [below, above, right, left]
        .into_iter()
        .find(|&origin| Bounds::new(origin, SIZE).is_contained_within(&display))
        // The pictures do not contain the windows of this app.
        .unwrap_or(point(x, display.bottom() - SIZE.height - MARGIN))
}

impl Render for ScrollPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = self.text();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(BODY)
            .child(
                floating(cx)
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_4()
                    .pr_2()
                    .py_2()
                    .child(
                        div()
                            .id("scroll-status")
                            .role(gpui_kit::Role::Status)
                            .aria_label(text.clone())
                            .mr_2()
                            .font_features(tabular_digits())
                            .child(text),
                    )
                    .child(
                        div().debug_selector(|| "scroll-cancel".to_owned()).child(
                            Button::new("cancel")
                                .label("Cancel")
                                .outline()
                                .small()
                                .on_click(|_, window, cx| {
                                    window.remove_window();
                                    cx.defer(capture::cancel);
                                }),
                        ),
                    )
                    .child(
                        div().debug_selector(|| "scroll-done".to_owned()).child(
                            Button::new("done")
                                .label("Done")
                                .primary()
                                .small()
                                .on_click(|_, _, cx| capture::finish_scroll(cx)),
                        ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_explains_how_to_continue() {
        let text = |unclear| {
            let height = 1_200;
            ScrollPanel::new(Status { height, unclear }).text()
        };
        assert_eq!(text(None), "Scroll slowly. Height: 1200 px");
        let back = "Position lost. Scroll back slowly";
        assert_eq!(text(Some(Unclear::NoOverlap)), back);
        let area = "Position lost. Select a larger area";
        assert_eq!(text(Some(Unclear::Empty)), area);
        assert_eq!(text(Some(Unclear::Repetition)), area);
    }

    #[test]
    fn the_panel_is_outside_the_area_if_possible() {
        let display = size(px(1_440.), px(900.));
        let bounds = |x: f32, y: f32, width: f32, height: f32| {
            Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
        };
        for area in [
            bounds(200., 100., 800., 500.),
            bounds(200., 200., 800., 700.),
            bounds(0., 0., 900., 900.),
            bounds(600., 0., 840., 900.),
            bounds(0., 300., 20., 20.),
        ] {
            let panel = Bounds::new(origin(area, display), SIZE);
            assert!(!panel.intersects(&area), "{panel:?}");
            assert!(panel.top() >= MENU_BAR && panel.bottom() <= display.height);
            assert!(panel.left() >= px(0.) && panel.right() <= display.width);
        }
        let panel = Bounds::new(origin(bounds(0., 0., 1_440., 900.), display), SIZE);
        assert!(panel.bottom() <= display.height);
    }
}
