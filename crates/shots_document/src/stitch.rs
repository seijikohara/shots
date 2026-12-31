//! Joins the pictures of a scrolling area to one tall image.
//!
//! The functions compare the average brightness of small blocks in each row.
//! The exact pixels decide only which content is a part of the image.

use std::ops::Range;

use crate::bitmap::{BYTES_PER_PIXEL, Bitmap, Pixels as _};

/// The largest number of rows. The graphics system of macOS supports textures
/// with 16,384 rows, and a background around the image needs space.
const MAX_HEIGHT: usize = 15_000;
/// The largest number of pixels. The image then needs 256 MB of memory.
const MAX_PIXELS: usize = 64 * 1024 * 1024;

/// The number of blocks in a row.
const BLOCKS: usize = 32;
/// The number of blocks at the right edge that can contain a scrollbar.
const SCROLLBAR_BLOCKS: usize = 2;
/// The number of steps between two levels of brightness.
const LEVEL: u16 = 16;
/// The largest difference between two equal blocks. macOS can draw a letter
/// differently at another position.
const TOLERANCE: u16 = 3 * LEVEL / 2;
/// A block with a smaller difference to the row above is a part of an area
/// without content. It does not show a movement.
const MIN_EDGE: u16 = 3 * LEVEL;
/// The number of changed rows that show a movement. A blinking insertion point
/// changes fewer rows.
const MIN_ROWS: usize = 8;
/// The largest part of the blocks without a match. A bar above the content and
/// an animation cause differences.
const MAX_ERROR_RATE: f32 = 0.5;
/// The number of blocks in the first and fast comparison.
const SAMPLES: usize = 512;
/// A comparison of fewer blocks is not reliable.
const MIN_SAMPLES: usize = 32;
const MAX_SAMPLE_ERROR_RATE: f32 = 0.65;
/// The number of blocks by which the best position must be better.
const MIN_DIFFERENCE: f32 = 4.;
/// The number of pictures without a clear position that end the image. An
/// animation can hide the position for a moment.
const MAX_MISSES: usize = 3;

/// The width of the smallest part that comes from one picture, in pixels.
const CELL: usize = 8;
const CELL_LENGTH: usize = CELL * BYTES_PER_PIXEL;
/// The number of votes of a row in the middle of a picture.
const MAX_WEIGHT: f32 = 1_000.;
/// The number of votes for content that never changes.
const FINAL: u16 = u16::MAX;

/// Explains why the pictures do not become longer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StitchError {
    /// The last pictures have no common part with the image.
    #[error("the content moved too far between two pictures. Scroll more slowly")]
    NoOverlap,
    /// The last pictures match the image at several positions.
    #[error("the content repeats, so its position is not clear. Select a larger area")]
    Repetition,
    /// The image has the largest height.
    #[error("the image has the largest possible height")]
    TooTall,
    /// The resolution of the display changed.
    #[error("the size of the area changed")]
    OtherSize,
}

/// The result of one picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The content did not move, or its position is not clear yet.
    Still,
    /// The content moved.
    Moved,
}

/// A picture with a description of its rows.
#[derive(Debug)]
struct Frame {
    image: Bitmap,
    /// The average brightness of each block in each row.
    rows: Vec<[u16; BLOCKS]>,
}

impl Frame {
    fn new(image: Bitmap) -> Self {
        let width = image.width();
        let row_length = (width * BYTES_PER_PIXEL).max(1);
        let rows = image.bytes().chunks_exact(row_length).map(|row| {
            let (pixels, _) = row.as_chunks::<BYTES_PER_PIXEL>();
            std::array::from_fn(|block| {
                let pixels = &pixels[block * width / BLOCKS..(block + 1) * width / BLOCKS];
                let sum: usize = pixels.iter().map(brightness).sum();
                (sum * usize::from(LEVEL) / pixels.len().max(1)) as u16
            })
        });
        Self {
            rows: rows.collect(),
            image,
        }
    }

