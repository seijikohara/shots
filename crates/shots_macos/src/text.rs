//! Converts text to outlines with Core Text.

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::c_void,
    fmt,
    ptr::{self, NonNull},
    sync::Arc,
};

use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFRange, CFRetained, CFString, CFType, CGPoint,
};
use objc2_core_graphics::{CGContext, CGGlyph, CGPath, CGPathElement, CGPathElementType};
use objc2_core_text::{CTFont, CTFontUIFontType, CTLine, CTRun, kCTFontAttributeName};
use shots_document::{
    Bitmap, Path, Point, Rect, Segment, TextLayout, TextLine, TextShaper, point, rect, size,
};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::convert::draw_bitmap;

/// The largest number of texts in the cache. A drag of a text needs only one.
const MAX_CACHED_TEXTS: usize = 128;
/// The number of pixels for the side of an emoji, as a multiple of its size.
const PICTURE_SCALE: f32 = 2.;

/// Creates outlines with the bold system font.
///
/// The shaper remembers the last texts, because the window draws the same text
/// in every frame.
#[derive(Default)]
pub struct CoreTextShaper {
    cache: RefCell<HashMap<(String, u32), Arc<TextLayout>>>,
}

impl CoreTextShaper {
    /// Creates a shaper without remembered texts.
    pub fn new() -> Self {
        Self::default()
    }
}

impl fmt::Debug for CoreTextShaper {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CoreTextShaper")
            .field("texts", &self.cache.borrow().len())
            .finish()
    }
}

impl TextShaper for CoreTextShaper {
    fn shape(&self, text: &str, font_size: f32) -> Arc<TextLayout> {
        let key = (text.to_owned(), font_size.to_bits());
        if let Some(layout) = self.cache.borrow().get(&key) {
            return layout.clone();
        }
        let layout = Arc::new(shape(text, font_size));
        let mut cache = self.cache.borrow_mut();
        if cache.len() >= MAX_CACHED_TEXTS {
            cache.clear();
        }
        cache.insert(key, layout.clone());
        layout
    }
}

fn shape(text: &str, font_size: f32) -> TextLayout {
    // SAFETY: Null is a valid value for the language.
    let font = unsafe {
        CTFont::new_ui_font_for_language(CTFontUIFontType::EmphasizedSystem, font_size.into(), None)
    };
    let Some(font) = font else {
        log::error!("The system font is not available");
        return TextLayout::default();
    };
    // SAFETY: The methods have no preconditions.
    let (ascent, descent, leading) = unsafe { (font.ascent(), font.descent(), font.leading()) };
    let line_height = (ascent + descent + leading) as f32;
    let mut layout = TextLayout {
        line_height,
        ..TextLayout::default()
    };
    let mut start = 0;
    for (row, content) in text.split('\n').enumerate() {
        let baseline = row as f32 * line_height + ascent as f32;
        let line = Line::new(content, &font);
        let carets = line
            .as_ref()
            .map_or_else(|| vec![(start, 0.)], |line| line.carets(content, start));
        if let Some(line) = &line {
            line.draw(baseline, &mut layout);
        }
        let width = carets.iter().map(|&(_, x)| x).fold(0., f32::max);
        layout.size.width = layout.size.width.max(width);
        layout.lines.push(TextLine {
            range: start..start + content.len(),
            carets,
        });
        // The line break has one byte.
        start += content.len() + 1;
    }
    layout.size = size(layout.size.width, layout.lines.len() as f32 * line_height);
    layout
}

/// A line of Core Text.
struct Line(CFRetained<CTLine>);

impl Line {
    /// Returns `None` for an empty text.
    fn new(text: &str, font: &CTFont) -> Option<Self> {
        if text.is_empty() {
            return None;
        }
        // SAFETY: The constant is a valid string during the whole runtime.
        let key = unsafe { kCTFontAttributeName };
        let value: &CFType = font;
        let attributes = CFDictionary::from_slices(&[key], &[value]);
        // SAFETY: The dictionary contains an attribute of Core Text with the
        // documented type.
        let text = unsafe {
            CFAttributedString::new(
                None,
                Some(&CFString::from_str(text)),
                Some(attributes.as_opaque()),
            )
        }?;
        // SAFETY: The text is a valid object.
        Some(Self(unsafe { CTLine::with_attributed_string(&text) }))
    }

