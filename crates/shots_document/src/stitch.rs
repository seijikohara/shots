//! Joins the pictures of a scrolling area to one tall image.
//!
//! The functions compare the average brightness of small cells in each row.
//! The exact pixels decide only which content is a part of the image.

use std::ops::Range;

use crate::bitmap::{BYTES_PER_PIXEL, Bitmap, Pixels as _};

/// The largest number of rows. The graphics system of macOS supports textures
/// with 16,384 rows, and a background around the image needs space.
const MAX_HEIGHT: usize = 15_000;
/// The largest number of pixels. The image then needs 256 MB of memory.
const MAX_PIXELS: usize = 64 * 1024 * 1024;

/// The width of a cell in pixels. A cell is the smallest part that comes from
/// one picture. In wider cells, the average hides another digit.
const CELL: usize = 8;
const CELL_LENGTH: usize = CELL * BYTES_PER_PIXEL;
/// The width of the largest scrollbar in pixels, which is 16 points.
const SCROLLBAR_WIDTH: usize = 32;
/// The number of steps between two levels of brightness.
const LEVEL: u16 = 16;
/// The largest difference between two equal cells. macOS can draw a letter
/// differently at another position.
const TOLERANCE: u16 = 4 * LEVEL;
/// A cell with a smaller difference to the cell above is a part of an area
/// without content. It does not show a movement. A mark below the pointer
/// changes the differences by a smaller value.
const MIN_EDGE: u16 = 8 * LEVEL;
/// The largest change of the background below a mark, which shows the item below
/// the pointer.
const MAX_MARK: u16 = 48 * LEVEL;
/// The largest change of the difference to the cell above in a translucent bar.
/// The content below the bar changes its colors, but blurred content has no
/// sharp edges.
const MAX_BAR_CHANGE: u16 = 48 * LEVEL;
/// The largest height of a translucent bar as a part of the height. Content with
/// pale colors can also have small changes.
const MAX_TRANSLUCENT_BAR: f32 = 1. / 4.;
/// The number of rows with content that show a position.
const MIN_ROWS: usize = 8;
/// The largest part of the moved cells without a match. A bar above the content
/// causes differences.
const MAX_ERROR_RATE: f32 = 0.5;
/// The number of cells in the first and fast comparison. With fewer cells, the
/// numbers in a table do not exclude enough positions.
const SAMPLES: usize = 2_048;
/// A comparison of fewer cells is not reliable.
const MIN_SAMPLES: usize = 32;
const MAX_SAMPLE_ERROR_RATE: f32 = 0.65;
/// The largest part of the rows with a difference at a correct position.
///
/// The values come from drawn pages with a width of 800 points and a scale of 1
/// and 2. The height of the area was 250, 450, or 700 points. The wrong
/// positions fulfill all other conditions.
///
/// | Position | Content | Different rows |
/// | --- | --- | --- |
/// | Correct | All pages | 0 % |
/// | Correct | A light mark below the pointer | At most 11.5 % |
/// | Wrong | Articles, chats, and source code | 100 % |
/// | Wrong | File lists, spreadsheets, tables, and logs with times | At least 46.5 % |
/// | Wrong | Forms | At least 12.2 % |
/// | Wrong | Large posts, if a title is in the common part | At least 5 % |
/// | Wrong | Tables and logs in which most rows are equal | At least 0 % |
///
/// No limit excludes the wrong positions between equal rows. After a match
/// between equal rows, [`Stitcher::can_miss_rows`] returns `true`.
const MAX_DIFFERENT_ROWS: f32 = 0.02;
/// The largest movement as a part of the height between the bars. A smaller
/// common part can consist of content that every card contains.
const MAX_MOVEMENT: f32 = 0.5;
/// The largest height of an animation that does not hide the position, as a part
/// of the height.
const MAX_ANIMATION: f32 = 1. / 3.;
/// The largest height of a part in which most rows can change without a movement,
/// as a part of the height. An insertion point and a progress indicator are
/// smaller, and a scrolling area with several lines is higher.
const MAX_REPLACED_PART: f32 = 1. / 8.;
/// The largest factor between the contrasts of the same edge with and without a
/// mark below the pointer.
const MAX_CONTRAST_CHANGE: i32 = 2;
/// The largest number of rows with the borders of the marks in two pictures.
const MAX_MARK_BORDERS: usize = 4;
/// The smallest part of the common content that must be inside the image at
/// another position. A shorter part also occurs again in a correct image.
const MIN_REPEATED_PART: f32 = 0.7;

/// A column with fewer parts does not show whether it moves.
const MIN_COLUMN_PARTS: usize = 4;

/// The number of votes of a row in the middle of a picture.
const MAX_WEIGHT: f32 = 1_000.;
/// The number of votes for content that never changes.
const FINAL: u16 = u16::MAX;

/// Explains why the image cannot become longer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StitchError {
    /// The image has the largest height.
    #[error("the image has the largest possible height")]
    TooTall,
    /// The resolution of the display changed.
    #[error("the size of the area changed")]
    OtherSize,
}

/// Explains why the position of a picture is not clear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unclear {
    /// The picture has no common part with the image.
    #[error("the content moved too far. Scroll more slowly")]
    NoOverlap,
    /// The picture matches the image at several positions.
    #[error("the content repeats. Select a larger area")]
    Repetition,
    /// The picture contains almost no content.
    #[error("the area had no content. Select a larger area")]
    Empty,
}

/// The result of one picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The content did not move.
    Still,
    /// The content moved.
    Moved,
    /// The image does not contain the picture. The value explains the first
    /// picture after the last clear position.
    Unclear(Unclear),
}

/// A picture with a description of its cells.
#[derive(Debug)]
struct Frame {
    image: Bitmap,
    /// The average brightness of each cell, row by row.
    levels: Vec<u16>,
    columns: usize,
}

impl Frame {
    fn new(image: Bitmap) -> Self {
        let columns = image.width().div_ceil(CELL);
        let row_length = (image.width() * BYTES_PER_PIXEL).max(1);
        let mut levels = Vec::with_capacity(columns * image.height());
        for row in image.bytes().chunks_exact(row_length) {
            levels.extend(row.chunks(CELL_LENGTH).map(|cell| {
                let (pixels, _) = cell.as_chunks::<BYTES_PER_PIXEL>();
                let sum: usize = pixels.iter().map(brightness).sum();
                (sum * usize::from(LEVEL) / pixels.len()) as u16
            }));
        }
        Self {
            image,
            levels,
            columns,
        }
    }

    /// Returns the bytes of a part of a row.
    fn cell(&self, row: usize, column: usize) -> &[u8] {
        let length = self.image.width() * BYTES_PER_PIXEL;
        let row = &self.image.bytes()[row * length..(row + 1) * length];
        let start = column * CELL_LENGTH;
        &row[start..(start + CELL_LENGTH).min(length)]
    }

    fn level(&self, row: usize, column: usize) -> u16 {
        self.levels[row * self.columns + column]
    }

    /// Returns the level of the cell above and the level of the cell.
    fn level_pair(&self, row: usize, column: usize) -> [u16; 2] {
        [self.level(row - 1, column), self.level(row, column)]
    }

    /// Returns the difference to the cell above. The first row has no value.
    fn step(&self, row: usize, column: usize) -> i32 {
        i32::from(self.level(row, column)) - i32::from(self.level(row - 1, column))
    }

    fn is_edge(&self, row: usize, column: usize) -> bool {
        self.step(row, column).unsigned_abs() > MIN_EDGE.into()
    }

    /// Returns the row and the column of each edge in the first `columns`.
    fn edges(&self, rows: Range<usize>, columns: usize) -> impl Iterator<Item = (usize, usize)> {
        rows.flat_map(move |row| (0..columns).map(move |column| (row, column)))
            .filter(|&(row, column)| self.is_edge(row, column))
    }

    /// Returns the most frequent level, which is the color of the background.
    fn background(&self) -> u16 {
        let mut counts = [0_usize; 256];
        for level in &self.levels {
            counts[usize::from(level / LEVEL)] += 1;
        }
        let levels = (0..).step_by(LEVEL.into());
        let most = counts.into_iter().zip(levels).max();
        most.map_or(0, |(_, level)| level)
    }
}

/// Returns the number of columns without the scrollbar in an image with `width`
/// pixels.
fn content_columns(width: usize) -> usize {
    (width - SCROLLBAR_WIDTH.min(width / 8)) / CELL
}

fn brightness([blue, green, red, _]: &[u8; BYTES_PER_PIXEL]) -> usize {
    (usize::from(*blue) + 5 * usize::from(*green) + 2 * usize::from(*red)) / 8
}

/// The position of a picture relative to the last one.
#[derive(Clone, Debug, PartialEq)]
struct Shift {
    /// The number of rows by which the content moved up. A negative number is a
    /// movement down.
    distance: isize,
    /// The rows without the bars that hide a part of the common content.
    visible: Range<usize>,
    /// The rows without any bar. The range can also exclude content that is equal
    /// in both pictures.
    content: Range<usize>,
    /// Whether a translucent bar hides a part of the common content.
    is_below_translucent_bar: bool,
}

impl Shift {
    /// Returns the visible rows of the new picture that are also visible in the
    /// old picture.
    fn common_rows(&self) -> Range<usize> {
        let Range { start, end } = self.visible;
        let new_row = |old_row: usize| old_row.saturating_add_signed(-self.distance);
        start.max(new_row(start))..end.min(new_row(end))
    }
}

/// The difference between two pictures.
#[derive(Clone, Debug, PartialEq)]
enum Movement {
    /// Only the scrollbar changed.
    Same,
    /// A small part changed.
    Small,
    /// The content moved.
    By(Shift),
    Unclear(Unclear),
}

/// The comparison of an edge in two pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Match {
    Equal,
    /// A mark below the pointer explains the other contrast in one of the
    /// pictures. The mark changes the background and the content in the same
    /// direction, and it changes the background more.
    Marked {
        /// Whether the background is lighter in the new picture.
        is_lighter: bool,
    },
    Different,
}

/// Compares an edge of two pictures. Each value contains the level of the cell
/// above and the level of the cell. `background` is the most frequent level.
fn compare_edges(new: [u16; 2], old: [u16; 2], background: u16) -> Match {
    let [new, old] = [new, old].map(|levels| levels.map(i32::from));
    let changes = [new[0] - old[0], new[1] - old[1]];
    if (changes[0] - changes[1]).unsigned_abs() <= MIN_EDGE.into() {
        return Match::Equal;
    }
    let tolerance = i32::from(TOLERANCE);
    let has_no_edge = |[above, level]: [i32; 2]| (above - level).abs() <= tolerance;
    let to_background = |level: i32| (level - i32::from(background)).abs();
    // The border of a mark is an edge that the other picture does not have.
    let is_background_above = if has_no_edge(new) || has_no_edge(old) {
        changes[0].abs() > changes[1].abs()
    } else {
        to_background(old[0]) < to_background(old[1])
    };
    let (background, content) = if is_background_above {
        (changes[0], changes[1])
    } else {
        (changes[1], changes[0])
    };
    let is_mark = background.abs() <= MAX_MARK.into()
        && content >= background.min(0) - tolerance
        && content <= background.max(0) + tolerance;
    if is_mark {
        Match::Marked {
            is_lighter: background > 0,
        }
    } else {
        Match::Different
    }
}