    /// Returns the bytes of a part of a row.
    fn cell(&self, row: usize, column: usize) -> &[u8] {
        let length = self.image.width() * BYTES_PER_PIXEL;
        let row = &self.image.bytes()[row * length..(row + 1) * length];
        let start = column * CELL_LENGTH;
        &row[start..(start + CELL_LENGTH).min(length)]
    }
}

fn brightness([blue, green, red, _]: &[u8; BYTES_PER_PIXEL]) -> usize {
    (usize::from(*blue) + 5 * usize::from(*green) + 2 * usize::from(*red)) / 8
}

/// The difference between two pictures.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Movement {
    /// Only the scrollbar changed.
    Same,
    /// A small part changed.
    Small,
    /// The content moved up by a number of rows. A negative number is a
    /// movement down.
    By(isize),
    Unclear(StitchError),
}

/// The result of a comparison with one distance between the pictures.
#[derive(Clone, Copy, Debug)]
struct Match {
    distance: isize,
    /// The number of changed blocks that both pictures can contain.
    total: usize,
    matching: usize,
    /// The number of rows with a matching block.
    rows: usize,
}

impl Match {
    fn error_rate(&self) -> f32 {
        1. - self.matching as f32 / self.total.max(1) as f32
    }
}

/// Finds the movement of the content between two pictures.
///
/// The function compares only blocks that changed. Bars that do not move
/// therefore have no influence.
fn movement(old: &Frame, new: &Frame) -> Movement {
    let is_close = |a: u16, b: u16| a.abs_diff(b) <= TOLERANCE;
    let mut is_same = true;
    let mut edges = 0;
    let mut changed: Vec<(usize, usize)> = Vec::new();
    for row in 1..new.rows.len() {
        for block in 0..BLOCKS {
            let value = new.rows[row][block];
            let is_edge = value.abs_diff(new.rows[row - 1][block]) > MIN_EDGE;
            edges += usize::from(is_edge);
            if is_close(value, old.rows[row][block]) {
                continue;
            }
            is_same &= block >= BLOCKS - SCROLLBAR_BLOCKS;
            if is_edge {
                changed.push((row, block));
            }
        }
    }
    if is_same {
        return Movement::Same;
    }
    let changed_rows = changed.chunk_by(|a, b| a.0 == b.0).count();
    if changed_rows < MIN_ROWS {
        return Movement::Small;
    }

    let height = new.rows.len() as isize;
    let compare = |distance: isize, step: usize| {
        let start = changed.partition_point(|&(row, _)| (row as isize) <= -distance);
        let end = changed.partition_point(|&(row, _)| (row as isize) < height - distance);
        let mut result = Match {
            distance,
            total: 0,
            matching: 0,
            rows: 0,
        };
        let mut last_row = 0;
        for &(row, block) in changed[start..end.max(start)].iter().step_by(step) {
            let old_row = row.wrapping_add_signed(distance);
            result.total += 1;
            if is_close(new.rows[row][block], old.rows[old_row][block])
                && is_close(new.rows[row - 1][block], old.rows[old_row - 1][block])
            {
                result.matching += 1;
                result.rows += usize::from(row != last_row);
                last_row = row;
            }
        }
        result
    };
    // An odd step does not select the same blocks in every row.
    let step = (changed.len() / SAMPLES) | 1;
    let matches: Vec<Match> = (1 - height..height)
        .filter(|distance| *distance != 0)
        .filter(|&distance| {
            let sample = compare(distance, step);
            sample.total < MIN_SAMPLES || sample.error_rate() <= MAX_SAMPLE_ERROR_RATE
        })
        .map(|distance| compare(distance, 1))
        .filter(|result| result.rows >= MIN_ROWS && result.error_rate() <= MAX_ERROR_RATE)
        .collect();
    let most = matches.iter().map(|result| result.matching).max();
    let best = matches
        .iter()
        .filter(|result| result.matching >= most.unwrap_or_default() / 4)
        .min_by(|a, b| a.error_rate().total_cmp(&b.error_rate()));
    let Some(best) = best else {
        // An animation changes only a part of the picture.
        return if changed.len() <= edges / 4 {
            Movement::Small
        } else {
            Movement::Unclear(StitchError::NoOverlap)
        };
    };
    let is_repetition = matches.iter().any(|other| {
        let errors = (other.error_rate() - best.error_rate()) * best.total as f32;
        other.distance.abs_diff(best.distance) > 1
            && other.matching >= best.matching / 8
            && errors < MIN_DIFFERENCE
    });
    if is_repetition {
        Movement::Unclear(StitchError::Repetition)
    } else {
        Movement::By(best.distance)
    }
}

