//! The windows on which the user selects a part of the screen.
//!
//! Every display gets a window with its frozen picture, so the content of the
//! screen does not change during the selection.

use gpui_kit::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Entity, FocusHandle, KeyDownEvent,
    KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, Text,
    Window, WindowBounds, WindowHandle, WindowKind, WindowOptions, canvas, div, fill, point,
    prelude::*, px, size, text,
};
use shots_document::{Color, Pixels as _, Point, Rect, snap_to_square};
use shots_macos::{NativeWindow, Screen, pointer_position};

use crate::{
    capture,
    painter::{View, hsla, paint_image},
    picture::Picture,
    theme::{BODY, CAPTION, guide, tabular_digits},
    ui::{
        components::floating,
        marks::{paint_crop_marks, paint_frame, paint_shade},
        toast,
    },
    windows,
};

/// A smaller drag is a click. The unit is one point of the display.
const MIN_DRAG: f32 = 4.;
/// The number of pixels in one row of the loupe. An odd number has a center.
const LOUPE_PIXELS: i32 = 17;
/// The size of one pixel in the loupe.
const LOUPE_CELL: Pixels = px(8.);
/// The distance between the pointer and the loupe.
const LOUPE_DISTANCE: Pixels = px(22.);
/// The space for the texts below the loupe.
const LOUPE_CAPTION_HEIGHT: Pixels = px(52.);
/// The distance between the hint and the lower edge of the display.
const HINT_MARGIN: Pixels = px(72.);
/// The hint disappears when the pointer or the loupe comes near.
const HINT_CLEARANCE: Pixels = px(330.);

/// What the app does with the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The app takes a screenshot.
    Image,
    /// The app copies the text.
    Text,
    /// The app takes pictures while the user scrolls.
    Scroll,
}

/// The part of a display that the user selected. Areas are in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Area(Rect),
    Window { id: u32, area: Rect },
    Display,
}

/// The frozen picture of a display.
struct Frozen {
    display: u32,
    picture: Picture,
    /// The windows from front to back with their areas in pixels.
    windows: Vec<(u32, Rect)>,
}

impl From<Screen> for Frozen {
    fn from(screen: Screen) -> Self {
        let scale = screen.capture.scale;
        let origin = screen.display.frame.origin;
        let picture = Picture::from(screen.capture);
        let windows = screen
            .windows
            .into_iter()
            .map(|window| {
                let area = window
                    .frame
                    .translated(shots_document::point(-origin.x, -origin.y));
                let area = scaled(area, scale).intersection(picture.area());
                (window.id, area.rounded())
            })
            .filter(|(_, area)| area.size.width >= 1. && area.size.height >= 1.)
            .collect();
        Self {
            display: screen.display.id,
            picture,
            windows,
        }
    }
}

fn scaled(area: Rect, scale: f32) -> Rect {
    let corner = |position: Point| shots_document::point(position.x * scale, position.y * scale);
    let end = shots_document::point(area.right(), area.bottom());
    Rect::from_corners(corner(area.origin), corner(end))
}

/// The start and the end of a drag in pixels of one display.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    start: Point,
    end: Point,
}

/// The selection that all windows share.
pub struct Selection {
    purpose: Purpose,
    screens: Vec<Frozen>,
    /// The index of the display with the pointer, and the position in pixels.
    pointer: Option<(usize, Point)>,
    drag: Option<Drag>,
    /// The Space key moves the area instead of its corner.
    is_moving: bool,
    windows: Vec<WindowHandle<Overlay>>,
}

impl Selection {
    fn new(purpose: Purpose, screens: Vec<Screen>, pointer: Option<Point>) -> Self {
        let pointer = pointer.and_then(|pointer| {
            let index = screens
                .iter()
                .position(|screen| screen.display.frame.contains(pointer))?;
            let screen = &screens[index];
            let (origin, scale) = (screen.display.frame.origin, screen.capture.scale);
            let position = pointer - origin;
            let position = shots_document::point(position.x * scale, position.y * scale);
            Some((index, position))
        });
        Self {
            purpose,
            screens: screens.into_iter().map(Frozen::from).collect(),
            pointer,
            drag: None,
            is_moving: false,
            windows: Vec::new(),
        }
    }

    fn picture(&self, index: usize) -> &Picture {
        &self.screens[index].picture
    }

    fn press(&mut self, index: usize, position: Point) {
        self.pointer = Some((index, position));
        self.drag = Some(Drag {
            start: position,
            end: position,
        });
    }

