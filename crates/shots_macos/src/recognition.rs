//! Finds text in an image with Vision.

use std::sync::Arc;

use objc2::{AnyThread as _, rc::Retained};
use objc2_foundation::{NSArray, NSDictionary, NSRange};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRecognizedText, VNRequest,
    VNRequestTextRecognitionLevel,
};
use shots_document::{
    Bitmap, Pixels as _, PrivateWords, Rect, SensitiveKind, find_sensitive, point, rect,
};

use crate::{
    Error,
    convert::{cg_image, from_cg_rect},
};

/// The number of pixels that a redaction is larger than the text.
const REDACTION_MARGIN: f32 = 3.;
/// The largest number of rows that Vision reads at once. Vision finds no text
/// in the image of a long page.
const MAX_ROWS: f32 = 3_000.;
/// The number of rows that two neighboring parts share. A line of text is
/// complete in one of them.
const COMMON_ROWS: f32 = 300.;
/// The largest difference between the positions of a line in two parts.
const POSITION_TOLERANCE: f32 = 10.;

/// A recognized line of text.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    /// The content.
    pub text: String,
    /// The position in the pixels of the image.
    pub area: Rect,
}

/// Returns the text in an image from top to bottom.
///
/// The function needs up to some seconds. Do not call it on the main thread.
///
/// # Errors
///
/// Returns an error if Vision cannot read the image.
pub fn recognize_text(image: Arc<Bitmap>) -> Result<Vec<TextLine>, Error> {
    let mut lines: Vec<TextLine> = recognize(&image)?
        .into_iter()
        .map(|line| TextLine {
            text: line.text.string().to_string(),
            area: line.area,
        })
        .collect();
    sort_in_reading_order(&mut lines);
    Ok(lines)
}

/// Returns the areas of the private information and of `words` in an image.
///
/// The function needs up to some seconds. Do not call it on the main thread.
///
/// # Errors
///
/// Returns an error if Vision cannot read the image.
pub fn find_private_areas(
    image: Arc<Bitmap>,
    words: &PrivateWords,
) -> Result<Vec<(Rect, SensitiveKind)>, Error> {
    let area = image.area();
    let mut found = Vec::new();
    for Line { text, part, .. } in recognize(&image)? {
        let content = text.string().to_string();
        for (range, kind) in find_sensitive(&content, words) {
            // Vision counts in UTF-16 units.
            let start = content[..range.start].encode_utf16().count();
            let length = content[range].encode_utf16().count();
            if let Some(private) = area_of(&text, NSRange::new(start, length), part) {
                let private = private.expanded(REDACTION_MARGIN).intersection(area);
                found.push((private, kind));
            }
        }
    }
    Ok(found)
}

/// A line of text from Vision.
struct Line<T = Retained<VNRecognizedText>> {
    text: T,
    /// The position in the whole image.
    area: Rect,
    /// The part of the image that Vision read.
    part: Rect,
}

/// Reads the image in parts that are not too high.
fn recognize(image: &Arc<Bitmap>) -> Result<Vec<Line>, Error> {
    let mut lines: Vec<Line> = Vec::new();
    for (part, own) in parts(image.area()) {
        let content = if part == image.area() {
            image.clone()
        } else {
            Arc::new(image.cropped(part))
        };
        let found = recognize_part(content)?.into_iter().filter_map(|text| {
            let length = text.string().length();
            let area = area_of(&text, NSRange::new(0, length), part)?;
            Some(Line { text, area, part })
        });
        add_lines(&mut lines, found, own);
    }
    Ok(lines)
}

/// Adds the lines of the next part with a center in `own`, without the lines
/// that an earlier part also contains.
fn add_lines<T>(lines: &mut Vec<Line<T>>, found: impl Iterator<Item = Line<T>>, own: Rect) {
    let earlier = lines.len();
    for line in found {
        let center = line.area.center();
        // The frames of two lines in the same part can overlap.
        let is_known = || {
            lines[..earlier]
                .iter()
                .any(|line| line.area.contains(center))
        };
        if own.contains(center) && !is_known() {
            lines.push(line);
        }
    }
}

