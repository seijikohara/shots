//! The interface between the document and the text system of the platform.

use std::{fmt, ops::Range, sync::Arc};

use crate::{
    bitmap::Bitmap,
    geometry::{Point, Rect, Size, point, rect},
    path::Path,
};

/// Converts text to outlines.
///
/// The document contains outlines instead of text for the drawing, so the
/// window and the exported image show exactly the same letters.
pub trait TextShaper {
    /// Arranges `text` in lines. A line ends only at a line break.
    fn shape(&self, text: &str, font_size: f32) -> Arc<TextLayout>;
}

/// A text in lines. All positions relate to the upper left corner of the text.
#[derive(Clone, Default, PartialEq)]
pub struct TextLayout {
    /// The extent of all lines.
    pub size: Size,
    /// The distance between the tops of two lines.
    pub line_height: f32,
    /// The lines from top to bottom. An empty text has one line.
    pub lines: Vec<TextLine>,
    /// The outlines of all letters.
    pub outline: Path,
    /// Characters without an outline, such as emoji.
    pub pictures: Vec<(Rect, Arc<Bitmap>)>,
}

/// A line of a [`TextLayout`].
#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    /// The bytes of the text in this line, without the line break.
    pub range: Range<usize>,
    /// The horizontal position of each insertion point, as pairs of a byte
    /// index and an x coordinate. The indices ascend.
    pub carets: Vec<(usize, f32)>,
}

impl TextLayout {
    /// Returns the area of the insertion point before the byte at `index`.
    pub fn caret(&self, index: usize) -> Rect {
        let row = self.row_of(index);
        let x = self.lines.get(row).map_or(0., |line| line.x_of(index));
        rect(x, row as f32 * self.line_height, 0., self.line_height)
    }

    /// Returns the byte index of the insertion point that is nearest to
    /// `position`.
    pub fn index_at(&self, position: Point) -> usize {
        let row = (position.y / self.line_height).max(0.) as usize;
        let Some(line) = self.lines.get(row).or(self.lines.last()) else {
            return 0;
        };
        line.carets
            .iter()
            .min_by(|(_, a), (_, b)| (a - position.x).abs().total_cmp(&(b - position.x).abs()))
            .map_or(line.range.start, |&(index, _)| index)
    }

    /// Returns one area for each line that contains a part of `range`.
    pub fn selection(&self, range: Range<usize>) -> Vec<Rect> {
        let mut areas = Vec::new();
        for (row, line) in self.lines.iter().enumerate() {
            if range.start > line.range.end || range.end < line.range.start || range.is_empty() {
                continue;
            }
            let left = line.x_of(range.start.max(line.range.start));
            let right = line.x_of(range.end.min(line.range.end));
            let top = row as f32 * self.line_height;
            areas.push(Rect::from_corners(
                point(left, top),
                point(right, top + self.line_height),
            ));
        }
        areas
    }

    fn row_of(&self, index: usize) -> usize {
        self.lines
            .iter()
            .position(|line| index <= line.range.end)
            .unwrap_or(self.lines.len().saturating_sub(1))
    }
}

impl TextLine {
    fn x_of(&self, index: usize) -> f32 {
        self.carets
            .iter()
            .rev()
            .find(|(caret, _)| *caret <= index)
            .map_or(0., |&(_, x)| x)
    }
}

impl fmt::Debug for TextLayout {
    /// Writes only the measurements. The outlines are long.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TextLayout")
            .field("size", &self.size)
            .field("lines", &self.lines.len())
            .finish_non_exhaustive()
    }
}

/// A shaper for tests. Every character is a box with half the font size as its
/// width.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Boxes;

#[cfg(test)]
impl TextShaper for Boxes {
    fn shape(&self, text: &str, font_size: f32) -> Arc<TextLayout> {
        let advance = font_size / 2.;
        let mut layout = TextLayout {
            line_height: font_size,
            ..TextLayout::default()
        };
        let mut start = 0;
        for (row, line) in text.split('\n').enumerate() {
            let mut carets = Vec::new();
            let mut x = 0.;
            for (index, _) in line.char_indices() {
                carets.push((start + index, x));
                let area = rect(x, row as f32 * font_size, advance, font_size);
                layout.outline.extend(&Path::rectangle(area, 0.));
                x += advance;
            }
            carets.push((start + line.len(), x));
            layout.size.width = layout.size.width.max(x);
            layout.size.height += font_size;
            layout.lines.push(TextLine {
                range: start..start + line.len(),
                carets,
            });
            start += line.len() + 1;
        }
        Arc::new(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_insertion_point_in_every_line() {
        let layout = Boxes.shape("ab\ncde", 10.);
        assert_eq!(layout.caret(1), rect(5., 0., 0., 10.));
        assert_eq!(layout.caret(2), rect(10., 0., 0., 10.));
        assert_eq!(layout.caret(3), rect(0., 10., 0., 10.));
        assert_eq!(layout.caret(6), rect(15., 10., 0., 10.));
        for index in 0..=6 {
            let caret = layout.caret(index);
            let middle = caret.origin + point(0., 5.);
            assert_eq!(layout.index_at(middle), index);
        }
    }

    #[test]
    fn positions_outside_the_text_belong_to_the_nearest_character() {
        let layout = Boxes.shape("ab\ncde", 10.);
        assert_eq!(layout.index_at(point(-50., -50.)), 0);
        assert_eq!(layout.index_at(point(500., 500.)), 6);
        assert_eq!(layout.index_at(point(500., 5.)), 2);
    }

    #[test]
    fn a_selection_can_contain_several_lines() {
        let layout = Boxes.shape("ab\ncde", 10.);
        assert_eq!(
            layout.selection(1..5),
            [rect(5., 0., 5., 10.), rect(0., 10., 10., 10.)]
        );
        assert!(layout.selection(2..2).is_empty());
    }

    #[test]
    fn a_character_can_have_several_bytes() {
        let layout = Boxes.shape("日本", 10.);
        assert_eq!(layout.caret(3).left(), 5.);
        assert_eq!(layout.index_at(point(9., 0.)), 6);
    }
}