    fn move_pointer(&mut self, index: usize, position: Point, is_square: bool) {
        let limits = self.picture(index).area();
        // During a drag, macOS also reports positions outside the display.
        let position = shots_document::point(
            position.x.clamp(limits.left(), limits.right()),
            position.y.clamp(limits.top(), limits.bottom()),
        );
        let previous = self.pointer.replace((index, position));
        let Some(drag) = &mut self.drag else {
            return;
        };
        if self.is_moving {
            let offset = previous.map_or(Point::default(), |(_, previous)| position - previous);
            let area = Rect::from_corners(drag.start, drag.end);
            let moved = area.translated(offset).fitted(limits);
            let offset = moved.origin - area.origin;
            *drag = Drag {
                start: drag.start + offset,
                end: drag.end + offset,
            };
        } else if is_square {
            drag.end = snap_to_square(drag.start, position);
        } else {
            drag.end = position;
        }
    }

    /// Returns the area of the current drag, or `None` during a click.
    fn area(&self) -> Option<Rect> {
        let (index, _) = self.pointer?;
        let drag = self.drag?;
        let picture = self.picture(index);
        let area = Rect::from_corners(drag.start, drag.end);
        let minimum = MIN_DRAG * picture.scale();
        let is_drag = area.size.width >= minimum || area.size.height >= minimum;
        let area = area.rounded().intersection(picture.area());
        (is_drag && area.size.width >= 1. && area.size.height >= 1.).then_some(area)
    }

    /// Returns the part of the display that a click or a release selects.
    fn target(&self) -> Option<Target> {
        let (index, position) = self.pointer?;
        if let Some(area) = self.area() {
            return Some(Target::Area(area));
        }
        let window = self.screens[index]
            .windows
            .iter()
            .find(|(_, area)| area.contains(position));
        Some(window.map_or(Target::Display, |&(id, area)| Target::Window { id, area }))
    }

    /// Returns the color below the pointer.
    fn pixel(&self) -> Option<Color> {
        let (index, position) = self.pointer?;
        let (x, y) = (position.x.floor() as i32, position.y.floor() as i32);
        color_at(self.picture(index), x, y)
    }
}

/// Returns the color of a pixel, or `None` outside the picture.
fn color_at(picture: &Picture, x: i32, y: i32) -> Option<Color> {
    let [blue, green, red, _] = picture.pixel(x.try_into().ok()?, y.try_into().ok()?)?;
    Some(Color {
        red,
        green,
        blue,
        alpha: u8::MAX,
    })
}

/// Opens a window on every display. The function `capture::select` or
/// `capture::cancel` receives the result.
pub fn open(screens: Vec<Screen>, purpose: Purpose, cx: &mut App) {
    let sizes: Vec<_> = screens
        .iter()
        .map(|screen| (screen.display.id, screen.display.frame.size))
        .collect();
    let selection = cx.new(|_| Selection::new(purpose, screens, pointer_position()));
    cx.spawn(async move |cx| {
        let mut native_windows = Vec::new();
        for (index, (display, frame)) in sizes.into_iter().enumerate() {
            let selection = selection.clone();
            let window = cx.update(|cx| {
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(frame.width), px(frame.height)),
                    ))),
                    titlebar: None,
                    kind: WindowKind::PopUp,
                    display_id: windows::display(display, cx),
                    is_movable: false,
                    show: false,
                    focus: false,
                    ..WindowOptions::default()
                };
                cx.open_window(options, move |window, cx| {
                    cx.new(|cx| Overlay::new(selection, index, window, cx))
                })
            });
            match window.await {
                Ok(window) => {
                    let native = window.update(cx, |overlay, native, cx| {
                        overlay
                            .selection
                            .update(cx, |selection, _| selection.windows.push(window));
                        NativeWindow::new(native)
                    });
                    native_windows.extend(native.ok().flatten().map(|native| (display, native)));
                }
                Err(error) => log::error!("Cannot cover the display {display}: {error}"),
            }
        }
        let covered = native_windows
            .iter()
            .filter(|(display, window)| window.cover_display(*display))
            .count();
        // The user can disconnect a display after the capture. Without a visible
        // window, nothing could end the selection.
        if covered == 0 {
            cx.update(|cx| fail(&selection, cx));
        }
    })
    .detach();
}

fn fail(selection: &Entity<Selection>, cx: &mut App) {
    close(selection, cx);
    capture::cancel(cx);
    toast::show_error("The selection is not available", cx);
}