/// Divides an image into parts with common rows. The second area contains the
/// centers of the lines that are complete in the part.
fn parts(image: Rect) -> Vec<(Rect, Rect)> {
    let mut parts = Vec::new();
    let mut top = image.top();
    loop {
        let bottom = (top + MAX_ROWS).min(image.bottom());
        let row = |row: f32| point(image.left(), row);
        let part = Rect::from_corners(row(top), point(image.right(), bottom));
        let margin = COMMON_ROWS / 2. - POSITION_TOLERANCE;
        let (is_first, is_last) = (top == image.top(), bottom == image.bottom());
        let own = Rect::from_corners(
            row(if is_first { top } else { top + margin }),
            point(
                image.right(),
                if is_last { bottom } else { bottom - margin },
            ),
        );
        parts.push((part, own));
        if is_last {
            return parts;
        }
        top = bottom - COMMON_ROWS;
    }
}

fn recognize_part(image: Arc<Bitmap>) -> Result<Vec<Retained<VNRecognizedText>>, Error> {
    let image = cg_image(image)?;
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setAutomaticallyDetectsLanguage(true);
    // The correction changes names, codes, and addresses.
    request.setUsesLanguageCorrection(false);
    // SAFETY: The image is valid, and the dictionary contains no options.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &image,
            &NSDictionary::new(),
        )
    };
    let requests: [&VNRequest; 1] = [&request];
    handler
        .performRequests_error(&NSArray::from_slice(&requests))
        .map_err(|error| Error::Recognition(error.localizedDescription().to_string()))?;
    let observations = request.results().unwrap_or_default();
    Ok(observations
        .iter()
        .filter_map(|observation| observation.topCandidates(1).firstObject())
        .collect())
}

/// Returns the position of a range of a text. Vision read the area `part` of the
/// image.
fn area_of(text: &VNRecognizedText, range: NSRange, part: Rect) -> Option<Rect> {
    // SAFETY: The range is inside the text.
    let observation = unsafe { text.boundingBoxForRange_error(range) }
        .inspect_err(|error| log::warn!("A text has no position: {error}"))
        .ok()?;
    // SAFETY: The method has no preconditions.
    let area = from_cg_rect(unsafe { observation.boundingBox() });
    // Vision uses shares of the image and an origin in the lower left corner.
    Some(rect(
        part.left() + area.left() * part.size.width,
        part.top() + (1. - area.bottom()) * part.size.height,
        area.size.width * part.size.width,
        area.size.height * part.size.height,
    ))
}