/// The marks below the pointer in two pictures. Each picture has at most one mark,
/// and the marks have opposite effects.
#[derive(Debug, Default)]
struct Marks {
    /// The number of changes between the marks and the start of the first mark.
    count: usize,
    is_lighter: Option<bool>,
}

impl Marks {
    const MAX: usize = 2;

    /// Adds the next edge with the change of a mark, from the top to the bottom.
    /// Returns whether at most one mark in each picture explains all changes.
    fn add(&mut self, is_lighter: bool) -> bool {
        if self.is_lighter.replace(is_lighter) != Some(is_lighter) {
            self.count += 1;
        }
        self.count <= Self::MAX
    }
}

/// The cells of two pictures that show a movement.
struct Difference<'a> {
    old: &'a Frame,
    new: &'a Frame,
    /// The number of columns without the scrollbar.
    columns: usize,
    /// The most frequent level of the new picture.
    background: u16,
    /// Whether the content of each cell changed.
    changed: Vec<bool>,
    /// The rows from the first change to the last change.
    changed_rows: Range<usize>,
    /// The changed rows without the parts that can be translucent bars.
    rows: Range<usize>,
    /// Whether each cell contains a part of a bar or of a floating button.
    covered: Vec<bool>,
    /// The row and the column of each changed cell with an edge.
    old_edges: Vec<(usize, usize)>,
    new_edges: Vec<(usize, usize)>,
}

impl<'a> Difference<'a> {
    /// Returns `None` if only the scrollbar changed.
    fn new(old: &'a Frame, new: &'a Frame) -> Option<Self> {
        let columns = content_columns(new.image.width());
        let levels = new.levels.iter().zip(&old.levels);
        let changed: Vec<bool> = levels.map(|(a, b)| a.abs_diff(*b) > TOLERANCE).collect();
        let lines = || changed.chunks(new.columns.max(1));
        let is_changed = |line: &[bool]| line[..columns].contains(&true);
        let start = lines().position(is_changed)?;
        let end = lines().rposition(is_changed)? + 1;
        let rows = without_translucent_bars(old, new, start..end, columns);
        let edges = |frame: &Frame| {
            frame
                .edges(1..new.image.height(), columns)
                .filter(|&(row, column)| changed[row * new.columns + column])
                .collect()
        };
        let background = new.background();
        Some(Self {
            old,
            new,
            columns,
            background,
            covered: covered_cells(new, &changed, rows.clone()),
            changed_rows: start..end,
            rows,
            old_edges: edges(old),
            new_edges: edges(new),
            changed,
        })
    }

    /// Returns whether an edge is only in one of the pictures, which have
    /// `distance` rows between them. The border of a mark is an example.
    fn is_border(&self, row: usize, column: usize, distance: isize) -> bool {
        let old_row = row.wrapping_add_signed(distance);
        [self.new.step(row, column), self.old.step(old_row, column)]
            .iter()
            .any(|step| step.unsigned_abs() <= TOLERANCE.into())
    }

    /// Returns whether an edge of the new picture was `distance` rows below in the
    /// old picture. In a translucent bar, the content below the bar changes the
    /// colors, so a change is not a mark.
    fn compare(&self, row: usize, column: usize, distance: isize) -> Match {
        let old_row = row.wrapping_add_signed(distance);
        let new = self.new.level_pair(row, column);
        let old = self.old.level_pair(old_row, column);
        match compare_edges(new, old, self.background) {
            Match::Marked { .. } if self.is_covered(row, column, distance) => Match::Different,
            result => result,
        }
    }

    /// Returns whether the difference of a cell to the cell above is equal in the
    /// pictures, which have `distance` rows between them.
    fn has_equal_step(&self, row: usize, column: usize, distance: isize) -> bool {
        let old_row = row.wrapping_add_signed(distance);
        let difference = self.new.step(row, column) - self.old.step(old_row, column);
        difference.unsigned_abs() <= MIN_EDGE.into()
    }

    /// Returns whether a bar or a floating button hides a cell in one of the
    /// pictures, which have `distance` rows between them.
    fn is_covered(&self, row: usize, column: usize, distance: isize) -> bool {
        let is_covered = |row: usize| self.covered[row * self.new.columns + column];
        is_covered(row) || is_covered(row.wrapping_add_signed(distance))
    }

    /// Returns whether some edges allow a match. The comparison of all edges
    /// needs more time.
    fn can_match(&self, edges: &[(usize, usize)], distance: isize) -> bool {
        // An odd step does not select the same cells in every row.
        let samples = edges.iter().step_by((self.new_edges.len() / SAMPLES) | 1);
        let count = samples.len();
        let max_rows = MAX_DIFFERENT_ROWS * self.new.image.height() as f32;
        let (mut errors, mut rows, mut last_row) = (0, 0, None);
        let mut marks = Marks::default();
        for &(row, column) in samples {
            match self.compare(row, column, distance) {
                Match::Equal => continue,
                Match::Marked { is_lighter } if marks.add(is_lighter) => continue,
                Match::Marked { .. } | Match::Different => {}
            }
            errors += 1;
            if last_row != Some(row) && !self.is_covered(row, column, distance) {
                last_row = Some(row);
                rows += 1;
            }
            let has_many_errors =
                count >= MIN_SAMPLES && errors as f32 > MAX_SAMPLE_ERROR_RATE * count as f32;
            if has_many_errors || rows as f32 > max_rows {
                return false;
            }
        }
        true
    }

    /// Returns the position if both pictures show the same content with
    /// `distance` rows between them.
    ///
    /// A bar that stays covers the content in one of the pictures. Different
    /// cells in a bar therefore have no influence.
    fn shift(&self, distance: isize) -> Option<Shift> {
        let height = self.new.image.height();
        let new_edges = common_edges(&self.new_edges, distance, height);
        if !self.can_match(new_edges, distance) {
            return None;
        }

        // Whether each row with content is equal.
        let mut rows: Vec<Option<bool>> = vec![None; height];
        // The direction of the change by a mark in each row.
        let mut marks: Vec<Option<bool>> = vec![None; height];
        // Whether each row contains the border of a mark.
        let mut borders = vec![false; height];
        // The rows without the bars that hide a part of the common content.
        let mut visible = 0..height;
        let mut is_below_translucent_bar = false;
        let mut compare = |row: usize, column: usize| {
            let is_equal = match self.compare(row, column, distance) {
                Match::Equal => true,
                // A mark does not make a part of a row lighter and a part darker.
                Match::Marked { is_lighter } => {
                    borders[row] |= self.is_border(row, column, distance);
                    *marks[row].get_or_insert(is_lighter) == is_lighter
                }
                Match::Different => false,
            };
            let old_row = row.wrapping_add_signed(distance);
            if is_equal || !self.is_covered(row, column, distance) {
                rows[row] = Some(is_equal && rows[row].unwrap_or(true));
            } else {
                let (first, last) = (row.min(old_row), row.max(old_row));
                // The end of a translucent bar is at the last different cell or below it.
                if first < self.rows.start {
                    visible.start = visible.start.max(first + 1).max(self.changed_rows.start);
                    // The first changed row has a part of an opaque bar above it.
                    is_below_translucent_bar |= first > self.changed_rows.start;
                }
                if last >= self.rows.end {
                    visible.end = visible.end.min(last).min(self.changed_rows.end);
                    is_below_translucent_bar |= last < self.changed_rows.end;
                }
            }
            is_equal
        };
        let errors = new_edges
            .iter()
            .filter(|&&(row, column)| !compare(row, column))
            .count();
        if errors as f32 > MAX_ERROR_RATE * new_edges.len() as f32 {
            return None;
        }
        for &(old_row, column) in common_edges(&self.old_edges, -distance, height) {
            compare(old_row.wrapping_add_signed(-distance), column);
        }
        // Other changes than the marks are differences. A small text in a bar that
        // stays can change with each picture.
        let mut all_marks = Marks::default();
        let mut border_count = 0;
        for ((is_equal, mark), is_border) in rows.iter_mut().zip(marks).zip(borders) {
            let is_explained = mark.is_none_or(|is_lighter| all_marks.add(is_lighter));
            border_count += usize::from(is_border && *is_equal == Some(true));
            if !is_explained || is_border && border_count > MAX_MARK_BORDERS {
                *is_equal = Some(false);
            }
        }
        let count = rows.iter().flatten().count();
        let different = rows.iter().flatten().filter(|is_equal| !**is_equal).count();
        let is_match = distance.unsigned_abs() as f32 <= MAX_MOVEMENT * visible.len() as f32
            && count >= MIN_ROWS
            && different as f32 <= MAX_DIFFERENT_ROWS * count as f32;
        is_match.then(|| Shift {
            distance,
            visible,
            content: self.content(distance),
            is_below_translucent_bar,
        })
    }

    /// Returns the rows without any bar if the pictures have `distance` rows
    /// between them. Pale content at the edge of the area is not a bar if it moves.
    fn content(&self, distance: isize) -> Range<usize> {
        let (upper, lower) = if distance > 0 {
            (self.new, self.old)
        } else {
            (self.old, self.new)
        };
        let distance = distance.unsigned_abs();
        // Compares the common row of the pictures that is `row` in one of them.
        let has_bar = |row: usize, upper_row: usize| {
            (0..self.columns).any(|column| {
                let level = upper.level(upper_row, column);
                let other_level = lower.level(upper_row + distance, column);
                self.is_changed(row, column) && level.abs_diff(other_level) > TOLERANCE
            })
        };
        let start = (self.changed_rows.start..self.rows.start)
            .rfind(|&row| has_bar(row, row))
            .map_or(self.changed_rows.start, |row| row + 1);
        let end = (self.rows.end..self.changed_rows.end)
            .find(|&row| has_bar(row, row - distance))
            .unwrap_or(self.changed_rows.end);
        start..end
    }

    /// Returns whether all edges stayed except for the borders of a mark below the
    /// pointer. `is_moving` returns whether a column can move.
    fn has_same_edges(&self, is_moving: impl Fn(usize) -> bool) -> bool {
        let (mut stayed, mut replaced) = (0, 0);
        for row in 1..self.new.image.height() {
            let mut edges = (0..self.columns)
                .filter(|&column| is_moving(column) && self.has_edge(row, column))
                .peekable();
            if edges.peek().is_none() {
                continue;
            }
            if edges.any(|column| self.is_replaced(row, column)) {
                replaced += 1;
                if replaced > MAX_MARK_BORDERS {
                    return false;
                }
            } else {
                stayed += 1;
            }
        }
        stayed >= MIN_ROWS
    }

