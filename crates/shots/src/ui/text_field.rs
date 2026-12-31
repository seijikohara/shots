//! A control for one line of text.

use std::ops::Range;

use gpui_kit::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementInputHandler,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Render, Role, ShapedLine, SharedString, TextAlign, TextRun,
    UTF16Selection, Window, canvas, component::ActiveTheme as _, div, fill, point, prelude::*, px,
    size,
};
use shots_document::TextShaper as _;
use shots_macos::CoreTextShaper;

use crate::{
    actions::{
        Backspace, Copy, CopySelection, CutText, Delete, DeleteForward, Down, Left, LineEnd,
        LineStart, NewLine, Paste, PasteText, Right, SelectAll, SelectAllText, SelectDown,
        SelectLeft, SelectRight, SelectUp, TEXT_CONTEXT, Up,
    },
    theme::guide,
    ui::{
        components::{CONTROL_HEIGHT, TEXT_SIZE},
        text_edit::{Motion, TextEdit},
    },
};

/// The width of the insertion point.
const CARET_WIDTH: Pixels = px(1.5);

/// An event of a [`TextField`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFieldEvent {
    /// The user changed the text.
    Change,
    /// The user pressed Return.
    Submit,
}

/// A text that the user writes.
pub struct TextField {
    focus: FocusHandle,
    label: SharedString,
    placeholder: SharedString,
    edit: TextEdit,
    /// The line and the position of its start in the last frame.
    line: Option<(ShapedLine, gpui_kit::Point<Pixels>)>,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextField {
    /// Creates an empty field. Screen readers announce `label`.
    pub fn new(
        label: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            label: label.into(),
            placeholder: placeholder.into(),
            edit: TextEdit::default(),
            line: None,
        }
    }

    pub fn text(&self) -> &str {
        self.edit.text()
    }