/// Closes the windows of all displays and releases the pictures.
fn close(selection: &Entity<Selection>, cx: &mut App) {
    let windows = selection.update(cx, |selection, _| std::mem::take(&mut selection.windows));
    for window in windows {
        // The window that handles the event closes after the handler.
        cx.defer(move |cx| windows::close(window, cx));
    }
}

/// The window on one display.
///
/// The app draws the whole view, because the library has no component for a
/// selection on top of the screen.
pub struct Overlay {
    selection: Entity<Selection>,
    index: usize,
    focus: FocusHandle,
    /// The window showed guides in the last frame.
    was_active: bool,
}

impl Overlay {
    fn new(
        selection: Entity<Selection>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe(&selection, |this, selection, cx| {
            let is_active = this.is_active(selection.read(cx));
            // The other displays do not change, so they need no new frame.
            if is_active || this.was_active {
                cx.notify();
            }
            this.was_active = is_active;
        })
        .detach();
        Self {
            selection,
            index,
            focus,
            was_active: false,
        }
    }

    /// Creates a selection on one display without the other windows.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn on_single_screen(
        screen: Screen,
        purpose: Purpose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selection = cx.new(|_| Selection::new(purpose, vec![screen], None));
        Self::new(selection, 0, window, cx)
    }

    fn is_active(&self, selection: &Selection) -> bool {
        selection
            .pointer
            .is_some_and(|(index, _)| index == self.index)
    }

    fn view(&self, selection: &Selection) -> View {
        View {
            origin: gpui_kit::Point::default(),
            zoom: 1. / selection.picture(self.index).scale(),
        }
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.selection.clone().update(cx, |selection, cx| {
            let position = self.view(selection).to_image(event.position);
            selection.press(self.index, position);
            cx.notify();
        });
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.selection.clone().update(cx, |selection, cx| {
            let position = self.view(selection).to_image(event.position);
            selection.move_pointer(self.index, position, event.modifiers.shift);
            cx.notify();
        });
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let selection = self.selection.read(cx);
        if selection.drag.is_some()
            && let Some(target) = selection.target()
        {
            self.finish(target, cx);
        }
    }

    fn finish(&mut self, target: Target, cx: &mut Context<Self>) {
        let selection = self.selection.read(cx);
        let (index, _) = selection.pointer.unwrap_or_default();
        let purpose = selection.purpose;
        let (display, picture) = {
            let screen = &selection.screens[index];
            (screen.display, screen.picture.clone())
        };
        close(&self.selection, cx);
        cx.defer(move |cx| capture::select(purpose, target, display, picture, cx));
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        close(&self.selection, cx);
        capture::cancel(cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(cx),
            "enter" => self.finish(Target::Display, cx),
            "space" => self.set_moving(true, cx),
            "c" => {
                let Some(color) = self.selection.read(cx).pixel() else {
                    return;
                };
                let text = color.to_string();
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                self.cancel(cx);
                cx.defer(move |cx| toast::show(format!("Copied the color {text}"), cx));
            }
            _ => {}
        }
    }

    fn on_key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "space" {
            self.set_moving(false, cx);
        }
    }

    fn set_moving(&mut self, is_moving: bool, cx: &mut Context<Self>) {
        self.selection
            .update(cx, |selection, _| selection.is_moving = is_moving);
    }

    fn paint(&self, selection: &Selection, bounds: Bounds<Pixels>, window: &mut Window) {
        let picture = selection.picture(self.index);
        paint_image(picture.image().clone(), bounds, bounds, window);
        let view = self.view(selection);
        let shade = gpui_kit::black().opacity(0.4);
        if !self.is_active(selection) {
            paint_shade(bounds, None, shade, window);
            return;
        }
        match selection.target() {
            Some(Target::Area(area)) => {
                let area = view.area(area);
                paint_shade(bounds, Some(area), shade, window);
                paint_frame(area.dilate(px(1.)), guide(), window);
                paint_crop_marks(area, window);
            }
            Some(Target::Window { area, .. }) => {
                let area = view.area(area);
                paint_shade(bounds, Some(area), shade, window);
                window.paint_quad(fill(area, guide().opacity(0.12)));
                paint_frame(area, guide(), window);
            }
            Some(Target::Display) | None => paint_shade(bounds, None, shade, window),
        }
    }

    /// Returns the enlarged pixels around the pointer.
    fn loupe(&self, selection: &Selection, window: &Window, cx: &App) -> Option<impl IntoElement> {
        let (_, position) = selection
            .pointer
            .filter(|(index, _)| *index == self.index)?;
        let picture = selection.picture(self.index).clone();
        let color = selection.pixel();
        let measure = selection.area().map_or_else(
            || format!("{}, {}", position.x.floor(), position.y.floor()),
            |area| format!("{} × {}", area.size.width, area.size.height),
        );
        let side = LOUPE_CELL * LOUPE_PIXELS as f32;
        let pointer = self.view(selection).to_window(position);
        let content = size(side, side + LOUPE_CAPTION_HEIGHT);
        let origin = loupe_origin(pointer, content, window.viewport_size());
        let caption = |text: Text| {
            floating(cx)
                .shadow_none()
                .px_2()
                .rounded_full()
                .text_size(CAPTION)
                .font_features(tabular_digits())
                .child(text)
        };
        Some(
            div()
                .absolute()
                .left(origin.x)
                .top(origin.y)
                .w(content.width)
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, (), window, _| {
                            paint_loupe(&picture, position, bounds, window);
                        },
                    )
                    .size(side),
                )
                .child(caption(text!(measure)))
                .children(color.map(|color| caption(text!(color.to_string())))),
        )
    }
}