    /// Returns whether the content stayed, and only an insertion point or a small
    /// animation changed. `is_moving` returns whether a column can move.
    fn is_small(&self, is_moving: impl Fn(usize) -> bool) -> bool {
        let height = self.new.image.height();
        let columns: Vec<usize> = (0..self.columns)
            .filter(|column| is_moving(*column))
            .collect();
        let (mut count, mut different) = (0, Vec::new());
        for row in 1..height {
            let mut edges = columns
                .iter()
                .filter(|&&column| self.has_edge(row, column))
                .peekable();
            count += usize::from(edges.peek().is_some());
            // The row below a changed part also has another step.
            let is_different =
                |column: usize| self.is_changed(row, column) && self.is_replaced(row, column);
            if edges.any(|&column| is_different(column)) {
                different.push(row);
            }
        }
        let (Some(&first), Some(&last)) = (different.first(), different.last()) else {
            return count > 0;
        };
        if (last - first) as f32 > MAX_REPLACED_PART * height as f32 {
            // The content beside the changed columns can stay.
            let columns: Vec<usize> = columns
                .into_iter()
                .filter(|&column| different.iter().any(|&row| self.is_replaced(row, column)))
                .collect();
            let content = (first..=last)
                .filter(|&row| columns.iter().any(|&column| self.has_edge(row, column)))
                .count();
            if 2 * different.len() > content {
                return false;
            }
        }
        let is_animation = (last - first) as f32 <= MAX_ANIMATION * height as f32
            // Without other content, the part can be a line that moved.
            && 2 * different.len() <= count;
        is_animation || different.len() as f32 <= MAX_DIFFERENT_ROWS * count as f32
    }

    /// Returns whether a cell of one of the pictures is an edge that the other
    /// picture does not have. A mark below the pointer changes the brightness of
    /// the content, but each edge stays at its position.
    fn is_replaced(&self, row: usize, column: usize) -> bool {
        let (new, old) = (self.new.step(row, column), self.old.step(row, column));
        let (small, large) = (new.abs().min(old.abs()), new.abs().max(old.abs()));
        let is_same_edge = new.signum() == old.signum() && small * MAX_CONTRAST_CHANGE >= large;
        self.has_edge(row, column) && !is_same_edge && !self.has_equal_step(row, column, 0)
    }

    /// Returns whether a cell of one of the pictures is an edge.
    fn has_edge(&self, row: usize, column: usize) -> bool {
        self.new.is_edge(row, column) || self.old.is_edge(row, column)
    }

    fn is_changed(&self, row: usize, column: usize) -> bool {
        self.changed[row * self.new.columns + column]
    }
}

/// Removes the translucent bars at the upper edge and at the lower edge from
/// the changed `rows`.
///
/// The colors of a translucent bar change with the content below it, but the
/// edges in the bar stay. The function compares the first `columns`.
fn without_translucent_bars(
    old: &Frame,
    new: &Frame,
    rows: Range<usize>,
    columns: usize,
) -> Range<usize> {
    let height = new.image.height();
    let largest_bar = (MAX_TRANSLUCENT_BAR * height as f32) as usize;
    let is_content = |&row: &usize| {
        (0..columns).any(|column| {
            let change = new.step(row, column) - old.step(row, column);
            change.unsigned_abs() > MAX_BAR_CHANGE.into()
        })
    };
    // The first row of a picture has no step.
    let mut candidates = rows.start.max(1)..rows.end;
    let Some(first) = candidates.clone().find(is_content) else {
        return rows;
    };
    // The content above the first row of the lower bar changes the step of the row.
    let end = candidates.rfind(is_content).unwrap_or(first);
    rows.start.max(first.min(largest_bar))..rows.end.min(end.max(height - largest_bar))
}

/// Returns the edges that are also inside the other picture, which starts
/// `distance` rows above.
fn common_edges(edges: &[(usize, usize)], distance: isize, height: usize) -> &[(usize, usize)] {
    let other_row = |row: usize| row as isize + distance;
    let start = edges.partition_point(|&(row, _)| other_row(row) < 1);
    let end = edges.partition_point(|&(row, _)| other_row(row) < height as isize);
    &edges[start..end.max(start)]
}

/// Returns which cells contain a part of a bar or of a floating button.
///
/// `changed` contains whether the content of each cell changed. `rows` are the
/// rows between the bars.
fn covered_cells(new: &Frame, changed: &[bool], rows: Range<usize>) -> Vec<bool> {
    // The row below the upper bar has a part of the bar above it.
    let rows = rows.start + 1..rows.end;
    let mut covered: Vec<bool> = (0..changed.len())
        .map(|index| !rows.contains(&(index / new.columns)))
        .collect();

    let background = new.background();
    let is_button = |row: usize, column: usize| {
        let (pixels, _) = new.cell(row, column).as_chunks::<BYTES_PER_PIXEL>();
        !changed[row * new.columns + column]
            && new.level(row, column).abs_diff(background) > TOLERANCE
            // A letter that covers its old position has other pixels beside it.
            && pixels.iter().all(|pixel| *pixel == pixels[0])
    };
    for row in rows.clone() {
        for column in (0..new.columns).filter(|column| is_button(row, *column)) {
            // The cells at the edge of a button also contain other content.
            for row in row..(row + 2).min(rows.end) {
                let neighbors = column.saturating_sub(1)..(column + 2).min(new.columns);
                covered[row * new.columns..][neighbors].fill(true);
            }
        }
    }
    covered
}

/// Finds the movement of the content between two pictures.
///
/// A distance is correct only if almost every row with content is equal. In a
/// table, a wrong distance can match except for the numbers of the rows.
fn movement(old: &Frame, new: &Frame, is_moving: impl Fn(usize) -> bool) -> Movement {
    let Some(difference) = Difference::new(old, new) else {
        return Movement::Same;
    };
    // Equal rows also match at another position if a mark appears.
    if difference.has_same_edges(&is_moving) {
        return Movement::Small;
    }
    let largest = (new.image.height() as f32 * MAX_MOVEMENT) as isize;
    // A match of all rows excludes a match with a translucent bar.
    let (mut shifts, mut translucent) = (Vec::new(), Vec::new());
    let distances = (-largest..=largest).filter(|distance| *distance != 0);
    for shift in distances.filter_map(|distance| difference.shift(distance)) {
        if shift.is_below_translucent_bar {
            translucent.push(shift);
        } else {
            shifts.push(shift);
        }
        if shifts.len() > 1 {
            break;
        }
    }
    if shifts.is_empty() {
        shifts = translucent;
    }
    match shifts.len() {
        1 => Movement::By(shifts.remove(0)),
        2.. => Movement::Unclear(Unclear::Repetition),
        0 if difference.is_small(is_moving) => Movement::Small,
        0 => {
            let rows = difference.new_edges.chunk_by(|a, b| a.0 == b.0).count();
            Movement::Unclear(if rows < MIN_ROWS {
                Unclear::Empty
            } else {
                Unclear::NoOverlap
            })
        }
    }
}

/// How the content of a narrow column behaves while the user scrolls.
#[derive(Clone, Copy, Debug, Default)]
struct Column {
    /// The number of parts that moved with the content.
    moving: usize,
    /// The number of parts that stayed.
    fixed: usize,
    /// The first row and the last row that stayed in the middle of the pictures.
    fixed_rows: Option<(usize, usize)>,
}

impl Column {
    /// Returns whether the column stays, or `None` if it has almost no content.
    fn is_fixed(&self) -> Option<bool> {
        (self.moving + self.fixed >= MIN_COLUMN_PARTS).then_some(self.moving <= self.fixed)
    }
}

/// An image that grows with each picture of a scrolling area.
///
/// Every part of the image is visible in several pictures at different heights.
/// The most frequent content wins, so a bar above the content disappears.
#[derive(Debug)]
pub struct Stitcher {
    first: Bitmap,
    last: Frame,
    /// The row of the image at which the last picture starts.
    top: isize,
    /// The lowest picture and its first row in the image. The value is `None` if
    /// no picture is below the last one.
    lowest: Option<(Bitmap, isize)>,
    /// The number of rows above the bar at the lower edge. The value is 0 before
    /// the first movement.
    content_end: usize,
    /// The reason of the first picture after the last clear position.
    unclear: Option<Unclear>,
    /// Whether the common content of two pictures also occurs at another
    /// position of the image.
    is_repetitive: bool,
    pixels: Vec<u8>,
    /// The average brightness of each cell of the image, row by row.
    levels: Vec<u16>,
    /// The number of votes for the current content of each cell.
    votes: Vec<u16>,
    /// Whether the first picture has votes in its lower part. The first movement
    /// shows the bars, which have no votes.
    has_first_votes: bool,
    columns: Vec<Column>,
}

impl Stitcher {
    /// Creates an image from the first picture.
    pub fn new(first: Bitmap) -> Self {
        let columns = first.width().div_ceil(CELL);
        let last = Frame::new(first.clone());
        let mut stitcher = Self {
            top: 0,
            lowest: None,
            content_end: 0,
            unclear: None,
            is_repetitive: false,
            pixels: first.bytes().to_vec(),
            levels: last.levels.clone(),
            last,
            votes: vec![0; columns * first.height()],
            has_first_votes: false,
            columns: vec![Column::default(); columns],
            first,
        };
        // The upper part shows the start of the content with a header.
        let upper_part = columns * (stitcher.picture_height() / 2);
        stitcher.votes[..upper_part].fill(FINAL);
        stitcher
    }

    /// Returns the current number of rows.
    pub fn height(&self) -> usize {
        self.pixels.len() / self.row_length()
    }

    /// Returns whether rows can be missing because many rows look the same.
    ///
    /// The common content of two pictures shows their position. If the content
    /// also occurs at another position, a fast movement can look like a slow one.
    pub fn can_miss_rows(&self) -> bool {
        self.is_repetitive
    }