/// Sorts the lines from top to bottom. Texts at the same height are in the
/// order from left to right.
fn sort_in_reading_order(lines: &mut [TextLine]) {
    lines.sort_by(|a, b| a.area.top().total_cmp(&b.area.top()));
    let mut start = 0;
    while let Some(first) = lines.get(start) {
        let middle = first.area.center().y;
        let length = lines[start..]
            .iter()
            .take_while(|line| line.area.top() < middle)
            .count()
            .max(1);
        lines[start..start + length].sort_by(|a, b| a.area.left().total_cmp(&b.area.left()));
        start += length;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CoreTextShaper, render};
    use shots_document::{Color, Item, Path, TextShaper as _, point};

    /// Draws one text for each position on a white background.
    fn picture(texts: &[(&str, f32, f32)]) -> Arc<Bitmap> {
        let canvas = rect(0., 0., 900., 300.);
        let mut items = vec![Item::Fill {
            path: Path::rectangle(canvas, 0.),
            color: Color::WHITE,
        }];
        items.extend(texts.iter().map(|&(text, x, y)| {
            Item::Fill {
                path: CoreTextShaper::new()
                    .shape(text, 32.)
                    .outline
                    .translated(point(x, y)),
                color: Color::BLACK,
            }
        }));
        Arc::new(render(&items, canvas, 1.).unwrap())
    }

    #[test]
    fn a_tall_image_has_parts_with_common_rows() {
        let image = rect(0., 0., 800., 3_000.);
        assert_eq!(parts(image), [(image, image)]);
        let parts = parts(rect(0., 0., 800., 6_000.));
        let parts: Vec<_> = parts
            .iter()
            .map(|(part, own)| (part.top(), own.top(), own.bottom(), part.bottom()))
            .collect();
        assert_eq!(
            parts,
            [
                (0., 0., 2_860., 3_000.),
                (2_700., 2_840., 5_560., 5_700.),
                (5_400., 5_540., 6_000., 6_000.),
            ]
        );
    }

    #[test]
    fn only_an_earlier_part_can_contain_the_same_line() {
        let part = rect(0., 0., 800., 3_000.);
        let line = |text: &'static str, area: Rect| Line { text, area, part };
        let texts = |lines: &[Line<&'static str>]| -> Vec<&str> {
            lines.iter().map(|line| line.text).collect()
        };
        let mut lines = Vec::new();
        // The frame of a large text can contain the center of another line.
        let first = [
            line("large", rect(0., 2_700., 700., 200.)),
            line("small", rect(100., 2_780., 90., 20.)),
        ];
        add_lines(&mut lines, first.into_iter(), rect(0., 0., 800., 2_860.));
        assert_eq!(texts(&lines), ["large", "small"]);

        let second = [
            line("large again", rect(2., 2_742., 700., 200.)),
            line("next", rect(100., 2_950., 90., 20.)),
            line("outside", rect(100., 2_800., 90., 20.)),
        ];
        let own = rect(0., 2_840., 800., 2_720.);
        add_lines(&mut lines, second.into_iter(), own);
        assert_eq!(texts(&lines), ["large", "small", "next"]);
    }

    #[test]
    fn an_empty_image_is_an_error() {
        let empty = Bitmap::filled(0, 0, [0; 4]);
        assert!(matches!(recognize_text(Arc::new(empty)), Err(Error::Empty)));
    }

    #[test]
    fn reads_the_text_of_an_image() {
        let image = picture(&[("Second line", 20., 160.), ("First line", 20., 40.)]);
        let lines = recognize_text(image).unwrap();
        let texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, ["First line", "Second line"]);
        let area = lines[0].area;
        assert!(
            (area.left() - 20.).abs() < 12. && (area.top() - 40.).abs() < 16.,
            "{area:?}"
        );
    }

    #[test]
    fn finds_every_address_in_a_tall_image() {
        const LINES: usize = 150;
        const LINE_HEIGHT: usize = 100;
        let canvas = rect(0., 0., 700., (LINES * LINE_HEIGHT) as f32);
        let mut items = vec![Item::Fill {
            path: Path::rectangle(canvas, 0.),
            color: Color::WHITE,
        }];
        items.extend((0..LINES).map(|line| {
            let text = format!("Contact person{line}@example.com for the order {line}");
            let position = point(40., (line * LINE_HEIGHT) as f32 + 40.);
            Item::Fill {
                path: CoreTextShaper::new()
                    .shape(&text, 26.)
                    .outline
                    .translated(position),
                color: Color::BLACK,
            }
        }));
        let image = Arc::new(render(&items, canvas, 1.).unwrap());
        let found = find_private_areas(image, &PrivateWords::default()).unwrap();
        let has_cover = |line: usize| {
            let position = point(250., (line * LINE_HEIGHT) as f32 + 55.);
            found.iter().any(|(area, _)| area.contains(position))
        };
        let missing: Vec<usize> = (0..LINES).filter(|&line| !has_cover(line)).collect();
        assert!(missing.is_empty(), "the lines {missing:?} have no cover");
        assert_eq!(found.len(), LINES, "each address has one cover");
    }

    #[test]
    fn an_image_without_text_has_no_lines() {
        assert!(recognize_text(picture(&[])).unwrap().is_empty());
    }

    #[test]
    fn finds_the_position_of_private_information() {
        let image = picture(&[("Contact: jane.doe@example.com today", 20., 100.)]);
        let found = find_private_areas(image, &PrivateWords::default()).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        let (area, kind) = found[0];
        assert_eq!(kind, SensitiveKind::Email);
        // The label and the last word stay visible.
        assert!(area.left() > 120. && area.right() < 620., "{area:?}");
        assert!(area.contains(point(350., 120.)), "{area:?}");
    }

    #[test]
    fn finds_the_position_of_the_words_of_the_user() {
        let image = picture(&[("Contract with ACME for 2027", 20., 100.)]);
        let words = PrivateWords::from_lines("acme");
        let found = find_private_areas(image, &words).unwrap();
        let [(area, SensitiveKind::PrivateWord)] = found.as_slice() else {
            panic!("the image contains one word of the list: {found:?}");
        };
        assert!(area.left() > 180. && area.right() < 360., "{area:?}");
    }

    #[test]
    fn sorts_columns_from_left_to_right() {
        let line = |text: &str, x: f32, y: f32| TextLine {
            text: text.into(),
            area: rect(x, y, 50., 20.),
        };
        let mut lines = [
            line("d", 0., 60.),
            line("b", 100., 0.),
            line("c", 200., 4.),
            line("a", 0., 3.),
        ];
        sort_in_reading_order(&mut lines);
        let texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, ["a", "b", "c", "d"]);
    }
}
