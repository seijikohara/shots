//! Draws the screenshot, the annotations, and the guides.
//!
//! The library has no component for an image with annotations, so the app paints
//! them.

use gpui_kit::{
    Bounds, ContentMask, Context, ElementInputHandler, IntoElement, PinchEvent, Pixels,
    ScrollEvent, Window, canvas, fill, point, prelude::*, px, size,
};
use shots_document::{Handle, Pixels as _, Rect, Shape, State, TextShaper as _};

use super::{Editor, Gesture};
use crate::{
    painter::{View, paint_image, release},
    theme::guide,
    ui::marks::{paint_crop_marks, paint_frame, paint_handle, paint_shade},
};

/// The distance between the pointer and the center of a handle that the pointer
/// still reaches, in points of the window.
pub const HANDLE_REACH: f32 = 9.;
/// The space around an image that fits into the window.
const MARGIN: f32 = 28.;
/// The smallest and the largest number of points for each pixel.
const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 0.05..=32.;
/// The factor of one step with the keyboard or a button.
const ZOOM_STEP: f32 = 1.25;
/// The factor of one line of a mouse wheel with the command key.
const WHEEL_ZOOM: f32 = 0.01;
/// The height of a line of a mouse wheel.
const WHEEL_LINE: Pixels = px(20.);

impl Editor {
    /// Returns the visible area: the image with the backdrop, or the whole
    /// image while the user selects a crop.
    fn stage(&self) -> Rect {
        if self.crop.is_some() {
            self.picture.area()
        } else {
            self.document.canvas()
        }
    }