    /// Returns the position of each character that the user perceives.
    fn carets(&self, text: &str, start: usize) -> Vec<(usize, f32)> {
        let mut units = 0;
        let mut previous = 0;
        text.grapheme_indices(true)
            .map(|(index, _)| index)
            .chain([text.len()])
            .map(|index| {
                // Core Text counts in UTF-16 units.
                units += text[previous..index].encode_utf16().count();
                previous = index;
                // SAFETY: The index is not larger than the length of the text,
                // and null is a valid value for the second offset.
                let x = unsafe {
                    self.0
                        .offset_for_string_index(units.cast_signed(), ptr::null_mut())
                };
                (start + index, x as f32)
            })
            .collect()
    }

    /// Adds the outlines and the pictures of the letters to `layout`.
    fn draw(&self, baseline: f32, layout: &mut TextLayout) {
        // SAFETY: The method has no preconditions.
        let runs = unsafe { self.0.glyph_runs() };
        // SAFETY: The array of a line contains only objects of the type `CTRun`.
        let runs = unsafe { runs.cast_unchecked::<CTRun>() };
        for run in runs {
            // SAFETY: The method has no preconditions.
            let count = unsafe { run.glyph_count() };
            let length = usize::try_from(count).unwrap_or(0);
            let mut glyphs: Vec<CGGlyph> = vec![0; length];
            let mut positions = vec![CGPoint::ZERO; length];
            let (Some(glyph_buffer), Some(position_buffer)) = (
                NonNull::new(glyphs.as_mut_ptr()),
                NonNull::new(positions.as_mut_ptr()),
            ) else {
                continue;
            };
            let all = CFRange {
                location: 0,
                length: count,
            };
            // SAFETY: Both buffers have a place for each glyph of the run.
            unsafe {
                run.glyphs(all, glyph_buffer);
                run.positions(all, position_buffer);
            }
            // Core Text can replace the font if it has no glyph for a letter.
            let Some(font) = font_of(&run) else {
                continue;
            };
            for (&glyph, position) in glyphs.iter().zip(&positions) {
                let origin = point(position.x as f32, baseline - position.y as f32);
                if let Some(outline) = outline(&font, glyph) {
                    layout.outline.extend(&outline.translated(origin));
                } else if let Some((area, picture)) = picture(&font, glyph) {
                    let area = area.translated(origin);
                    layout.pictures.push((area, Arc::new(picture)));
                }
            }
        }
    }
}

fn font_of(run: &CTRun) -> Option<CFRetained<CTFont>> {
    // SAFETY: The method has no preconditions, and the constant is a valid
    // string during the whole runtime.
    let (attributes, key) = unsafe { (run.attributes(), kCTFontAttributeName) };
    // SAFETY: The dictionary of a run has strings as keys and objects as values.
    let attributes = unsafe { attributes.cast_unchecked::<CFString, CFType>() };
    attributes.get(key)?.downcast::<CTFont>().ok()
}

/// Returns the outline of a letter, or `None` if the letter is a picture or a
/// space. The y axis points down.
fn outline(font: &CTFont, glyph: CGGlyph) -> Option<Path> {
    // SAFETY: Null is a valid value for the transformation.
    let source = unsafe { font.path_for_glyph(glyph, ptr::null()) }?;
    let mut path = Path::new();
    // SAFETY: `add_element` expects a pointer to a path. The path lives longer
    // than the call, and nothing else uses it.
    unsafe { CGPath::apply(Some(&source), (&raw mut path).cast(), Some(add_element)) };
    (!path.is_empty()).then_some(path)
}

unsafe extern "C-unwind" fn add_element(info: *mut c_void, element: NonNull<CGPathElement>) {
    // SAFETY: `info` is the pointer from `outline`, and Core Graphics passes a
    // valid element.
    let (path, element) = unsafe { (&mut *info.cast::<Path>(), element.as_ref()) };
    let at = |index: usize| -> Point {
        // SAFETY: The caller requests only as many points as the type of the
        // element has.
        let position = unsafe { *element.points.as_ptr().add(index) };
        point(position.x as f32, -position.y as f32)
    };
    path.push(match element.r#type {
        CGPathElementType::MoveToPoint => Segment::Move(at(0)),
        CGPathElementType::AddLineToPoint => Segment::Line(at(0)),
        CGPathElementType::AddQuadCurveToPoint => Segment::Quad(at(0), at(1)),
        CGPathElementType::AddCurveToPoint => Segment::Cubic(at(0), at(1), at(2)),
        _ => Segment::Close,
    });
}