    /// Adds the next picture.
    ///
    /// The position can become clear again if the user scrolls back.
    ///
    /// # Errors
    ///
    /// Returns an error if the image cannot become longer. The image stays
    /// complete up to this picture.
    pub fn add(&mut self, image: Bitmap) -> Result<Step, StitchError> {
        if (image.width(), image.height()) != (self.first.width(), self.first.height()) {
            return Err(StitchError::OtherSize);
        }
        let frame = Frame::new(image);
        let is_moving = |column: &Column| column.moving > column.fixed;
        let has_moved = self.columns.iter().any(is_moving);
        let movement = movement(&self.last, &frame, |column| {
            !has_moved || is_moving(&self.columns[column])
        });
        match movement {
            Movement::Same => {
                self.unclear = None;
                self.last = frame;
                Ok(Step::Still)
            }
            // The next comparison still uses the old picture. Otherwise, many
            // small movements would be lost.
            Movement::Small => {
                self.unclear = None;
                Ok(Step::Still)
            }
            Movement::By(shift) => {
                self.unclear = None;
                self.observe_columns(&frame, &shift);
                let old_top = self.top;
                self.top += shift.distance;
                self.content_end = self.content_end.max(shift.content.end);
                self.add_first_votes(&shift.content);
                let is_complete = self.vote(&frame, &shift.content);
                let old = std::mem::replace(&mut self.last, frame);
                let lowest = self.lowest.take().unwrap_or((old.image, old_top));
                self.lowest = Some(lowest).filter(|(_, top)| *top > self.top);
                // One repetition is sufficient for the message.
                self.is_repetitive = self.is_repetitive || self.occurs_again(shift.common_rows());
                is_complete
                    .then_some(Step::Moved)
                    .ok_or(StitchError::TooTall)
            }
            Movement::Unclear(reason) => Ok(Step::Unclear(*self.unclear.get_or_insert(reason))),
        }
    }

    /// Returns the whole image.
    pub fn finish(mut self) -> Bitmap {
        let fixed = self.fixed_columns();
        let moving: Vec<usize> = (0..self.columns.len())
            .filter(|column| !fixed.iter().any(|range| range.contains(column)))
            .collect();
        self.remove_space_below_the_end(&moving);
        // The lower part shows the end of the content with a footer.
        let lowest = match &self.lowest {
            None => Some((&self.last.image, self.top)),
            // Without a footer, all rows of the lowest picture have votes.
            Some((image, top)) => {
                let content_end = self.lowest_content_end(image, &moving);
                (content_end < self.picture_height()).then_some((image, *top))
            }
        };
        if let Some((picture, top)) = lowest {
            copy_lower_part(&mut self.pixels, picture, top, &moving);
        }
        for range in fixed {
            self.continue_background(range);
        }
        let height = self.height();
        Bitmap::new(self.first.width(), height, self.pixels).unwrap_or(self.first)
    }

    fn picture_height(&self) -> usize {
        self.first.height()
    }

    fn row_length(&self) -> usize {
        (self.first.width() * BYTES_PER_PIXEL).max(1)
    }

    /// Returns the number of votes of a row in a picture. A bar that does not
    /// move is usually near an edge, so a row near an edge has few votes.
    fn weight(&self, row: usize) -> u16 {
        let height = self.picture_height();
        let middle = height / 4 + 1;
        let distance = (row + 1).min(height - row).min(middle);
        let share = distance as f32 / middle as f32;
        (share * share * MAX_WEIGHT).ceil() as u16
    }

    /// Gives votes to the rows `content` in the lower part of the first picture.
    fn add_first_votes(&mut self, content: &Range<usize>) {
        if std::mem::replace(&mut self.has_first_votes, true) {
            return;
        }
        let count = self.columns.len();
        for row in content.start.max(self.picture_height() / 2)..content.end {
            let votes = self.weight(row);
            self.votes[row * count..(row + 1) * count].fill(votes);
        }
    }

    /// Adds the last picture to the image. Only the rows `content` have votes,
    /// because the other rows can contain a bar. Returns `false` if the image is
    /// too tall.
    fn vote(&mut self, frame: &Frame, content: &Range<usize>) -> bool {
        let row_length = self.row_length();
        let max_height = MAX_HEIGHT.min(MAX_PIXELS / self.first.width().max(1));
        for row in 0..self.picture_height() {
            // The image starts at the first picture.
            let Ok(target) = usize::try_from(self.top + row as isize) else {
                continue;
            };
            let weight = if content.contains(&row) {
                self.weight(row)
            } else {
                0
            };
            if target >= self.height() {
                if target >= max_height {
                    return false;
                }
                let source = &frame.image.bytes()[row * row_length..(row + 1) * row_length];
                self.pixels.extend_from_slice(source);
                let votes = std::iter::repeat_n(weight, self.columns.len());
                self.votes.extend(votes);
                let levels = row * frame.columns..(row + 1) * frame.columns;
                self.levels.extend_from_slice(&frame.levels[levels]);
                continue;
            }
            if weight == 0 {
                continue;
            }
            for column in 0..self.columns.len() {
                let index = target * self.columns.len() + column;
                let votes = &mut self.votes[index];
                if *votes == FINAL {
                    continue;
                }
                let new = frame.cell(row, column);
                let start = target * row_length + column * CELL_LENGTH;
                let old = &mut self.pixels[start..start + new.len()];
                if *old == *new {
                    *votes = votes.saturating_add(weight).min(FINAL - 1);
                } else if *votes >= weight {
                    *votes -= weight;
                } else {
                    old.copy_from_slice(new);
                    *votes = weight - *votes;
                    self.levels[index] = frame.level(row, column);
                }
            }
        }
        true
    }

    /// Returns whether the rows `common`, which show the position of the last
    /// picture, also occur at another position of the image.
    fn occurs_again(&self, common: Range<usize>) -> bool {
        let frame = &self.last;
        let common = common.start.max(1)..common.end;
        let columns = content_columns(self.first.width());
        // A bar at the side does not move, so it differs at every other position.
        let is_fixed: Vec<bool> = self.columns[..columns]
            .iter()
            .map(|column| column.is_fixed() == Some(true))
            .collect();
        let background = frame.background();
        // Compares some cells of a row of the picture with the image. `top` is
        // the row of the image at which the picture would start.
        let compare = |row: usize, columns: Range<usize>, top: isize| {
            let image_row = row.wrapping_add_signed(top);
            let mut result = Match::Equal;
            for column in columns.filter(|&column| !is_fixed[column]) {
                let index = image_row * frame.columns + column;
                let image = [self.levels[index - frame.columns], self.levels[index]];
                match compare_edges(frame.level_pair(row, column), image, background) {
                    Match::Equal => {}
                    marked @ Match::Marked { .. } if [Match::Equal, marked].contains(&result) => {
                        result = marked;
                    }
                    _ => return Match::Different,
                }
            }
            result
        };
        let edges: Vec<_> = frame
            .edges(common.clone(), columns)
            .filter(|&(_, column)| !is_fixed[column])
            .collect();
        // One edge of each row with content, in different columns.
        let samples: Vec<(usize, usize)> = edges
            .chunk_by(|a, b| a.0 == b.0)
            .enumerate()
            .map(|(index, row)| row[index * 7 % row.len()])
            .collect();

        let is_repetition = |top: isize| {
            let is_above = |row: usize| (row as isize) < 1 - top;
            let is_below = |row: usize| row as isize >= self.height() as isize - top;
            let start = samples.partition_point(|&(row, _)| is_above(row));
            let end = samples.partition_point(|&(row, _)| !is_below(row));
            let count = end - start;
            if count < MIN_ROWS || (count as f32) < MIN_REPEATED_PART * samples.len() as f32 {
                return false;
            }
            let max_different = (MAX_DIFFERENT_ROWS * count as f32) as usize;
            let is_rare = |count: usize| count <= max_different;
            let different_samples = samples[start..end].iter().filter(|&&(row, column)| {
                compare(row, column..column + 1, top) == Match::Different
            });
            // The end of the search after enough differences saves most of the time.
            if !is_rare(different_samples.take(max_different + 1).count()) {
                return false;
            }
            let mut different_rows = 0;
            let mut marks = Marks::default();
            for row in common
                .clone()
                .filter(|&row| !is_above(row) && !is_below(row))
            {
                match compare(row, 0..columns, top) {
                    Match::Equal => {}
                    Match::Marked { is_lighter } => {
                        if !marks.add(is_lighter) {
                            return false;
                        }
                    }
                    Match::Different => different_rows += 1,
                }
                if !is_rare(different_rows) {
                    return false;
                }
            }
            true
        };
        let mut tops = -(common.end as isize)..self.height() as isize;
        tops.any(|top| top != self.top && is_repetition(top))
    }

    /// Records which columns move. A bar at the upper edge or at the lower edge
    /// hides the content of a column, so its rows have no influence.
    fn observe_columns(&mut self, frame: &Frame, shift: &Shift) {
        let height = self.picture_height();
        let middle = height / 4..height * 3 / 4;
        // The first row has a part of the bar above it.
        for row in shift.content.start + 1..shift.content.end {
            // Near one edge, the content is visible only in the other picture.
            let old_row = row.wrapping_add_signed(shift.distance);
            let new_row = row.wrapping_add_signed(-shift.distance);
            let (picture, other, moved_row) = if shift.content.contains(&old_row) {
                (frame, &self.last, old_row)
            } else {
                (&self.last, frame, new_row)
            };
            if !shift.content.contains(&moved_row) {
                continue;
            }
            for (index, column) in self.columns.iter_mut().enumerate() {
                let cell = picture.cell(row, index);
                if cell == picture.cell(row - 1, index) {
                    continue;
                }
                let stayed = cell == other.cell(row, index);
                let moved = cell == other.cell(moved_row, index);
                if moved && !stayed {
                    column.moving += 1;
                } else if stayed && !moved {
                    column.fixed += 1;
                    if middle.contains(&row) {
                        let (first, last) = column.fixed_rows.unwrap_or((row, row));
                        column.fixed_rows = Some((first.min(row), last.max(row)));
                    }
                }
            }
        }
    }

    /// Returns the columns of the bars at the left edge and at the right edge.
    fn fixed_columns(&self) -> Vec<Range<usize>> {
        let count = self.columns.len();
        let left = self.fixed_length(0..count);
        let right = self.fixed_length((0..count).rev());
        // Without a moving column, both bars would be the whole picture.
        if left + right > count {
            return Vec::new();
        }
        [0..left, count - right..count]
            .into_iter()
            .filter(|range| !range.is_empty())
            .collect()
    }

    /// Returns the number of columns in the bar at the start of `order`.
    fn fixed_length(&self, order: impl Iterator<Item = usize>) -> usize {
        let columns = order
            .map(|index| self.columns[index])
            .take_while(|column| column.is_fixed() != Some(false));
        let mut length = 0;
        let mut rows: Option<(usize, usize)> = None;
        for (index, column) in columns.enumerate() {
            // The space beside a text in the bar has no content.
            if column.is_fixed().is_none() {
                continue;
            }
            length = index + 1;
            if let Some((first, last)) = column.fixed_rows {
                rows = Some(rows.map_or((first, last), |(a, b)| (a.min(first), b.max(last))));
            }
        }
        // A floating button is not as high as a side bar.
        let is_high = rows.is_some_and(|(first, last)| last - first >= self.picture_height() / 4);
        if is_high { length } else { 0 }
    }