    /// Returns the current number of points for each pixel.
    pub(super) fn zoom(&self) -> f32 {
        self.zoom.unwrap_or_else(|| {
            let stage = self.stage().size;
            let fit = |available: Pixels, length: f32| {
                (available.as_f32() - 2. * MARGIN).max(1.) / length.max(1.)
            };
            fit(self.viewport.size.width, stage.width)
                .min(fit(self.viewport.size.height, stage.height))
                // A small image keeps its original size.
                .min(1. / self.picture.scale())
                .clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end())
        })
    }

    /// Returns the current zoom, where 1 is the original size on the display.
    pub(super) fn relative_zoom(&self) -> f32 {
        self.zoom() * self.picture.scale()
    }

    pub(super) fn view(&self, window: &Window) -> View {
        let zoom = self.zoom();
        let stage = self.stage();
        let center = self.viewport.center() + self.pan;
        let corner = center - point(px(stage.center().x * zoom), px(stage.center().y * zoom));
        // The pixels of the image and of the display have the same borders, so
        // text stays sharp.
        let density = window.scale_factor();
        let snap = |value: Pixels| px((value.as_f32() * density).round() / density);
        View {
            origin: point(snap(corner.x), snap(corner.y)),
            zoom,
        }
    }

    /// Changes the zoom. The image does not move below `anchor`.
    fn zoom_by(
        &mut self,
        factor: f32,
        anchor: gpui_kit::Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.view(window);
        let position = before.to_image(anchor);
        let zoom = (before.zoom * factor).clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end());
        self.zoom = Some(zoom);
        let moved = self.view(window).to_window(position);
        self.pan = self.pan + anchor - moved;
        self.limit_pan();
        cx.notify();
    }

    pub(super) fn zoom_in(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.zoom_by(ZOOM_STEP, self.viewport.center(), window, cx);
    }

    pub(super) fn zoom_out(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.zoom_by(1. / ZOOM_STEP, self.viewport.center(), window, cx);
    }

    pub(super) fn zoom_to_fit(&mut self, cx: &mut Context<Self>) {
        self.zoom = None;
        self.pan = gpui_kit::Point::default();
        cx.notify();
    }

    pub(super) fn show_actual_size(&mut self, cx: &mut Context<Self>) {
        self.zoom = Some(1. / self.picture.scale());
        self.pan = gpui_kit::Point::default();
        cx.notify();
    }

    /// Keeps a part of the image in the window. An axis on which the whole
    /// image is visible does not move.
    fn limit_pan(&mut self) {
        let zoom = self.zoom();
        let stage = self.stage().size;
        let limit = |available: Pixels, length: f32| {
            let hidden = px(length * zoom + 2. * MARGIN) - available;
            (hidden / 2.).max(px(0.))
        };
        let x = limit(self.viewport.size.width, stage.width);
        let y = limit(self.viewport.size.height, stage.height);
        self.pan = point(self.pan.x.clamp(-x, x), self.pan.y.clamp(-y, y));
    }

    pub(super) fn on_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = event.delta.pixel_delta(WHEEL_LINE);
        if event.modifiers.platform {
            let factor = (delta.y.as_f32() * WHEEL_ZOOM).exp();
            self.zoom_by(factor, event.position, window, cx);
        } else {
            self.pan += delta;
            self.limit_pan();
            cx.notify();
        }
    }

    pub(super) fn on_pinch(
        &mut self,
        event: &PinchEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.zoom_by(1. + event.delta, event.position, window, cx);
    }

    /// Creates the element that draws the image.
    pub(super) fn canvas(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (editor, painted_editor) = (cx.entity(), cx.entity());
        canvas(
            move |bounds, window, cx| {
                editor.update(cx, |editor, _| {
                    editor.viewport = bounds;
                    editor.limit_pan();
                    editor.view(window)
                })
            },
            move |bounds, view, window, cx| {
                let handler = ElementInputHandler::new(bounds, painted_editor.clone());
                painted_editor.update(cx, |editor, cx| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        editor.paint(view, window);
                    });
                    editor
                        .focus
                        .clone()
                        .is_focused(window)
                        .then_some(cx.entity_id())
                });
                let editor = painted_editor.read(cx);
                if editor.text.is_some() {
                    let focus = editor.focus.clone();
                    window.handle_input(&focus, handler, cx);
                }
            },
        )
        .absolute()
        .size_full()
    }

    fn paint(&mut self, view: View, window: &mut Window) {
        let stage = view.area(self.stage());
        window.with_content_mask(Some(ContentMask { bounds: stage }), |window| {
            self.paint_document(view, window);
        });
        if self.crop.is_some() {
            self.paint_crop(view, window);
        } else {
            self.paint_selection(view, window);
        }
        self.paint_text_cursor(view, window);
        self.painter.finish_frame(window);
    }

    fn paint_document(&mut self, view: View, window: &mut Window) {
        let document_state = self.document.state();
        let whole_image;
        let state = if self.crop.is_some() {
            whole_image = State {
                crop: None,
                backdrop: None,
                ..document_state.clone()
            };
            &whole_image
        } else {
            document_state
        };
        let visible = state.visible_area(self.picture.size());
        let composition = self.composer.compose(state, &self.picture, &self.shaper);
        self.painter.paint(&composition.below, view, window);

        let density = view.zoom * window.scale_factor();
        let (image, old) = self.thumbnail.image(&self.picture, density);
        if let Some(old) = old {
            release(old, window);
        }
        let (clip, area) = (view.area(visible), view.area(self.picture.area()));
        paint_image(image, clip, area, window);

        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            self.painter.paint(&composition.covers, view, window);
        });
        self.painter.paint(&composition.above, view, window);
    }

    fn paint_selection(&self, view: View, window: &mut Window) {
        for annotation in self.selected_annotations() {
            let has_frame = !matches!(annotation.shape, Shape::Arrow { .. } | Shape::Line { .. });
            let bounds = self.bounds_of(&annotation);
            if has_frame {
                paint_frame(view.area(bounds), guide(), window);
            }
            if self.selection.len() == 1 {
                for (_, center) in annotation.handles(bounds) {
                    paint_handle(view.to_window(center), window);
                }
            }
        }
        if let Some(Gesture::Marquee { start, current }) = self.gesture {
            let area = view.area(Rect::from_corners(start, current));
            window.paint_quad(fill(area, guide().opacity(0.15)));
            paint_frame(area, guide(), window);
        }
    }

    fn paint_crop(&self, view: View, window: &mut Window) {
        let Some(crop) = self.crop else {
            return;
        };
        let area = view.area(crop);
        let image = view.area(self.picture.area());
        paint_shade(image, Some(area), gpui_kit::black().opacity(0.55), window);
        paint_frame(area, guide(), window);
        paint_crop_marks(area, window);
        for handle in Handle::BOX {
            paint_handle(view.to_window(handle.position(crop)), window);
        }
    }

    fn paint_text_cursor(&self, view: View, window: &mut Window) {
        /// The width of the insertion point.
        const CARET_WIDTH: Pixels = px(2.);

        let Some((id, edit)) = &self.text else {
            return;
        };
        let Some(annotation) = self.document.annotation(*id) else {
            return;
        };
        let Shape::Text { origin, text } = &annotation.shape else {
            return;
        };
        let layout = self.shaper.shape(text, annotation.style.font_size());
        paint_frame(
            view.area(self.bounds_of(annotation)).dilate(px(3.)),
            guide().opacity(0.6),
            window,
        );
        for area in layout.selection(edit.selection()) {
            let area = view.area(area.translated(*origin));
            window.paint_quad(fill(area, guide().opacity(0.35)));
        }
        for area in edit
            .marked()
            .map(|range| layout.selection(range))
            .unwrap_or_default()
        {
            let area = view.area(area.translated(*origin));
            let underline = Bounds::new(area.bottom_left(), size(area.size.width, px(1.5)));
            window.paint_quad(fill(underline, guide()));
        }
        let caret = view.area(layout.caret(edit.head()).translated(*origin));
        let caret = Bounds::new(caret.origin, size(CARET_WIDTH, caret.size.height));
        window.paint_quad(fill(caret, guide()));
    }
}