    /// Removes the text.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.edit = TextEdit::default();
        cx.notify();
    }

    fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut TextEdit),
    ) {
        change(&mut self.edit);
        window.notify_text_input_changed(&self.focus);
        cx.emit(TextFieldEvent::Change);
        cx.notify();
    }

    fn go(&mut self, motion: Motion, extends: bool, window: &mut Window, cx: &mut Context<Self>) {
        let layout = CoreTextShaper::new().shape(self.edit.text(), TEXT_SIZE.as_f32());
        self.edit.go(motion, extends, &layout);
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    /// Copies the selected text. Returns false without a selection.
    fn copy(&self, cx: &mut Context<Self>) -> bool {
        let text = self.edit.selected_text();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        }
        !text.is_empty()
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.change(window, cx, |edit| edit.insert(&on_one_line(&text)));
        }
    }

    /// Returns the byte of the text at a position in the window.
    fn index_at(&self, position: gpui_kit::Point<Pixels>) -> usize {
        self.line.as_ref().map_or(0, |(line, origin)| {
            line.closest_index_for_x(position.x - origin.x)
        })
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        if event.click_count == 2 {
            self.edit.select_all();
        } else {
            let index = self.index_at(event.position);
            self.edit.move_to(index, event.modifiers.shift);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.dragging() {
            let index = self.index_at(event.position);
            self.edit.move_to(index, true);
            cx.notify();
        }
    }

    /// Returns the line, and the position at which the insertion point is
    /// visible.
    fn layout(&self, bounds: Bounds<Pixels>, window: &Window, cx: &App) -> ShapedLineLayout {
        let theme = cx.theme();
        let is_empty = self.edit.text().is_empty();
        let (text, color) = if is_empty {
            (self.placeholder.clone(), theme.muted_foreground)
        } else {
            (self.edit.text().to_owned().into(), theme.foreground)
        };
        let run = TextRun {
            len: text.len(),
            font: window.text_style().font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(text, TEXT_SIZE, &[run], None);
        let caret = if is_empty {
            px(0.)
        } else {
            line.x_for_index(self.edit.head())
        };
        // A long text moves to the left.
        let hidden = (caret + CARET_WIDTH - bounds.size.width).max(px(0.));
        let origin = point(bounds.left() - hidden, bounds.top());
        ShapedLineLayout {
            line,
            origin,
            caret,
        }
    }

    fn paint(
        &mut self,
        layout: ShapedLineLayout,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let ShapedLineLayout {
            line,
            origin,
            caret,
        } = layout;
        let height = bounds.size.height;
        let part = |range: Range<usize>| {
            let (start, end) = (line.x_for_index(range.start), line.x_for_index(range.end));
            Bounds::new(point(origin.x + start, origin.y), size(end - start, height))
        };
        let selection = self.edit.selection();
        let is_focused = self.focus.is_focused(window);
        if is_focused && !selection.is_empty() {
            window.paint_quad(fill(part(selection), guide().opacity(0.35)));
        }
        if let Err(error) = line.paint(origin, height, TextAlign::Left, None, window, cx) {
            log::error!("A text is not visible: {error}");
        }
        if let Some(marked) = self.edit.marked() {
            let area = part(marked);
            let underline = Bounds::new(
                point(area.left(), area.bottom() - px(1.)),
                size(area.size.width, px(1.)),
            );
            window.paint_quad(fill(underline, guide()));
        }
        if is_focused {
            let area = Bounds::new(point(origin.x + caret, origin.y), size(CARET_WIDTH, height));
            window.paint_quad(fill(area, guide()));
        }
        self.line = Some((line, origin));
    }
}

/// A line of text at its position in the window.
struct ShapedLineLayout {
    line: ShapedLine,
    origin: gpui_kit::Point<Pixels>,
    /// The distance between the start of the line and the insertion point.
    caret: Pixels,
}

/// Replaces line breaks. A field has one line.
fn on_one_line(text: &str) -> String {
    text.lines().collect::<Vec<_>>().join(" ")
}

impl Render for TextField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        /// Adds a handler for a movement.
        macro_rules! motions {
            ($root:expr, $($action:ident => ($motion:ident, $extends:literal)),+ $(,)?) => {
                $root$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.go(Motion::$motion, $extends, window, cx);
                })))+
            };
        }
        /// Adds a handler for a change. The menu sends the second command.
        macro_rules! changes {
            ($root:expr, $($action:ident => $change:ident),+ $(,)?) => {
                $root$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.change(window, cx, TextEdit::$change);
                })))+
            };
        }
        let focus_ring = cx.theme().ring;
        let field = div()
            .id(self.label.clone())
            .role(Role::TextInput)
            .aria_label(self.label.clone())
            .aria_value(self.edit.text().to_owned())
            .aria_placeholder(self.placeholder.clone())
            .key_context(TEXT_CONTEXT)
            .track_focus(&self.focus)
            .flex_1()
            .min_w_0()
            .h(CONTROL_HEIGHT)
            .px_2()
            .py(px(3.))
            .rounded(px(6.))
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .bg(cx.theme().secondary)
            .cursor(CursorStyle::IBeam)
            .focus(move |style| style.border_color(focus_ring));
        let field = motions!(field,
            Left => (Left, false),
            Right => (Right, false),
            Up => (Up, false),
            Down => (Down, false),
            LineStart => (LineStart, false),
            LineEnd => (LineEnd, false),
            SelectLeft => (Left, true),
            SelectRight => (Right, true),
            SelectUp => (Up, true),
            SelectDown => (Down, true),
        );
        let field = changes!(field,
            Backspace => delete_backward,
            Delete => delete_backward,
            DeleteForward => delete_forward,
        );
        let field_entity = cx.entity();
        let painted_entity = cx.entity();
        field
            .on_action(cx.listener(|this, _: &SelectAllText, _, cx| {
                this.edit.select_all();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.edit.select_all();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| {
                this.copy(cx);
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                this.copy(cx);
            }))
            .on_action(cx.listener(|this, _: &PasteText, window, cx| this.paste(window, cx)))
            .on_action(cx.listener(|this, _: &Paste, window, cx| this.paste(window, cx)))
            .on_action(cx.listener(|this, _: &CutText, window, cx| {
                if this.copy(cx) {
                    this.change(window, cx, |edit| edit.insert(""));
                }
            }))
            .on_action(cx.listener(|_, _: &NewLine, _, cx| cx.emit(TextFieldEvent::Submit)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(
                canvas(
                    move |bounds, window, cx| field_entity.read(cx).layout(bounds, window, cx),
                    move |bounds, layout, window, cx| {
                        let focus = painted_entity.read(cx).focus.clone();
                        let handler = ElementInputHandler::new(bounds, painted_entity.clone());
                        window.handle_input(&focus, handler, cx);
                        window.with_content_mask(Some(ContentMask { bounds }), |window| {
                            painted_entity
                                .update(cx, |field, cx| field.paint(layout, bounds, window, cx));
                        });
                    },
                )
                .size_full(),
            )
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.edit.from_utf16(&range);
        adjusted_range.replace(self.edit.to_utf16(&range));
        Some(self.edit.text()[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.edit.to_utf16(&self.edit.selection()),
            reversed: self.edit.is_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.edit.marked().map(|range| self.edit.to_utf16(&range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit.unmark();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change(window, cx, |edit| edit.replace(range, &on_one_line(text)));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change(window, cx, |edit| {
            edit.replace_and_mark(range, new_text, new_selected_range);
        });
    }

    /// Returns the position for the window of an input method.
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (line, origin) = self.line.as_ref()?;
        let x = origin.x + line.x_for_index(self.edit.from_utf16(&range).start);
        Some(Bounds::new(
            point(x, bounds.top()),
            size(CARET_WIDTH, bounds.size.height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: gpui_kit::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let index = self.index_at(position);
        Some(self.edit.to_utf16(&(index..index)).start)
    }
}