/// Returns the position of the loupe next to the pointer. The loupe stays on
/// the display.
fn loupe_origin(
    pointer: gpui_kit::Point<Pixels>,
    content: gpui_kit::Size<Pixels>,
    display: gpui_kit::Size<Pixels>,
) -> gpui_kit::Point<Pixels> {
    let place = |pointer: Pixels, length: Pixels, display: Pixels| {
        let after = pointer + LOUPE_DISTANCE;
        if after + length <= display {
            after
        } else {
            (pointer - LOUPE_DISTANCE - length).max(px(0.))
        }
    };
    point(
        place(pointer.x, content.width, display.width),
        place(pointer.y, content.height, display.height),
    )
}

/// Draws the pixels around `position` as a circle of squares.
fn paint_loupe(picture: &Picture, position: Point, bounds: Bounds<Pixels>, window: &mut Window) {
    const HALF: i32 = LOUPE_PIXELS / 2;
    let radius = LOUPE_PIXELS as f32 / 2.;
    let (center_x, center_y) = (position.x.floor() as i32, position.y.floor() as i32);
    let cell = |x: i32, y: i32| {
        let offset = point(
            LOUPE_CELL * (x + HALF) as f32,
            LOUPE_CELL * (y + HALF) as f32,
        );
        Bounds::new(bounds.origin + offset, size(LOUPE_CELL, LOUPE_CELL))
    };
    let cells = || {
        (-HALF..=HALF)
            .flat_map(|y| (-HALF..=HALF).map(move |x| (x, y)))
            .filter(|&(x, y)| (x as f32).hypot(y as f32) <= radius)
    };
    // The dark edge follows the squares.
    for (x, y) in cells() {
        window.paint_quad(fill(
            cell(x, y).dilate(px(1.5)),
            gpui_kit::black().opacity(0.8),
        ));
    }
    for (x, y) in cells() {
        let color = color_at(picture, center_x + x, center_y + y);
        window.paint_quad(fill(cell(x, y), color.map_or(gpui_kit::black(), hsla)));
    }
    let center = cell(0, 0);
    paint_frame(center.dilate(px(1.)), gpui_kit::black(), window);
    paint_frame(center, gpui_kit::white(), window);
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selection = self.selection.read(cx);
        let hint = match selection.purpose {
            Purpose::Image => {
                "Drag for an area. Click for a window. Return for the whole display. \
                 C copies the color. Esc to cancel."
            }
            Purpose::Text => {
                "Drag over the text to copy it. Click for all text in a window. Esc to cancel."
            }
            Purpose::Scroll => {
                "Drag over the content that scrolls. Click for a window. Esc to cancel."
            }
        };
        let viewport = window.viewport_size();
        let shows_hint = selection.drag.is_none()
            && selection.pointer.is_some_and(|(index, position)| {
                let pointer = self.view(selection).to_window(position);
                index == self.index && pointer.y < viewport.height - HINT_CLEARANCE
            });
        let loupe = self.loupe(selection, window, cx);
        let overlay = cx.entity();
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| this.cancel(cx)),
            )
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .cursor(CursorStyle::Crosshair)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        let overlay = overlay.read(cx);
                        overlay.paint(overlay.selection.read(cx), bounds, window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(loupe)
            .when(shows_hint, |this| {
                this.child(
                    div()
                        .absolute()
                        .bottom(HINT_MARGIN)
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(
                            floating(cx)
                                .px_3()
                                .py_1p5()
                                .text_size(BODY)
                                .child(text!(hint)),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use shots_document::{Bitmap, point, rect};
    use shots_macos::{Capture, Display, WindowInfo};

    use super::*;

    /// Creates a Retina display on the right side of a normal display.
    fn screens() -> Vec<Screen> {
        let screen = |id, frame: Rect, scale: f32, windows| Screen {
            display: Display { id, frame },
            capture: Capture {
                image: Bitmap::filled(
                    (frame.size.width * scale) as usize,
                    (frame.size.height * scale) as usize,
                    [30, 20, 10, 255],
                ),
                scale,
            },
            windows,
        };
        let window = |id, frame| WindowInfo {
            id,
            frame,
            title: String::new(),
            app: String::new(),
        };
        vec![
            screen(1, rect(0., 0., 400., 300.), 1., vec![]),
            screen(
                2,
                rect(400., 0., 200., 100.),
                2.,
                vec![
                    window(7, rect(420., 10., 50., 40.)),
                    window(8, rect(410., 0., 300., 90.)),
                ],
            ),
        ]
    }

    fn selection() -> Selection {
        Selection::new(Purpose::Image, screens(), Some(point(430., 20.)))
    }

    #[test]
    fn a_click_selects_the_front_window() {
        let mut selection = selection();
        assert_eq!(selection.pointer, Some((1, point(60., 40.))));
        let area = rect(40., 20., 100., 80.);
        assert_eq!(selection.target(), Some(Target::Window { id: 7, area }));
        // The part outside the display is not visible.
        selection.move_pointer(1, point(300., 150.), false);
        let area = rect(20., 0., 380., 180.);
        assert_eq!(selection.target(), Some(Target::Window { id: 8, area }));
        selection.move_pointer(1, point(5., 5.), false);
        assert_eq!(selection.target(), Some(Target::Display));
    }

    #[test]
    fn a_drag_selects_whole_pixels() {
        let mut selection = selection();
        selection.press(0, point(100.4, 50.));
        selection.move_pointer(0, point(102., 51.), false);
        assert_eq!(selection.area(), None, "a click can move a little");
        selection.move_pointer(0, point(20.2, 90.4), false);
        let area = selection.area().unwrap();
        assert_eq!(area, area.rounded());
        assert!((area.size.width - 80.2).abs() <= 1.);
        selection.move_pointer(0, point(-900., 900.), false);
        let area = selection.area().unwrap();
        assert_eq!((area.left(), area.bottom()), (0., 300.));
    }

    #[test]
    fn the_shift_key_selects_a_square() {
        let mut selection = selection();
        selection.press(0, point(100., 100.));
        selection.move_pointer(0, point(150., 120.), true);
        let area = selection.area().unwrap();
        assert_eq!(area.size.width, area.size.height);
    }

    #[test]
    fn the_space_key_moves_the_area() {
        let mut selection = selection();
        selection.press(0, point(100., 100.));
        selection.move_pointer(0, point(150., 140.), false);
        selection.is_moving = true;
        selection.move_pointer(0, point(170., 130.), false);
        assert_eq!(selection.area(), Some(rect(120., 90., 50., 40.)));
        selection.move_pointer(0, point(0., 130.), false);
        assert_eq!(selection.area(), Some(rect(0., 90., 50., 40.)));
        selection.is_moving = false;
        selection.move_pointer(0, point(60., 130.), false);
        assert_eq!(
            selection.area().map(|area| area.origin),
            Some(point(0., 90.))
        );
    }

    #[test]
    fn the_pointer_shows_the_color() {
        assert_eq!(selection().pixel(), Some(Color::rgb(0x0A_14_1E)));
    }

    #[test]
    fn the_loupe_stays_on_the_display() {
        let display = size(px(400.), px(300.));
        let content = size(px(136.), px(188.));
        for x in [0., 200., 399.] {
            for y in [0., 150., 299.] {
                let origin = loupe_origin(gpui_kit::point(px(x), px(y)), content, display);
                assert!(origin.x >= px(0.) && origin.x + content.width <= display.width);
                assert!(origin.y >= px(0.) && origin.y + content.height <= display.height);
            }
        }
    }
}