/// How the content of a narrow column behaves while the user scrolls.
#[derive(Clone, Copy, Debug, Default)]
struct Column {
    /// The number of parts that moved with the content.
    moving: usize,
    /// The number of parts that stayed.
    fixed: usize,
    /// The first row and the last row that stayed.
    fixed_rows: Option<(usize, usize)>,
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
    /// The number of pictures in a row without a clear position.
    misses: usize,
    pixels: Vec<u8>,
    /// The number of votes for the current content of each cell.
    votes: Vec<u16>,
    columns: Vec<Column>,
}

impl Stitcher {
    /// Creates an image from the first picture.
    pub fn new(first: Bitmap) -> Self {
        let columns = first.width().div_ceil(CELL);
        let mut stitcher = Self {
            last: Frame::new(first.clone()),
            top: 0,
            misses: 0,
            pixels: first.bytes().to_vec(),
            votes: Vec::with_capacity(columns * first.height()),
            columns: vec![Column::default(); columns],
            first,
        };
        for row in 0..stitcher.picture_height() {
            // The upper part shows the start of the content with a header.
            let votes = if row < stitcher.picture_height() / 2 {
                FINAL
            } else {
                stitcher.weight(row)
            };
            stitcher.votes.extend(std::iter::repeat_n(votes, columns));
        }
        stitcher
    }

    /// Returns the current number of rows.
    pub fn height(&self) -> usize {
        self.pixels.len() / self.row_length()
    }