    /// Shows a bar at the side only once. Below the first picture, each column
    /// of pixels gets its most frequent color.
    fn continue_background(&mut self, columns: Range<usize>) {
        let row_length = self.row_length();
        let first = self.first.bytes();
        let end = (columns.end * CELL).min(self.first.width());
        for x in columns.start * CELL..end {
            let start = x * BYTES_PER_PIXEL;
            let pixel = |row: &[u8]| [row[start], row[start + 1], row[start + 2], row[start + 3]];
            let mut colors: Vec<_> = first.chunks_exact(row_length).map(pixel).collect();
            let source = colors.clone();
            colors.sort_unstable();
            let background = colors
                .chunk_by(|a, b| a == b)
                .max_by_key(|equal| equal.len())
                .map_or([0; BYTES_PER_PIXEL], |equal| equal[0]);
            let colors = source.into_iter().chain(std::iter::repeat(background));
            for (row, color) in self.pixels.chunks_exact_mut(row_length).zip(colors) {
                row[start..start + BYTES_PER_PIXEL].copy_from_slice(&color);
            }
        }
    }

    /// Returns the number of rows above the bar at the lower edge of the lowest
    /// picture. The bar can appear during the capture, so [`Self::content_end`] can
    /// be too large. The last picture also shows the bar.
    fn lowest_content_end(&self, lowest: &Bitmap, columns: &[usize]) -> usize {
        let content = content_columns(self.first.width());
        let columns = || columns.iter().filter(|column| **column < content);
        let row_length = self.row_length();
        let pictures = [lowest, &self.last.image].map(|image| image.bytes());
        let [rows, last_rows] = pictures.map(|bytes| bytes.chunks_exact(row_length).rev());
        let is_equal = |(row, last_row): &(&[u8], &[u8])| {
            columns().all(|column| {
                let cell = column * CELL_LENGTH..(column + 1) * CELL_LENGTH;
                row[cell.clone()] == last_row[cell]
            })
        };
        let equal = rows.zip(last_rows).take_while(is_equal).count();
        self.content_end.min(self.picture_height() - equal)
    }

    /// Removes the space below the end of the content. macOS moves the content too
    /// far at the end of a page, and then it returns.
    fn remove_space_below_the_end(&mut self, columns: &[usize]) {
        let Some((lowest, lowest_top)) = &self.lowest else {
            return;
        };
        let row_length = self.row_length();
        // The rows that only the pictures below the last one show. In the image, rows
        // without votes can contain the bar at the lower edge of an earlier picture.
        let end = self.lowest_content_end(lowest, columns);
        // If the lowest picture shows space, both pictures show the end of the content.
        // The different rows then are at least as high as the movement.
        let Some(start) = end.checked_sub(lowest_top.abs_diff(self.top)) else {
            return;
        };
        let space = &lowest.bytes()[start * row_length..end * row_length];
        // The scrollbar is visible during the movement.
        let content = content_columns(self.first.width());
        let columns = || columns.iter().filter(|column| **column < content);
        let mut pixels = space.chunks_exact(row_length).flat_map(|row| {
            columns().flat_map(|column| {
                let start = column * CELL_LENGTH;
                let (pixels, _) = row[start..start + CELL_LENGTH].as_chunks::<BYTES_PER_PIXEL>();
                pixels
            })
        });
        let first = pixels.next();
        if pixels.all(|pixel| Some(pixel) == first) {
            let end = self.top + self.picture_height() as isize;
            let end = usize::try_from(end).unwrap_or_default() * row_length;
            self.pixels.truncate(end);
            self.lowest = None;
        }
    }
}