/// Returns the picture of an emoji and its area relative to the baseline.
fn picture(font: &CTFont, glyph: CGGlyph) -> Option<(Rect, Bitmap)> {
    // SAFETY: Both pointers are valid for one glyph, and null is a valid value
    // for the single areas.
    let bounds = unsafe {
        font.bounding_rects_for_glyphs(
            objc2_core_text::CTFontOrientation::Default,
            NonNull::from(&glyph),
            ptr::null_mut(),
            1,
        )
    };
    let (left, bottom) = (bounds.origin.x as f32, bounds.origin.y as f32);
    let (width, height) = (bounds.size.width as f32, bounds.size.height as f32);
    if width < 1. || height < 1. {
        return None;
    }
    let pixels = |length: f32| (length * PICTURE_SCALE).ceil() as usize;
    let bitmap = draw_bitmap(pixels(width), pixels(height), |context| {
        CGContext::scale_ctm(Some(context), PICTURE_SCALE.into(), PICTURE_SCALE.into());
        let origin = CGPoint::new((-left).into(), (-bottom).into());
        // SAFETY: Both pointers are valid for one glyph.
        unsafe {
            font.draw_glyphs(NonNull::from(&glyph), NonNull::from(&origin), 1, context);
        }
    })
    .ok()?;
    Some((rect(left, -bottom - height, width, height), bitmap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shots_document::Pixels as _;

    fn layout(text: &str) -> Arc<TextLayout> {
        CoreTextShaper::new().shape(text, 40.)
    }

    #[test]
    fn letters_are_inside_the_area_of_the_text() {
        let layout = layout("Hxg");
        let bounds = layout.outline.bounds().unwrap();
        assert!(bounds.left() >= 0. && bounds.right() <= layout.size.width);
        assert!(bounds.top() >= 0. && bounds.bottom() <= layout.size.height);
        assert!(layout.pictures.is_empty());
        // The letter `H` stands on the baseline and is about 28 points high.
        let capital = self::layout("H").outline.bounds().unwrap();
        assert!((25. ..32.).contains(&capital.size.height), "{capital:?}");
    }

    #[test]
    fn a_text_can_have_several_lines() {
        let layout = layout("ab\n\ncd");
        assert_eq!(layout.lines.len(), 3);
        assert_eq!(layout.lines[1].range, 3..3);
        assert_eq!(layout.lines[2].range, 4..6);
        assert_eq!(layout.size.height, 3. * layout.line_height);
        assert_eq!(layout.caret(5).top(), 2. * layout.line_height);
    }

    #[test]
    fn an_empty_text_has_the_height_of_one_line() {
        let layout = layout("");
        assert_eq!(layout.lines.len(), 1);
        assert_eq!(layout.size, size(0., layout.line_height));
        assert!(layout.line_height > 40.);
    }

    #[test]
    fn japanese_letters_have_outlines_of_another_font() {
        let layout = layout("日本語");
        assert!(layout.outline.bounds().unwrap().size.width > 100.);
        let indices: Vec<usize> = layout.lines[0].carets.iter().map(|caret| caret.0).collect();
        assert_eq!(indices, [0, 3, 6, 9]);
    }

    #[test]
    fn an_emoji_is_a_picture_with_one_caret() {
        let family = "👨‍👩‍👧a";
        let layout = layout(family);
        assert_eq!(layout.pictures.len(), 1);
        let (area, picture) = &layout.pictures[0];
        assert!(area.top() >= 0. && area.bottom() <= layout.size.height + 4.);
        assert!(picture.bytes().iter().any(|&byte| byte != 0));
        let indices: Vec<usize> = layout.lines[0].carets.iter().map(|caret| caret.0).collect();
        assert_eq!(indices, [0, family.len() - 1, family.len()]);
    }

    #[test]
    fn remembers_the_last_texts() {
        let shaper = CoreTextShaper::new();
        let first = shaper.shape("text", 20.);
        assert!(Arc::ptr_eq(&first, &shaper.shape("text", 20.)));
        assert!(!Arc::ptr_eq(&first, &shaper.shape("text", 21.)));
    }
}