    /// Adds the next picture.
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
        match movement(&self.last, &frame) {
            Movement::Same => {
                self.misses = 0;
                self.last = frame;
                Ok(Step::Still)
            }
            // The next comparison still uses the old picture. Otherwise, many
            // small movements would be lost.
            Movement::Small => {
                self.misses = 0;
                Ok(Step::Still)
            }
            Movement::By(distance) => {
                self.misses = 0;
                self.observe_columns(&frame, distance);
                self.top += distance;
                let is_complete = self.vote(&frame);
                self.last = frame;
                is_complete
                    .then_some(Step::Moved)
                    .ok_or(StitchError::TooTall)
            }
            Movement::Unclear(error) => {
                self.misses += 1;
                if self.misses < MAX_MISSES {
                    Ok(Step::Still)
                } else {
                    Err(error)
                }
            }
        }
    }

    /// Returns the whole image.
    pub fn finish(mut self) -> Bitmap {
        self.remove_space_below_the_end();
        let height = self.height();
        let row_length = self.row_length();
        let fixed = self.fixed_columns();
        let is_fixed = |column: usize| fixed.iter().any(|range| range.contains(&column));
        // The lower part shows the end of the content with a footer.
        if self.top + self.picture_height() as isize >= height as isize {
            for row in self.picture_height() / 2..self.picture_height() {
                let target = self.top + row as isize;
                if !(0..height as isize).contains(&target) {
                    continue;
                }
                for column in (0..self.columns.len()).filter(|&column| !is_fixed(column)) {
                    let cell = self.last.cell(row, column);
                    let start = target as usize * row_length + column * CELL_LENGTH;
                    self.pixels[start..start + cell.len()].copy_from_slice(cell);
                }
            }
        }
        for range in fixed {
            self.continue_background(range);
        }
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

    /// Adds the last picture to the image. Returns `false` if the image is too
    /// tall.
    fn vote(&mut self, frame: &Frame) -> bool {
        let row_length = self.row_length();
        let max_height = MAX_HEIGHT.min(MAX_PIXELS / self.first.width().max(1));
        for row in 0..self.picture_height() {
            // The image starts at the first picture.
            let Ok(target) = usize::try_from(self.top + row as isize) else {
                continue;
            };
            let weight = self.weight(row);
            if target >= self.height() {
                if target >= max_height {
                    return false;
                }
                let source = &frame.image.bytes()[row * row_length..(row + 1) * row_length];
                self.pixels.extend_from_slice(source);
                let votes = std::iter::repeat_n(weight, self.columns.len());
                self.votes.extend(votes);
                continue;
            }
            for column in 0..self.columns.len() {
                let votes = &mut self.votes[target * self.columns.len() + column];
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
                }
            }
        }
        true
    }

    /// Records which columns move. The bars at the upper edge and at the lower
    /// edge have no influence.
    fn observe_columns(&mut self, frame: &Frame, distance: isize) {
        let height = self.picture_height();
        for row in (height / 4).max(1)..height * 3 / 4 {
            let old_row = row.wrapping_add_signed(distance);
            if old_row >= height {
                continue;
            }
            for (index, column) in self.columns.iter_mut().enumerate() {
                let cell = frame.cell(row, index);
                if cell == frame.cell(row - 1, index) {
                    continue;
                }
                let stayed = cell == self.last.cell(row, index);
                let moved = cell == self.last.cell(old_row, index);
                if moved && !stayed {
                    column.moving += 1;
                } else if stayed && !moved {
                    column.fixed += 1;
                    let (first, last) = column.fixed_rows.unwrap_or((row, row));
                    column.fixed_rows = Some((first.min(row), last.max(row)));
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
            .take_while(|column| column.moving <= column.fixed);
        let mut length = 0;
        let mut rows: Option<(usize, usize)> = None;
        for (index, column) in columns.enumerate() {
            let Some((first, last)) = column.fixed_rows else {
                continue;
            };
            length = index + 1;
            rows = Some(rows.map_or((first, last), |(a, b)| (a.min(first), b.max(last))));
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

    /// Removes empty rows below the last picture. macOS moves the content too
    /// far at the end of a page, and then it returns.
    fn remove_space_below_the_end(&mut self) {
        let row_length = self.row_length();
        let end = self.top + self.picture_height() as isize;
        let end = usize::try_from(end).unwrap_or_default() * row_length;
        let Some(rest) = self.pixels.get(end..).filter(|rest| !rest.is_empty()) else {
            return;
        };
        let (pixels, _) = rest.as_chunks::<BYTES_PER_PIXEL>();
        if pixels.iter().all(|pixel| *pixel == pixels[0]) {
            self.pixels.truncate(end);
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
            stitcher.add(picture).unwrap();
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
    const TOPS: [usize; 14] = [0, 1, 4, 11, 30, 61, 100, 101, 101, 160, 223, 224, 260, 300];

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
        let result = join(&page, &TOPS, |image, _| {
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

    /// Adds the same picture until the function returns an error.
    fn error_after(stitcher: &mut Stitcher, picture: &Bitmap) -> Option<StitchError> {
        (0..10).find_map(|_| stitcher.add(picture.clone()).err())
    }

    #[test]
    fn an_exact_repetition_is_an_error() {
        let table = table(false);
        let mut stitcher = Stitcher::new(part(&table, 0, HEIGHT));
        let error = error_after(&mut stitcher, &part(&table, 5, HEIGHT));
        assert_eq!(error, Some(StitchError::Repetition));
        assert_same(&stitcher.finish(), &part(&table, 0, HEIGHT));
    }

    #[test]
    fn a_movement_without_a_common_part_is_an_error() {
        let page = page(60);
        let mut stitcher = Stitcher::new(part(&page, 0, HEIGHT));
        stitcher.add(part(&page, 40, HEIGHT)).unwrap();
        // The user can return before the error.
        assert_eq!(stitcher.add(part(&page, 400, HEIGHT)), Ok(Step::Still));
        assert_eq!(stitcher.add(part(&page, 80, HEIGHT)), Ok(Step::Moved));
        let error = error_after(&mut stitcher, &part(&page, 500, HEIGHT));
        assert_eq!(error, Some(StitchError::NoOverlap));
        assert_same(&stitcher.finish(), &part(&page, 0, 80 + HEIGHT));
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
        let error = (1..20).find_map(|step| stitcher.add(part(&page, step * 900, TALL)).err());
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
