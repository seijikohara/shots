//! A small window with an image that stays above all other windows.

use gpui::{
    App, Bounds, Context, DisplayId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Render, ScrollEvent, Size, Window, WindowBounds, WindowKind, WindowOptions, canvas,
    div, point, prelude::*, px, size,
};
use shots_document::Pixels as _;
use shots_macos::NativeWindow;

use crate::{
    assets::Icon,
    output::{Job, OutputError},
    painter::{paint_image, release},
    picture::{Picture, Thumbnail},
    theme::ActiveTheme as _,
    ui::components::{Button, floating, tooltip},
    windows,
};

/// The largest part of the display that a new window covers.
const MAX_DISPLAY_PART: f32 = 0.6;
/// The shortest side of the window.
const MIN_SIDE: Pixels = px(48.);
/// The change of the size for one point of a scroll gesture.
const SCROLL_ZOOM: f32 = 0.004;
const WHEEL_LINE: Pixels = px(20.);

struct Pin {
    picture: Picture,
    thumbnail: Thumbnail,
    focus: FocusHandle,
}

/// Combines the image and the annotations. The result contains no redacted
/// pixels.
pub fn render_pin(job: &Job) -> Result<Picture, OutputError> {
    let (bitmap, scale) = job.render()?;
    Ok(Picture::new(bitmap, scale))
}

/// Opens a window with `picture` in the center of a display.
pub fn open(picture: Picture, display_id: Option<DisplayId>, cx: &mut App) {
    let display = windows::display_size(display_id, cx);
    let content = first_size(&picture, display);
    let origin = point(
        (display.width - content.width) / 2.,
        (display.height - content.height) / 2.,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, content))),
        titlebar: None,
        kind: WindowKind::PopUp,
        display_id,
        show: false,
        focus: false,
        ..WindowOptions::default()
    };
    let window = cx.open_window(options, |window, cx| {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            Pin {
                picture,
                thumbnail: Thumbnail::default(),
                focus,
            }
        })
    });
    cx.spawn(async move |cx| {
        let native = match window.await {
            Ok(window) => window.update(cx, |_, window, _| NativeWindow::new(window)),
            Err(error) => {
                log::error!("Cannot pin the image: {error}");
                return;
            }
        };
        if let Ok(Some(native)) = native {
            native.float_above_windows();
        }
    })
    .detach();
}

/// Returns the original size, or a smaller size that fits the display.
fn first_size(picture: &Picture, display: Size<Pixels>) -> Size<Pixels> {
    let width = px(picture.width() as f32 / picture.scale());
    let height = px(picture.height() as f32 / picture.scale());
    let factor = (display.width * MAX_DISPLAY_PART / width)
        .min(display.height * MAX_DISPLAY_PART / height)
        .min(1.);
    scaled(size(width, height), factor)
}

/// Changes a size without a change of the aspect ratio.
fn scaled(content: Size<Pixels>, factor: f32) -> Size<Pixels> {
    let shorter = content.width.min(content.height);
    let factor = factor.max((MIN_SIDE / shorter).min(1.));
    size(content.width * factor, content.height * factor)
}

impl Pin {
    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        if event.click_count == 2 {
            window.remove_window();
        } else {
            window.start_window_move();
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let distance = event.delta.pixel_delta(WHEEL_LINE).y.as_f32();
        let maximum = display_limit(window, cx);
        let current = window.viewport_size();
        let factor = (distance * SCROLL_ZOOM)
            .exp()
            .min(maximum.width / current.width)
            .min(maximum.height / current.height);
        window.resize(scaled(current, factor));
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, _: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.remove_window();
        }
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window) {
        let width = self.picture.width() as f32;
        let density = bounds.size.width.as_f32() * window.scale_factor() / width;
        let (image, old) = self.thumbnail.image(&self.picture, density);
        if let Some(old) = old {
            release(old, window);
        }
        paint_image(image, bounds, bounds, window);
    }
}

fn display_limit(window: &Window, cx: &App) -> Size<Pixels> {
    windows::display_size(window.display(cx).map(|display| display.id()), cx)
}

impl Render for Pin {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pin = cx.entity();
        div()
            .id("pin")
            .group("pin")
            .role(gpui::Role::Image)
            .aria_label("Pinned screenshot")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        pin.update(cx, |pin, _| pin.paint(bounds, window));
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_1p5()
                    .right_1p5()
                    .invisible()
                    .group_hover("pin", |style| style.visible())
                    .child(
                        floating(cx.theme()).child(
                            Button::icon_only("close", "Close", Icon::Close)
                                .on_click(|_, window, _| window.remove_window()),
                        ),
                    ),
            )
            .tooltip(tooltip(
                "Drag to move. Scroll to resize. Double-click to close.",
            ))
    }
}

#[cfg(test)]
mod tests {
    use shots_document::Bitmap;

    use super::*;

    #[test]
    fn a_pinned_image_fits_the_display() {
        let display = size(px(1_000.), px(800.));
        let picture = |width, height| Picture::new(Bitmap::filled(width, height, [0; 4]), 2.);
        let small = first_size(&picture(400, 300), display);
        assert_eq!(small, size(px(200.), px(150.)));
        let large = first_size(&picture(4_000, 1_000), display);
        assert_eq!(large, size(px(600.), px(150.)));
    }

    #[test]
    fn a_pinned_image_stays_visible() {
        let content = size(px(200.), px(100.));
        assert_eq!(scaled(content, 0.01), size(px(96.), px(48.)));
        assert_eq!(scaled(content, 2.), size(px(400.), px(200.)));
        // A small image does not grow.
        let tiny = size(px(20.), px(10.));
        assert_eq!(scaled(tiny, 1.), tiny);
    }
}
