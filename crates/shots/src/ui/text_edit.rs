//! The insertion point and the selection of a text on the image.
//!
//! The logic does not depend on a window. Positions are bytes of the text.
//! macOS counts in UTF-16 units, so this module also converts the positions.

use std::ops::Range;

use shots_document::TextLayout;
use unicode_segmentation::UnicodeSegmentation as _;

/// A movement of the insertion point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    LineEnd,
}

/// A text with an insertion point.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEdit {
    text: String,
    /// The end of the selection that does not move.
    anchor: usize,
    /// The insertion point.
    head: usize,
    /// Text that an input method has not confirmed yet.
    marked: Option<Range<usize>>,
}

impl TextEdit {
    /// Starts to edit `text` with the insertion point at the end.
    pub fn new(text: String) -> Self {
        Self {
            anchor: text.len(),
            head: text.len(),
            text,
            marked: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the insertion point.
    pub const fn head(&self) -> usize {
        self.head
    }

    /// Returns the selected bytes.
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// Returns whether the insertion point is at the start of the selection.
    pub const fn is_reversed(&self) -> bool {
        self.head < self.anchor
    }

    /// Returns the selected text.
    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    /// Returns the text that an input method has not confirmed yet.
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    /// Accepts the text of an input method.
    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Moves the insertion point to `index`. With `extends`, the other end of
    /// the selection stays in place.
    pub fn move_to(&mut self, index: usize, extends: bool) {
        self.head = self.text.floor_char_boundary(index);
        if !extends {
            self.anchor = self.head;
        }
    }

    /// Selects the whole text.
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.head = self.text.len();
    }

    /// Moves the insertion point.
    pub fn go(&mut self, motion: Motion, extends: bool, layout: &TextLayout) {
        let selection = self.selection();
        let caret = layout.caret(self.head);
        let row = |distance: f32| {
            let middle = caret.center() + shots_document::point(0., distance * layout.line_height);
            middle.y
        };
        let index = match motion {
            // Without the Shift key, an arrow key first removes the selection.
            Motion::Left if !extends && !selection.is_empty() => selection.start,
            Motion::Right if !extends && !selection.is_empty() => selection.end,
            Motion::Left => self.previous_boundary(),
            Motion::Right => self.next_boundary(),
            Motion::Up if row(-1.) < 0. => 0,
            Motion::Down if row(1.) > layout.size.height => self.text.len(),
            Motion::Up => layout.index_at(shots_document::point(caret.left(), row(-1.))),
            Motion::Down => layout.index_at(shots_document::point(caret.left(), row(1.))),
            Motion::LineStart => self.text[..self.head]
                .rfind('\n')
                .map_or(0, |index| index + 1),
            Motion::LineEnd => self.text[self.head..]
                .find('\n')
                .map_or(self.text.len(), |index| self.head + index),
        };
        self.move_to(index, extends);
    }

    fn previous_boundary(&self) -> usize {
        self.text[..self.head]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_boundary(&self) -> usize {
        let next = self.text[self.head..].graphemes(true).next();
        self.head + next.map_or(0, str::len)
    }

    /// Replaces the selection.
    pub fn insert(&mut self, new_text: &str) {
        self.replace(None, new_text);
    }

    /// Removes the selection, or the character before the insertion point.
    pub fn delete_backward(&mut self) {
        if self.selection().is_empty() {
            self.head = self.previous_boundary();
        }
        self.insert("");
    }

    /// Removes the selection, or the character after the insertion point.
    pub fn delete_forward(&mut self) {
        if self.selection().is_empty() {
            self.head = self.next_boundary();
        }
        self.insert("");
    }

    /// Replaces the range in UTF-16 units, the marked text, or the selection.
    pub fn replace(&mut self, range: Option<Range<usize>>, new_text: &str) {
        let range = self.replaced_range(range);
        // Other line breaks have no meaning in an annotation.
        let new_text = new_text.replace("\r\n", "\n").replace('\r', "\n");
        self.text.replace_range(range.clone(), &new_text);
        self.marked = None;
        self.move_to(range.start + new_text.len(), false);
    }

    /// Replaces text with the text that an input method has not confirmed yet.
    /// `selection` is the selected part of the new text in UTF-16 units.
    pub fn replace_and_mark(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        selection: Option<Range<usize>>,
    ) {
        let start = self.replaced_range(range.clone()).start;
        self.replace(range, new_text);
        self.marked = (!new_text.is_empty()).then(|| start..start + new_text.len());
        if let Some(selection) = selection {
            self.anchor = start + byte_index(new_text, selection.start);
            self.head = start + byte_index(new_text, selection.end);
        }
    }

    fn replaced_range(&self, range: Option<Range<usize>>) -> Range<usize> {
        range
            .map(|range| self.from_utf16(&range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection())
    }

    /// Converts a range of UTF-16 units to a range of bytes.
    pub fn from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let start = byte_index(&self.text, range.start);
        start..byte_index(&self.text, range.end).max(start)
    }

    /// Converts a range of bytes to a range of UTF-16 units.
    pub fn to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let units = |index: usize| self.text[..index].encode_utf16().count();
        units(range.start)..units(range.end)
    }
}

/// Returns the byte index of a position in UTF-16 units.
fn byte_index(text: &str, units: usize) -> usize {
    let mut count = 0;
    text.char_indices()
        .find(|(_, character)| {
            let is_found = count >= units;
            count += character.len_utf16();
            is_found
        })
        .map_or(text.len(), |(index, _)| index)
}

#[cfg(test)]
mod tests {
    use shots_document::TextShaper as _;
    use shots_macos::CoreTextShaper;

