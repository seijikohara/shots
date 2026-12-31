//! Writes text on the image with the keyboard and with input methods.

use std::ops::Range;

use gpui_kit::{
    Bounds, ClipboardItem, Context, Div, EntityInputHandler, MouseDownEvent, Pixels,
    UTF16Selection, Window, prelude::*, size,
};
use shots_document::{Annotation, AnnotationId, Point, Shape, TextLayout, TextShaper as _};

use super::{Editor, Gesture};
use crate::{
    actions::{
        Backspace, CopySelection, CutText, DeleteForward, Down, Left, LineEnd, LineStart, NewLine,
        PasteText, Right, SelectAllText, SelectDown, SelectLeft, SelectRight, SelectUp, Up,
    },
    ui::text_edit::{Motion, TextEdit},
};

impl Editor {
    /// Starts to change a text. The changes become one step of the history.
    pub(super) fn start_text(
        &mut self,
        id: AnnotationId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Shape::Text { text, .. }) = self.document.annotation(id).map(|text| &text.shape)
        else {
            return;
        };
        let edit = TextEdit::new(text.clone());
        self.document.begin();
        self.selection.clear();
        self.gesture = None;
        self.text = Some((id, edit));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Ends the change of a text. An empty text disappears. Returns whether the
    /// change became a step of the history.
    pub(super) fn finish_text(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((id, edit)) = self.text.take() else {
            return false;
        };
        if edit.text().trim().is_empty() {
            self.document.remove(&[id]);
        } else {
            self.selection = vec![id];
        }
        cx.notify();
        self.document.commit()
    }

    /// Returns the current text with its layout.
    fn text_layout(&self) -> Option<(&TextEdit, Point, std::sync::Arc<TextLayout>)> {
        let (id, edit) = self.text.as_ref()?;
        let annotation = self.document.annotation(*id)?;
        let Shape::Text { origin, .. } = annotation.shape else {
            return None;
        };
        let layout = self.shaper.shape(edit.text(), annotation.style.font_size());
        Some((edit, origin, layout))
    }

    pub(super) fn click_in_text(
        &mut self,
        event: &MouseDownEvent,
        position: Point,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_inside = self
            .text
            .as_ref()
            .and_then(|(id, _)| self.document.annotation(*id))
            .is_some_and(|text| self.bounds_of(text).contains(position));
        let Some((_, origin, layout)) = self.text_layout().filter(|_| is_inside) else {
            self.finish_text(cx);
            return;
        };
        let index = layout.index_at(position - origin);
        if let Some((_, edit)) = &mut self.text {
            if event.click_count == 2 {
                edit.select_all();
            } else {
                edit.move_to(index, event.modifiers.shift);
            }
        }
        self.gesture = Some(Gesture::SelectText);
        cx.notify();
    }

    pub(super) fn extend_text_selection(&mut self, position: Point) {
        let Some((_, origin, layout)) = self.text_layout() else {
            return;
        };
        let index = layout.index_at(position - origin);
        if let Some((_, edit)) = &mut self.text {
            edit.move_to(index, true);
        }
    }

    /// Changes the text and the annotation.
    pub(super) fn change_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut TextEdit),
    ) {
        let Some((id, edit)) = &mut self.text else {
            return;
        };
        change(edit);
        let (id, new_text) = (*id, edit.text().to_owned());
        self.document.update(&[id], |annotation: &mut Annotation| {
            if let Shape::Text { text, .. } = &mut annotation.shape {
                *text = new_text.clone();
            }
        });
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn move_in_text(
        &mut self,
        motion: Motion,
        extends: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, _, layout)) = self.text_layout() else {
            return;
        };
        if let Some((_, edit)) = &mut self.text {
            edit.go(motion, extends, &layout);
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    pub(super) fn paste_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.change_text(window, cx, |edit| edit.insert(&text));
        }
    }

    pub(super) fn copy_selected_text(&self, cx: &mut Context<Self>) -> bool {
        let Some((_, edit)) = &self.text else {
            return false;
        };
        let text = edit.selected_text();
        if text.is_empty() {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        true
    }

    /// Adds the handlers for the keys that change a text.
    pub(super) fn with_text_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        /// Adds a handler for a movement.
        macro_rules! motions {
            ($root:expr, $($action:ident => ($motion:ident, $extends:literal)),+ $(,)?) => {
                $root$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.move_in_text(Motion::$motion, $extends, window, cx);
                })))+
            };
        }
        motions!(root,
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
        )
        .on_action(cx.listener(|this, _: &NewLine, window, cx| {
            this.change_text(window, cx, |edit| edit.insert("\n"));
        }))
        .on_action(cx.listener(|this, _: &Backspace, window, cx| {
            this.change_text(window, cx, TextEdit::delete_backward);
        }))
        .on_action(cx.listener(|this, _: &DeleteForward, window, cx| {
            this.change_text(window, cx, TextEdit::delete_forward);
        }))
        .on_action(cx.listener(|this, _: &SelectAllText, window, cx| {
            this.change_text(window, cx, TextEdit::select_all);
        }))
        .on_action(cx.listener(|this, _: &PasteText, window, cx| {
            this.paste_text(window, cx);
        }))
        .on_action(cx.listener(|this, _: &CopySelection, _, cx| {
            this.copy_selected_text(cx);
        }))
        .on_action(cx.listener(|this, _: &CutText, window, cx| {
            if this.copy_selected_text(cx) {
                this.change_text(window, cx, |edit| edit.insert(""));
            }
        }))
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (_, edit) = self.text.as_ref()?;
        let range = edit.from_utf16(&range);
        adjusted_range.replace(edit.to_utf16(&range));
        Some(edit.text()[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (_, edit) = self.text.as_ref()?;
        Some(UTF16Selection {
            range: edit.to_utf16(&edit.selection()),
            reversed: edit.is_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let (_, edit) = self.text.as_ref()?;
        edit.marked().map(|range| edit.to_utf16(&range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, edit)) = &mut self.text {
            edit.unmark();
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_text(window, cx, |edit| edit.replace(range, text));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_text(window, cx, |edit| {
            edit.replace_and_mark(range, new_text, new_selected_range);
        });
    }

    /// Returns the position for the window of an input method.
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let view = self.view(window);
        let (edit, origin, layout) = self.text_layout()?;
        let caret = layout.caret(edit.from_utf16(&range).start);
        let area = view.area(caret.translated(origin));
        Some(Bounds::new(
            area.origin,
            size(gpui_kit::px(1.), area.size.height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: gpui_kit::Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let position = self.view(window).to_image(position);
        let (edit, origin, layout) = self.text_layout()?;
        let index = layout.index_at(position - origin);
        Some(edit.to_utf16(&(index..index)).start)
    }
}
