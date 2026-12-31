//! Finds text in an image with Vision.

use std::sync::Arc;

use objc2::{AnyThread as _, rc::Retained};
use objc2_foundation::{NSArray, NSDictionary, NSRange};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRecognizedText, VNRequest,
    VNRequestTextRecognitionLevel,
};
use shots_document::{
    Bitmap, Pixels as _, PrivateWords, Rect, SensitiveKind, find_sensitive, rect,
};

use crate::{
    Error,
    convert::{cg_image, from_cg_rect},
};

/// The number of pixels that a redaction is larger than the text.
const REDACTION_MARGIN: f32 = 3.;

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
    let area = image.area();
    let mut lines: Vec<TextLine> = recognize(image)?
        .iter()
        .filter_map(|text| {
            let content = text.string().to_string();
            let length = content.encode_utf16().count();
            Some(TextLine {
                area: area_of(text, NSRange::new(0, length), area)?,
                text: content,
            })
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
    for text in recognize(image)? {
        let content = text.string().to_string();
        for (range, kind) in find_sensitive(&content, words) {
            // Vision counts in UTF-16 units.
            let start = content[..range.start].encode_utf16().count();
            let length = content[range].encode_utf16().count();
            if let Some(part) = area_of(&text, NSRange::new(start, length), area) {
                let part = part.expanded(REDACTION_MARGIN).intersection(area);
                found.push((part, kind));
            }
        }
    }
    Ok(found)
}

fn recognize(image: Arc<Bitmap>) -> Result<Vec<Retained<VNRecognizedText>>, Error> {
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

/// Returns the position of a part of a text.
fn area_of(text: &VNRecognizedText, range: NSRange, image: Rect) -> Option<Rect> {
    // SAFETY: The range is inside the text.
    let observation = unsafe { text.boundingBoxForRange_error(range) }
        .inspect_err(|error| log::warn!("A text has no position: {error}"))
        .ok()?;
    // SAFETY: The method has no preconditions.
    let area = from_cg_rect(unsafe { observation.boundingBox() });
    // Vision uses shares of the image and an origin in the lower left corner.
    Some(rect(
        area.left() * image.size.width,
        (1. - area.bottom()) * image.size.height,
        area.size.width * image.size.width,
        area.size.height * image.size.height,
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