    use super::*;

    fn edit(text: &str) -> TextEdit {
        TextEdit::new(text.to_owned())
    }

    fn go(edit: &mut TextEdit, motion: Motion, extends: bool) {
        let layout = CoreTextShaper::new().shape(edit.text(), 20.);
        edit.go(motion, extends, &layout);
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut edit = edit("hello world");
        edit.move_to(6, false);
        edit.move_to(11, true);
        assert_eq!(edit.selected_text(), "world");
        edit.insert("there");
        assert_eq!(edit.text(), "hello there");
        assert_eq!(edit.selection(), 11..11);
        edit.select_all();
        edit.delete_backward();
        assert_eq!(edit.text(), "");
        edit.delete_backward();
        edit.delete_forward();
        assert_eq!(edit.text(), "");
    }

    #[test]
    fn one_key_removes_a_whole_emoji() {
        let mut edit = edit("a👨‍👩‍👧b");
        go(&mut edit, Motion::Left, false);
        edit.delete_backward();
        assert_eq!(edit.text(), "ab");
        edit.delete_forward();
        assert_eq!(edit.text(), "a");
    }

    #[test]
    fn the_insertion_point_moves_between_lines() {
        let mut edit = edit("wide line\nab");
        assert_eq!(edit.head(), 12);
        go(&mut edit, Motion::Up, false);
        assert!((1..4).contains(&edit.head()), "{}", edit.head());
        go(&mut edit, Motion::LineEnd, false);
        assert_eq!(edit.head(), 9);
        go(&mut edit, Motion::Down, false);
        assert_eq!(edit.head(), 12);
        go(&mut edit, Motion::LineStart, true);
        assert_eq!(edit.selected_text(), "ab");
        assert!(edit.is_reversed());
        go(&mut edit, Motion::Right, false);
        assert_eq!(edit.selection(), 12..12);
        go(&mut edit, Motion::Down, false);
        assert_eq!(edit.head(), 12);
        for _ in 0..3 {
            go(&mut edit, Motion::Up, false);
        }
        assert_eq!(edit.head(), 0);
    }

    #[test]
    fn an_input_method_replaces_its_own_text() {
        let mut edit = edit("東");
        edit.replace_and_mark(None, "にほ", Some(2..2));
        assert_eq!(edit.text(), "東にほ");
        assert_eq!(edit.marked(), Some(3..9));
        edit.replace_and_mark(None, "日本", Some(0..1));
        assert_eq!(edit.text(), "東日本");
        assert_eq!(edit.selected_text(), "日");
        edit.replace(None, "日本");
        assert_eq!(edit.text(), "東日本");
        assert_eq!(edit.marked(), None);
        assert_eq!(edit.head(), 9);
    }

    #[test]
    fn converts_positions_for_macos() {
        let edit = edit("a😀語");
        assert_eq!(edit.to_utf16(&(1..5)), 1..3);
        assert_eq!(edit.from_utf16(&(1..3)), 1..5);
        assert_eq!(edit.from_utf16(&(0..99)), 0..8);
        // The middle of an emoji is not a valid position.
        assert_eq!(edit.from_utf16(&(2..3)), 5..5);
    }

    #[test]
    fn line_breaks_have_one_byte() {
        let mut edit = edit("");
        edit.insert("a\r\nb\rc");
        assert_eq!(edit.text(), "a\nb\nc");
    }
}