/// Copies the lower half of a picture, which starts at the row `top` of the image.
fn copy_lower_part(image: &mut [u8], picture: &Bitmap, top: isize, columns: &[usize]) {
    let row_length = (picture.width() * BYTES_PER_PIXEL).max(1);
    let rows = picture.bytes().chunks_exact(row_length).enumerate();
    for (row, source) in rows.skip(picture.height() / 2) {
        let target = usize::try_from(top + row as isize).ok();
        // The image has a largest height.
        let Some(target) = target.and_then(|row| image.chunks_exact_mut(row_length).nth(row))
        else {
            continue;
        };
        for column in columns {
            let start = column * CELL_LENGTH;
            let cell = start..(start + CELL_LENGTH).min(row_length);
            target[cell.clone()].copy_from_slice(&source[cell]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::rect;

    const WIDTH: usize = 160;
    const HEIGHT: usize = 120;
    const PAPER: [u8; 4] = [250, 250, 250, 255];
    const INK: [u8; 4] = [40, 30, 20, 255];
    /// The height of a line of text with the space below it.
    const LINE: usize = 12;

    /// Draws a rectangle.
    fn paint(image: &mut Bitmap, x: usize, y: usize, width: usize, height: usize, color: [u8; 4]) {
        let stride = image.width() * 4;
        for row in image.bytes_mut().chunks_mut(stride).skip(y).take(height) {
            for pixel in row[x * 4..(x + width) * 4].chunks_mut(4) {
                pixel.copy_from_slice(&color);
            }
        }
    }

    /// Draws marks that look like a line of text. The seed selects the marks.
    fn write(image: &mut Bitmap, x: usize, y: usize, width: usize, seed: usize) {
        let mut value = seed as u32 * 2_654_435 + 12_345;
        for column in (x..x + width - 3).step_by(4) {
            for part in 0..4 {
                value = value.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                if value >> 30 != 0 {
                    paint(image, column, y + 2 * part, 1 + part % 3, 2, INK);
                }
            }
        }
    }

    /// Creates a page in which every line has another text.
    fn page(lines: usize) -> Bitmap {
        let mut page = Bitmap::filled(WIDTH, lines * LINE, PAPER);
        for line in 0..lines {
            // Some paragraphs end early, and some lines are empty.
            let width = [WIDTH - 24, 90, WIDTH - 24, 40, 0][line * 7 % 5];
            if width > 0 {
                write(&mut page, 8, line * LINE + 2, width, line + 1);
            }
        }
        page
    }

    fn part(page: &Bitmap, top: usize, height: usize) -> Bitmap {
        page.cropped(rect(0., top as f32, WIDTH as f32, height as f32))
    }

    /// Joins the pictures of a page at several positions. `cover` draws the
    /// parts that do not move.
    fn join(page: &Bitmap, tops: &[usize], cover: impl Fn(&mut Bitmap, usize)) -> Bitmap {
        let mut pictures = tops.iter().map(|&top| {
            let mut picture = part(page, top, HEIGHT);
            cover(&mut picture, top);
            picture
        });
        let mut stitcher = Stitcher::new(pictures.next().unwrap());
        for picture in pictures {
            let step = stitcher.add(picture).unwrap();
            assert!(matches!(step, Step::Still | Step::Moved), "{step:?}");
        }
        stitcher.finish()
    }

    /// Fails with the position of the first difference.
    fn assert_same(result: &Bitmap, expected: &Bitmap) {
        assert_eq!(
            (result.width(), result.height()),
            (expected.width(), expected.height())
        );
        let rows = result.bytes().chunks(WIDTH * 4);
        let different: Vec<usize> = rows
            .zip(expected.bytes().chunks(WIDTH * 4))
            .enumerate()
            .filter_map(|(row, (a, b))| (a != b).then_some(row))
            .collect();
        assert!(different.is_empty(), "the rows {different:?} are different");
    }

    /// The positions of a user who scrolls with changing speed.
    const TOPS: [usize; 14] = [0, 1, 4, 11, 30, 61, 100, 101, 101, 160, 219, 220, 260, 300];

    #[test]
    fn irregular_movements_create_the_whole_page() {
        let page = page(60);
        let result = join(&page, &TOPS, |_, _| {});
        assert_same(&result, &part(&page, 0, 300 + HEIGHT));
    }

    #[test]
    fn one_picture_is_the_whole_image() {
        let page = page(60);
        assert_same(&join(&page, &[24, 24], |_, _| {}), &part(&page, 24, HEIGHT));
    }

    #[test]
    fn fixed_bars_occur_only_once() {
        let page = page(60);
        let header = |image: &mut Bitmap, y| {
            paint(image, 0, y, WIDTH, 18, [200, 90, 10, 255]);
            write(image, 10, y + 4, 80, 901);
        };
        let footer = |image: &mut Bitmap, y| {
            paint(image, 0, y, WIDTH, 14, [90, 200, 10, 255]);
            write(image, 30, y + 3, 80, 902);
        };
        // The bars hide a part of the common content, so the movements are smaller.
        let tops = [
            0, 1, 4, 11, 30, 61, 100, 101, 101, 141, 180, 220, 221, 260, 300,
        ];
        let result = join(&page, &tops, |image, _| {
            header(image, 0);
            footer(image, HEIGHT - 14);
        });
        let mut expected = part(&page, 0, 300 + HEIGHT);
        header(&mut expected, 0);
        footer(&mut expected, 300 + HEIGHT - 14);
        assert_same(&result, &expected);
    }

    #[test]
    fn a_scrollbar_and_a_floating_button_leave_no_marks() {
        let page = page(60);
        let tops: Vec<usize> = (0..=300).step_by(12).chain([300]).collect();
        let last = tops.len() - 1;
        let count = std::cell::Cell::new(0);
        let result = join(&page, &tops, |image, top| {
            let index = count.replace(count.get() + 1);
            // The scrollbar is visible only while the content moves.
            if index > 0 && index < last {
                let thumb = top * HEIGHT / page.height();
                paint(image, WIDTH - 6, thumb, 5, 20, [120, 120, 120, 255]);
            }
            paint(image, 130, 80, 16, 16, [0, 0, 220, 255]);
        });
        let mut expected = part(&page, 0, 300 + HEIGHT);
        paint(&mut expected, 130, 300 + 80, 16, 16, [0, 0, 220, 255]);
        assert_same(&result, &expected);
    }

    #[test]
    fn a_fixed_side_bar_occurs_only_once() {
        let mut page = page(60);
        let height = page.height();
        paint(&mut page, 0, 0, 40, height, [230, 220, 210, 255]);
        let result = join(&page, &TOPS, |image, _| {
            for line in 0..9 {
                write(image, 4, line * LINE + 3, 30, 500 + line);
            }
        });
        let mut expected = part(&page, 0, 300 + HEIGHT);
        for line in 0..9 {
            write(&mut expected, 4, line * LINE + 3, 30, 500 + line);
        }
        assert_same(&result, &expected);
    }

    #[test]
    fn a_fixed_side_bar_can_have_lines_with_different_lengths() {
        let mut page = page(60);
        let height = page.height();
        paint(&mut page, 0, 0, 64, height, [230, 220, 210, 255]);
        // The longest line is near the lower edge.
        let cover = |image: &mut Bitmap| {
            for (line, width) in [16, 20, 16, 12, 16, 20, 16, 12, 40].into_iter().enumerate() {
                paint(image, 8, line * LINE + 3, 4, 4, INK);
                write(image, 20, line * LINE + 3, width, 500 + line);
            }
        };
        for tops in [&[0, 10, 30][..], &[0, 30, 75, 110]] {
            let result = join(&page, tops, |image, _| cover(image));
            let mut expected = part(&page, 0, tops[tops.len() - 1] + HEIGHT);
            cover(&mut expected);
            assert_same(&result, &expected);
        }
    }

    /// Joins pictures with a header and a footer. The parts `movements` of the
    /// visible height limit each movement. Returns the number of wrong images
    /// and the number of images.
    fn join_with_bars(
        contents: &[Content],
        (header, footer): (usize, usize),
        movements: Range<usize>,
    ) -> (Vec<String>, usize) {
        let cover = |image: &mut Bitmap| {
            let height = image.height();
            paint(image, 0, 0, WIDTH, header, [200, 90, 10, 255]);
            paint(image, 0, height - footer, WIDTH, footer, [90, 200, 10, 255]);
        };
        let visible = HEIGHT - header - footer;
        let (mut errors, mut count) = (Vec::new(), 0);
        for (content, seed) in contents
            .iter()
            .flat_map(|content| (0..30).map(move |seed| (*content, seed)))
        {
            let page = similar_rows(content, seed);
            let mut random = random(seed + 2_000);
            let picture = |top: usize| {
                let mut picture = part(&page, top, HEIGHT);
                cover(&mut picture);
                picture
            };
            let mut top = 0;
            let mut stitcher = Stitcher::new(picture(top));
            for _ in 0..8 {
                let next = top + random(movements.clone()) * visible / 100;
                // The user returns if the position is not clear.
                match stitcher.add(picture(next)).unwrap() {
                    Step::Moved => top = next,
                    _ => assert_eq!(stitcher.add(picture(top)), Ok(Step::Still)),
                }
            }
            let mut expected = part(&page, 0, top + HEIGHT);
            cover(&mut expected);
            let result = stitcher.finish();
            count += 1;
            if result != expected {
                errors.push(format!("{content:?} {seed} {top}"));
            }
        }
        (errors, count)
    }

    #[test]
    fn a_footer_does_not_hide_the_content_after_large_movements() {
        let (errors, count) = join_with_bars(&DIFFERENT_ROWS, (0, 22), 35..51);
        assert!(errors.is_empty(), "{} of {count}: {errors:?}", errors.len());
    }

    #[test]
    fn high_bars_leave_no_marks() {
        let (errors, count) = join_with_bars(&DIFFERENT_ROWS, (36, 18), 1..41);
        assert!(errors.is_empty(), "{} of {count}: {errors:?}", errors.len());
    }

    /// Draws a translucent bar with a text. The blurred content is visible
    /// through the bar.
    fn paint_translucent_bar(image: &mut Bitmap, rows: Range<usize>) {
        let source = image.clone();
        let color = |row: usize, x: usize| {
            let start = (row * WIDTH + x) * 4;
            &source.bytes()[start..start + 4]
        };
        for row in rows.clone() {
            for x in 0..WIDTH {
                let near_rows = row.saturating_sub(4)..(row + 5).min(source.height());
                let near = || {
                    let columns = x.saturating_sub(6)..(x + 7).min(WIDTH);
                    near_rows
                        .clone()
                        .flat_map(move |row| columns.clone().map(move |x| (row, x)))
                };
                let count = near().count();
                let mut mixed = [255; 4];
                for (channel, value) in mixed[..3].iter_mut().enumerate() {
                    let sum: usize = near()
                        .map(|(row, x)| usize::from(color(row, x)[channel]))
                        .sum();
                    // The opacity of the white bar is 80 %.
                    *value = ((4 * 255 + sum / count) / 5) as u8;
                }
                paint(image, x, row, 1, 1, mixed);
            }
        }
        write(image, 50, rows.start + 5, 60, 900);
    }

    #[test]
    fn a_translucent_bar_occurs_only_once() {
        const HEADER: Range<usize> = 0..22;
        const FOOTER: Range<usize> = HEIGHT - 16..HEIGHT;
        // The largest movement is a quarter of the height.
        const IRREGULAR: [usize; 12] = [0, 1, 4, 11, 30, 60, 90, 91, 91, 118, 140, 170];
        // Many pictures show the bars above the same rows.
        let mut repeated = vec![0, 30, 60, 90];
        repeated.extend([97, 90].repeat(12));
        repeated.push(120);
        let page = page(60);
        let bars = [&[HEADER][..], &[FOOTER], &[HEADER, FOOTER]];
        let cases = bars.map(|bars| [(bars, &IRREGULAR[..]), (bars, &repeated)]);
        for (bars, tops) in cases.into_iter().flatten() {
            let cover = |picture: &mut Bitmap| {
                for rows in bars {
                    paint_translucent_bar(picture, rows.clone());
                }
            };
            let result = join(&page, tops, |picture, _| cover(picture));

            // The first picture shows the header, and the last picture shows the
            // footer.
            let last_top = tops[tops.len() - 1];
            let mut expected = part(&page, 0, last_top + HEIGHT);
            for (top, rows) in [(0, 0..HEIGHT / 2), (last_top, HEIGHT / 2..HEIGHT)] {
                let mut picture = part(&page, top, HEIGHT);
                cover(&mut picture);
                let bytes =
                    |start: usize| (start + rows.start) * WIDTH * 4..(start + rows.end) * WIDTH * 4;
                expected.bytes_mut()[bytes(top)].copy_from_slice(&picture.bytes()[bytes(0)]);
            }
            assert_same(&result, &expected);
        }
    }

    #[test]
    fn small_movements_below_a_header_leave_no_marks() {
        // Most pictures show the rows below the header, and one picture shows the
        // content of the rows.
        let page = page(60);
        let header = |image: &mut Bitmap, _| paint(image, 0, 0, WIDTH, 24, [200, 90, 10, 255]);
        let tops = [0, 45, 47, 48, 50, 51, 53, 54, 56, 90, 120];
        let result = join(&page, &tops, header);
        let mut expected = part(&page, 0, 120 + HEIGHT);
        header(&mut expected, 0);
        assert_same(&result, &expected);
    }

    /// Creates a table in which only the numbers of the rows are different.
    fn table(has_numbers: bool) -> Bitmap {
        let mut table = Bitmap::filled(WIDTH, 60 * LINE, PAPER);
        for line in 0..60 {
            write(&mut table, 40, line * LINE + 2, 100, 7);
            if has_numbers {
                write(&mut table, 8, line * LINE + 2, 20, line + 1);
            }
        }
        table
    }

    #[test]
    fn small_differences_make_a_repetition_clear() {
        let table = table(true);
        let result = join(&table, &TOPS, |_, _| {});
        assert_same(&result, &part(&table, 0, 300 + HEIGHT));
    }

    #[test]
    fn the_position_in_an_exact_repetition_is_unclear() {
        let table = table(false);
        let mut stitcher = Stitcher::new(part(&table, 0, HEIGHT));
        let step = stitcher.add(part(&table, 5, HEIGHT));
        assert_eq!(step, Ok(Step::Unclear(Unclear::Repetition)));
        assert_same(&stitcher.finish(), &part(&table, 0, HEIGHT));
    }

    #[test]
    fn a_return_makes_the_position_clear() {
        let page = page(60);
        let mut stitcher = Stitcher::new(part(&page, 0, HEIGHT));
        stitcher.add(part(&page, 40, HEIGHT)).unwrap();
        for top in [400, 430, 460, 490, 400, 300, 200] {
            let step = stitcher.add(part(&page, top, HEIGHT));
            assert_eq!(step, Ok(Step::Unclear(Unclear::NoOverlap)));
        }
        assert_eq!(stitcher.add(part(&page, 80, HEIGHT)), Ok(Step::Moved));
        let step = stitcher.add(part(&page, 500, HEIGHT));
        assert_eq!(step, Ok(Step::Unclear(Unclear::NoOverlap)));
        // The last picture with a position is also clear.
        assert_eq!(stitcher.add(part(&page, 80, HEIGHT)), Ok(Step::Still));
        assert_same(&stitcher.finish(), &part(&page, 0, 80 + HEIGHT));
    }

    #[test]
    fn a_fast_movement_of_a_small_part_is_unclear() {
        // Only the right quarter moves.
        let page = page(100);
        let picture = |top: usize| {
            let mut picture = part(&page, 0, HEIGHT);
            let moved = part(&page, top, HEIGHT);
            let rows = picture.bytes_mut().chunks_mut(WIDTH * 4);
            for (row, moved) in rows.zip(moved.bytes().chunks(WIDTH * 4)) {
                row[WIDTH * 3..].copy_from_slice(&moved[WIDTH * 3..]);
            }
            picture
        };
        let mut stitcher = Stitcher::new(picture(0));
        for top in [500, 510, 520, 530] {
            let step = stitcher.add(picture(top));
            assert_eq!(step, Ok(Step::Unclear(Unclear::NoOverlap)), "{top}");
        }
    }

    /// Replaces some rows of a page that stays with a part of `page`.
    fn with_moving_rows(page: &Bitmap, rows: Range<usize>, top: usize) -> Bitmap {
        let mut picture = part(&self::page(60), 0, HEIGHT);
        let content = part(page, top, rows.len());
        let bytes = rows.start * WIDTH * 4..rows.end * WIDTH * 4;
        picture.bytes_mut()[bytes].copy_from_slice(content.bytes());
        picture
    }

    #[test]
    fn a_fast_movement_of_few_rows_is_unclear() {
        // The other rows of the picture stay, for example in a window with a small
        // list.
        for content in DIFFERENT_ROWS {
            let page = similar_rows(content, 1);
            for rows in [40..80, 0..36, 80..104] {
                let mut stitcher = Stitcher::new(with_moving_rows(&page, rows.clone(), 0));
                for top in [500, 500, 507] {
                    let step = stitcher.add(with_moving_rows(&page, rows.clone(), top));
                    let is_unclear = matches!(step, Ok(Step::Unclear(_)));
                    assert!(is_unclear, "{content:?} {rows:?} {top}: {step:?}");
                }
                let step = stitcher.add(with_moving_rows(&page, rows.clone(), 0));
                assert_eq!(step, Ok(Step::Still));
            }
        }
    }

    #[test]
    fn a_small_progress_indicator_does_not_hide_the_position() {
        const TALL: usize = 300;
        let first = part(&page(60), 0, TALL);
        let rotation = |picture: &mut Bitmap, index: usize| {
            for step in 0..3 {
                let is_dark = (step + index).is_multiple_of(3);
                let color = if is_dark { INK } else { PAPER };
                paint(picture, 130, 10 + 5 * step, 16, 5, color);
            }
        };
        let bar = |picture: &mut Bitmap, index: usize| {
            paint(picture, 20, TALL - 10, 6 * index, 3, INK);
        };
        for draw in [&rotation as &dyn Fn(&mut Bitmap, usize), &bar] {
            let picture = |index: usize| {
                let mut picture = first.clone();
                draw(&mut picture, index);
                picture
            };
            let mut stitcher = Stitcher::new(picture(0));
            for index in 1..20 {
                assert_eq!(stitcher.add(picture(index)), Ok(Step::Still), "{index}");
            }
        }
    }

    #[test]
    fn an_area_without_content_has_its_own_reason() {
        // The space between two texts is higher than the area. The second text
        // is short, and a side bar with content stays.
        let mut page = Bitmap::filled(WIDTH, 600, PAPER);
        for line in 0..8 {
            write(&mut page, 48, line * LINE + 2, 80, line + 1);
        }
        paint(&mut page, 48, 300, 80, 1, INK);
        write(&mut page, 48, 310, 80, 20);
        let picture = |top: usize| {
            let mut picture = part(&page, top, HEIGHT);
            for line in 0..9 {
                write(&mut picture, 4, line * LINE + 3, 30, 500 + line);
            }
            picture
        };
        let mut stitcher = Stitcher::new(picture(0));
        let steps: Vec<Step> = (1..15)
            .map(|step| stitcher.add(picture(20 * step)).unwrap())
            .collect();
        let count = steps
            .iter()
            .take_while(|step| **step == Step::Moved)
            .count();
        assert!(count >= 3, "{steps:?}");
        assert_eq!(
            steps[count..],
            vec![Step::Unclear(Unclear::Empty); 14 - count]
        );
    }

    /// The content of a page with rows that look alike.
    #[derive(Clone, Copy, Debug)]
    enum Content {
        /// Only the numbers are different.
        Table,
        /// Each row has an icon, a name, and one of three types.
        Files,
        /// Each row has a time and one of four messages.
        Log,
        /// Each card has another title, and the same frame, picture, and text.
        Cards,
        Text,
        /// Most rows are equal, and few rows have a note.
        SparseTable,
        /// Most rows have the same message.
        EqualLog,
    }

    /// Returns different numbers for each seed.
    fn random(seed: u32) -> impl FnMut(Range<usize>) -> usize {
        let mut value = seed;
        move |range| {
            value = value.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            range.start + (value >> 16) as usize % range.len()
        }
    }

    /// Creates a page with 100 lines.
    fn similar_rows(content: Content, seed: u32) -> Bitmap {
        let mut random = random(seed);
        let mut page = Bitmap::filled(WIDTH, 100 * LINE, PAPER);
        for line in 0..100 {
            let y = line * LINE + 2;
            let mut write = |x, width, seed| write(&mut page, x, y, width, seed);
            match content {
                Content::Table => {
                    write(8, 20, 100 + line);
                    write(40, 100, 7);
                }
                Content::Files => {
                    write(16, random(20..70), random(300..1_600));
                    write(100, 30, random(1..4));
                    paint(&mut page, 4, y, 8, 8, [200, 120, 30, 255]);
                }
                Content::Log => {
                    write(4, 24, 1);
                    write(28, 12, 100 + line);
                    write(48, 90, random(1..5));
                }
                // The title has two lines.
                Content::Cards => match line % 4 {
                    0 => write(44, 90, random(300..1_600)),
                    1 => write(44, random(20..90), random(300..1_600)),
                    2 => {
                        write(44, 90, 3);
                        paint(&mut page, 8, y - LINE, 28, 20, [180, 170, 160, 255]);
                    }
                    _ => paint(&mut page, 0, y, WIDTH, 2, INK),
                },
                Content::Text => write(8, random(40..140), random(300..1_600)),
                Content::SparseTable => {
                    write(8, 40, 1);
                    if random(0..6) == 0 {
                        write(80, 50, random(300..1_600));
                    }
                    paint(&mut page, 0, y + 9, WIDTH, 1, [225, 225, 225, 255]);
                }
                Content::EqualLog => match random(0..9) {
                    0 => write(4, 140, random(300..1_600)),
                    _ => write(4, 100, 1),
                },
            }
        }
        page
    }

    /// The images of several pages.
    #[derive(Debug, Default)]
    struct Images {
        /// The images with missing rows between other rows and without a message.
        gaps: Vec<String>,
        /// The images with missing rows at the end and without a message.
        short: Vec<String>,
        /// The number of images that end at the last clear position.
        lost: usize,
        /// The number of images with possibly missing rows.
        uncertain: usize,
    }

    /// Scrolls 12 pages for each content. `jump` returns the number of the
    /// movement that is higher than the area.
    fn scroll_similar_rows(contents: &[Content], jump: impl Fn(u32) -> Option<usize>) -> Images {
        let mut images = Images::default();
        for (content, seed) in contents
            .iter()
            .flat_map(|content| (0..12).map(move |seed| (*content, seed)))
        {
            let page = similar_rows(content, seed);
            let mut random = random(seed + 1_000);
            let mut top = 0;
            let mut stitcher = Stitcher::new(part(&page, top, HEIGHT));
            let mut is_unclear = false;
            for index in 0..12 {
                top += if jump(seed) == Some(index) {
                    random(HEIGHT..2 * HEIGHT)
                } else {
                    random(1..HEIGHT / 2)
                };
                let step = stitcher.add(part(&page, top, HEIGHT)).unwrap();
                is_unclear = matches!(step, Step::Unclear(_));
            }
            let is_uncertain = stitcher.can_miss_rows();
            let image = stitcher.finish();
            let is_part = image.bytes() == part(&page, 0, image.height()).bytes();
            let end = top + HEIGHT;
            let text = format!("{content:?} {seed}: {} of {end} rows", image.height());
            if is_uncertain {
                images.uncertain += 1;
            } else if !is_part {
                images.gaps.push(text);
            } else if !is_unclear && image.height() != end {
                images.short.push(text);
            }
            images.lost += usize::from(is_unclear);
        }
        images
    }

    /// Pages in which a part of the size of the area occurs only once.
    const DIFFERENT_ROWS: [Content; 5] = [
        Content::Table,
        Content::Files,
        Content::Log,
        Content::Cards,
        Content::Text,
    ];
    /// Pages in which a part of the size of the area can occur again.
    const EQUAL_ROWS: [Content; 2] = [Content::SparseTable, Content::EqualLog];

    #[test]
    fn a_fast_movement_never_creates_an_image_with_a_gap() {
        let images = scroll_similar_rows(&DIFFERENT_ROWS, |seed| Some(1 + seed as usize % 6));
        assert!(
            images.gaps.is_empty() && images.short.is_empty(),
            "{images:#?}"
        );
        assert_eq!((images.lost, images.uncertain), (60, 0));
    }

    #[test]
    fn slow_movements_create_the_whole_page_with_similar_rows() {
        let images = scroll_similar_rows(&DIFFERENT_ROWS, |_| None);
        assert!(
            images.gaps.is_empty() && images.short.is_empty(),
            "{images:#?}"
        );
        assert_eq!((images.lost, images.uncertain), (0, 0));
    }

    #[test]
    fn a_gap_between_equal_rows_causes_a_message() {
        let images = scroll_similar_rows(&EQUAL_ROWS, |seed| Some(1 + seed as usize % 6));
        // A line that changes can look like an animation, so the end of an image
        // can be missing.
        assert!(images.gaps.is_empty(), "{images:#?}");
        assert!(images.uncertain > 0, "{images:#?}");
    }

    #[test]
    fn equal_rows_beside_a_fixed_bar_cause_a_message() {
        const BAR: usize = 48;
        let messages = [false, true].map(|has_bar| {
            let images = (0..12).filter(|seed| {
                let page = similar_rows(Content::SparseTable, *seed);
                let picture = |top| {
                    let mut picture = part(&page, top, HEIGHT);
                    if has_bar {
                        paint(&mut picture, 0, 0, BAR, HEIGHT, [245, 240, 235, 255]);
                        for line in 0..HEIGHT / LINE {
                            write(&mut picture, 8, line * LINE + 2, 32, 500 + line);
                        }
                    }
                    picture
                };
                let mut random = random(seed + 1_000);
                let mut top = 0;
                let mut stitcher = Stitcher::new(picture(top));
                for index in 0..12 {
                    let is_jump = index == 1 + seed % 6;
                    top += random(if is_jump {
                        HEIGHT..2 * HEIGHT
                    } else {
                        1..HEIGHT / 2
                    });
                    stitcher.add(picture(top)).unwrap();
                }
                stitcher.can_miss_rows()
            });
            images.count()
        });
        assert!(
            messages[0] > 0 && messages[1] >= messages[0],
            "{messages:?}"
        );
    }

    #[test]
    fn the_title_of_a_large_post_shows_the_position() {
        // Each post has a title with one line and the same 24 other lines. The
        // title has about 4 % of the rows with content.
        const POST: usize = 25 * LINE;
        const TALL: usize = POST * 3 / 2;
        let mut page = Bitmap::filled(WIDTH, 8 * POST, PAPER);
        for line in 0..8 * 25 {
            let text = if line % 25 == 0 {
                900 + line
            } else {
                line % 25
            };
            write(&mut page, 8, line * LINE + 2, 130, text);
        }
        for start in [0, 100, 200] {
            for movement in [10, 40, 90, 150] {
                // Except for the titles, the pictures match with a smaller distance.
                for distance in [POST + movement, POST - movement] {
                    let mut stitcher = Stitcher::new(part(&page, start, TALL));
                    let step = stitcher.add(part(&page, start + distance, TALL));
                    let is_unclear = matches!(step, Ok(Step::Unclear(_)));
                    // A movement by at most half of the height is clear.
                    let is_short = distance <= TALL / 2;
                    assert_eq!(is_unclear, !is_short, "{start} {distance}: {step:?}");
                    let image = stitcher.finish();
                    assert_same(&image, &part(&page, start, image.height()));
                }
            }
        }
    }

    /// Makes the background of some rows darker.
    fn mark(picture: &mut Bitmap, rows: Range<usize>, percent: usize) {
        let bytes = picture.bytes_mut().chunks_mut(WIDTH * 4);
        for value in bytes.skip(rows.start).take(rows.len()).flatten() {
            *value = (usize::from(*value) * (100 - percent) / 100) as u8;
        }
    }

    #[test]
    fn a_mark_below_the_pointer_does_not_hide_the_position() {
        const TALL: usize = 400;
        const POINTER: usize = 200;
        let page = page(100);
        for percent in [3, 8, 12] {
            let picture = |top: usize| {
                let mut picture = part(&page, top, TALL);
                let line = (top + POINTER) / LINE * LINE - top;
                mark(&mut picture, line..line + LINE, percent);
                picture
            };
            let mut stitcher = Stitcher::new(picture(0));
            for step in 1..20 {
                let result = stitcher.add(picture(step * 30));
                assert_eq!(result, Ok(Step::Moved), "{percent} {step}");
            }
            assert_eq!(stitcher.height(), 19 * 30 + TALL);
        }
    }

    #[test]
    fn a_small_text_that_changes_in_a_footer_does_not_hide_the_position() {
        const TALL: usize = 400;
        const FOOTER: usize = 24;
        const DIGITS: [u8; 4] = [130, 130, 130, 255];
        let page = similar_rows(Content::Table, 1);
        let picture = |step: u32| {
            let mut picture = part(&page, step as usize * 10, TALL);
            let top = TALL - FOOTER;
            paint(&mut picture, 0, top, WIDTH, FOOTER, [235, 235, 235, 255]);
            write(&mut picture, 8, top + 8, 60, 901);
            // A line number with pale digits changes with each movement.
            let mut random = random(300 + step);
            for x in (88..136).step_by(6) {
                let (y, height) = (random(4..7), random(3..9));
                paint(&mut picture, x, top + y, random(2..6), height, DIGITS);
            }
            picture
        };
        let mut stitcher = Stitcher::new(picture(0));
        for step in 1..20 {
            assert_eq!(stitcher.add(picture(step)), Ok(Step::Moved), "{step}");
        }
        assert_eq!(stitcher.height(), 19 * 10 + TALL);
    }

    #[test]
    fn a_pale_text_in_some_equal_rows_is_not_a_mark() {
        const TALL: usize = 240;
        const TEXT: [u8; 4] = [197, 195, 192, 255];
        for seed in 0..60 {
            let mut random = random(seed);
            let mut page = Bitmap::filled(WIDTH, 100 * LINE, PAPER);
            for line in 0..100 {
                if random(0..3) == 0 {
                    write(&mut page, 80, line * LINE + 2, 50, random(300..1_600));
                }
            }
            // The equal texts at the start of the rows are not pale.
            for pixel in page.bytes_mut().as_chunks_mut::<4>().0 {
                if *pixel == INK {
                    *pixel = TEXT;
                }
            }
            for line in 0..100 {
                write(&mut page, 8, line * LINE + 2, 40, 1);
            }
            let picture = |top: usize| part(&page, top, TALL);

            let distance = random(5..75);
            let mut stitcher = Stitcher::new(picture(0));
            for step in 1..6 {
                let result = stitcher.add(picture(step * distance));
                assert_eq!(result, Ok(Step::Moved), "{seed} {distance} {step}");
            }

            // A movement by more than half of the height is not a smaller one.
            let mut stitcher = Stitcher::new(picture(0));
            for top in [20, 45] {
                assert_eq!(stitcher.add(picture(top)), Ok(Step::Moved), "{seed} {top}");
            }
            let top = 45 + random(TALL / 2..3 * TALL / 2);
            let result = stitcher.add(picture(top)).unwrap();
            let is_correct = result != Step::Moved || stitcher.height() == top + TALL;
            assert!(is_correct || stitcher.can_miss_rows(), "{seed} {top}");
        }
    }

    #[test]
    fn a_mark_that_appears_or_disappears_is_not_a_movement() {
        const TALL: usize = 400;
        let picture = part(&page(100), 0, TALL);
        for (percent, height) in [(2, 60), (8, 60), (8, 90), (8, 130), (12, 130)] {
            let mut marked = picture.clone();
            mark(&mut marked, 120..120 + height, percent);
            let mut stitcher = Stitcher::new(picture.clone());
            for picture in [&marked, &picture, &marked, &picture] {
                let step = stitcher.add(picture.clone());
                assert_eq!(step, Ok(Step::Still), "{percent} {height}");
            }
        }
    }

    #[test]
    fn a_return_does_not_change_the_image() {
        let page = page(60);
        let tops = [30, 60, 90, 50, 10, 0, 45, 100, 140, 100];
        let result = join(&page, &tops, |_, _| {});
        // The image starts at the first picture.
        assert_same(&result, &part(&page, 30, 110 + HEIGHT));
    }

    #[test]
    fn the_space_below_the_end_of_a_page_is_not_a_part() {
        // macOS moves the content too far at the end and returns.
        let mut page = page(30);
        let height = page.height();
        paint(&mut page, 0, height - 60, WIDTH, 60, PAPER);
        let bottom = height - 60 - HEIGHT;
        let tops = [bottom - 30, bottom, bottom + 25, bottom + 10, bottom];
        let result = join(&page, &tops, |_, _| {});
        assert_same(&result, &part(&page, bottom - 30, 30 + HEIGHT));
    }

    #[test]
    fn a_return_below_a_footer_keeps_the_last_rows() {
        const TALL: usize = 240;
        const FOOTER: usize = 40;
        const LOWEST: usize = 160;
        let footer = |image: &mut Bitmap| {
            let top = image.height() - FOOTER;
            paint(image, 0, top, WIDTH, FOOTER, [200, 90, 10, 255]);
            write(image, 8, top + 10, 100, 7);
        };
        let page = page(60);
        let mut expected = part(&page, 0, LOWEST + TALL);
        footer(&mut expected);
        for distance in [10, 20, 30, 40, 60, 100] {
            let down = (0..=LOWEST).step_by(10);
            let up = (LOWEST - distance..=LOWEST - 10).rev().step_by(10);
            let mut stitcher = Stitcher::new({
                let mut picture = part(&page, 0, TALL);
                footer(&mut picture);
                picture
            });
            for top in down.skip(1).chain(up) {
                let mut picture = part(&page, top, TALL);
                footer(&mut picture);
                assert_eq!(stitcher.add(picture), Ok(Step::Moved), "{distance} {top}");
            }
            assert_same(&stitcher.finish(), &expected);
        }
    }

    #[test]
    fn a_return_keeps_the_last_rows_of_a_picture_above_a_footer() {
        const FOOTER: usize = 24;
        const LOWEST: usize = 100;
        let mut page = page(30);
        // The columns of the picture have different colors, and all rows are equal.
        for column in 0..WIDTH / 8 {
            let shade = 60 + 9 * column as u8;
            let y = LOWEST + HEIGHT - FOOTER - 40;
            paint(&mut page, 8 * column, y, 8, 80, [shade, 90, 200, 255]);
        }
        let footer = |image: &mut Bitmap, _| {
            let top = image.height() - FOOTER;
            paint(image, 0, top, WIDTH, FOOTER, [200, 90, 10, 255]);
            write(image, 8, top + 2, 100, 7);
        };
        let mut expected = part(&page, 0, LOWEST + HEIGHT);
        footer(&mut expected, 0);
        for distance in [10, 20, 30] {
            let up = (LOWEST - distance..=LOWEST - 10).rev().step_by(10);
            let tops: Vec<usize> = (0..=LOWEST).step_by(10).chain(up).collect();
            assert_same(&join(&page, &tops, footer), &expected);
        }
    }

    #[test]
    fn a_return_below_a_footer_that_appears_keeps_the_last_rows() {
        const TALL: usize = 240;
        const FOOTER: usize = 24;
        const LOWEST: usize = 160;
        const FIRST_WITH_FOOTER: usize = 60;
        let footer = |image: &mut Bitmap| {
            let top = image.height() - FOOTER;
            paint(image, 0, top, WIDTH, FOOTER, [200, 90, 10, 255]);
            write(image, 8, top + 8, 100, 7);
        };
        let page = page(60);
        let mut expected = part(&page, 0, LOWEST + TALL);
        footer(&mut expected);
        for distance in [10, 20, 30, 40, 60] {
            let down = (10..=LOWEST).step_by(10);
            let up = (LOWEST - distance..=LOWEST - 10).rev().step_by(10);
            let mut stitcher = Stitcher::new(part(&page, 0, TALL));
            for (index, top) in down.chain(up).enumerate() {
                let mut picture = part(&page, top, TALL);
                if 10 * index >= FIRST_WITH_FOOTER {
                    footer(&mut picture);
                }
                // The position can be unclear when the footer appears.
                let step = stitcher.add(picture).unwrap();
                assert!(step == Step::Moved || top < LOWEST, "{distance} {top}");
            }
            assert_same(&stitcher.finish(), &expected);
        }
    }

    #[test]
    fn the_space_above_a_footer_is_not_a_part() {
        const FOOTER: usize = 24;
        let mut page = page(30);
        let end = page.height() - 60;
        paint(&mut page, 0, end, WIDTH, 60, PAPER);
        let footer = |image: &mut Bitmap, _| {
            let top = image.height() - FOOTER;
            paint(image, 0, top, WIDTH, FOOTER, [200, 90, 10, 255]);
        };
        // The end of the content is directly above the footer.
        let bottom = end + FOOTER - HEIGHT;
        let tops = [bottom - 30, bottom, bottom + 20, bottom + 8, bottom];
        let result = join(&page, &tops, footer);
        let mut expected = part(&page, bottom - 30, 30 + HEIGHT);
        footer(&mut expected, 0);
        assert_same(&result, &expected);
    }

    #[test]
    fn a_change_without_a_movement_is_not_a_step() {
        let page = page(60);
        let first = part(&page, 0, HEIGHT);
        let mut stitcher = Stitcher::new(first.clone());
        let mut changed = first.clone();
        for seed in 0..10 {
            // The insertion point of a text and a small animation.
            paint(&mut changed, 30, 4, 1, 7, [seed * 20, 0, 0, 255]);
            write(&mut changed, 100, 30, 24, usize::from(seed) + 50);
            assert_eq!(stitcher.add(changed.clone()), Ok(Step::Still));
        }
        assert_eq!(stitcher.finish().height(), HEIGHT);
    }

    #[test]
    fn the_height_has_a_limit() {
        const TALL: usize = 1_200;
        let page = page(1_400);
        let mut stitcher = Stitcher::new(part(&page, 0, TALL));
        let error = (1..30).find_map(|step| stitcher.add(part(&page, step * 500, TALL)).err());
        assert_eq!(error, Some(StitchError::TooTall));
        assert_same(&stitcher.finish(), &part(&page, 0, 15_000));
    }

    #[test]
    fn the_pictures_have_the_same_size() {
        let mut stitcher = Stitcher::new(Bitmap::filled(20, 20, PAPER));
        let result = stitcher.add(Bitmap::filled(20, 21, PAPER));
        assert_eq!(result, Err(StitchError::OtherSize));
        // An empty area has no content that moves.
        let result = stitcher.add(Bitmap::filled(20, 20, PAPER));
        assert_eq!(result, Ok(Step::Still));
    }
}
