//! The file format of a screenshot with its annotations.
//!
//! A file has four parts:
//!
//! 1. The bytes `SHOTS` and the version of the format.
//! 2. The length of the description as a number with 8 bytes, little endian.
//! 3. The description in the JSON format.
//! 4. The original image in the PNG format.
//!
//! The file contains the original image. Everybody with the file can remove the
//! redactions. A copy from [`Composer::without_hidden_content`] is the
//! exception.
//!
//! [`Composer::without_hidden_content`]: crate::Composer::without_hidden_content

use serde::{Deserialize, Serialize};

use crate::document::State;

const SIGNATURE: [u8; 5] = *b"SHOTS";
/// The current version of the format.
const VERSION: u8 = 1;
const LENGTH_SIZE: usize = size_of::<u64>();

/// The largest number of pixels for one point on the display.
pub const MAX_SCALE: f32 = 4.;

/// The description of a screenshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contents {
    /// The number of pixels for one point on the display.
    pub scale: f32,
    /// The annotations and the settings.
    pub state: State,
}

/// Explains why a file is not readable.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// The file has another format.
    #[error("the file is not a Shots document")]
    WrongFormat,
    /// A later version of the app created the file.
    #[error("the file needs a newer version of Shots")]
    TooNew,
    /// The description is not valid.
    #[error("the file is damaged: {0}")]
    Damaged(#[from] serde_json::Error),
    /// The description contains a number that is not usable.
    #[error("the file is damaged: a number is out of range")]
    InvalidNumber,
}

/// Creates the content of a file from the description and the PNG data of the
/// original image.
///
/// # Errors
///
/// Returns an error if the description is not serializable.
pub fn write_file(contents: &Contents, png: &[u8]) -> Result<Vec<u8>, serde_json::Error> {
    let description = serde_json::to_vec(contents)?;
    let length = description.len() as u64;
    let mut file =
        Vec::with_capacity(SIGNATURE.len() + 1 + LENGTH_SIZE + description.len() + png.len());
    file.extend_from_slice(&SIGNATURE);
    file.push(VERSION);
    file.extend_from_slice(&length.to_le_bytes());
    file.extend_from_slice(&description);
    file.extend_from_slice(png);
    Ok(file)
}

/// Returns the description and the PNG data of the original image.
///
/// # Errors
///
/// Returns an error if the file has another format or is damaged.
pub fn read_file(file: &[u8]) -> Result<(Contents, &[u8]), ReadError> {
    let rest = file
        .strip_prefix(&SIGNATURE)
        .ok_or(ReadError::WrongFormat)?;
    let (&version, rest) = rest.split_first().ok_or(ReadError::WrongFormat)?;
    if version > VERSION {
        return Err(ReadError::TooNew);
    }
    let (length, rest) = rest
        .split_first_chunk::<LENGTH_SIZE>()
        .ok_or(ReadError::WrongFormat)?;
    let (description, png) = usize::try_from(u64::from_le_bytes(*length))
        .ok()
        .and_then(|length| rest.split_at_checked(length))
        .ok_or(ReadError::WrongFormat)?;
    let contents: Contents = serde_json::from_slice(description)?;
    if !is_usable(&contents) {
        return Err(ReadError::InvalidNumber);
    }
    Ok((contents, png))
}

/// Returns whether the numbers cannot cause problems in calculations.
fn is_usable(contents: &Contents) -> bool {
    /// A larger backdrop needs too much memory.
    const MAX_PADDING: f32 = 2000.;
    let State {
        annotations,
        crop,
        backdrop,
    } = &contents.state;
    let has_valid_backdrop = backdrop.is_none_or(|backdrop| {
        (0. ..=MAX_PADDING).contains(&backdrop.padding)
            && (0. ..=MAX_PADDING).contains(&backdrop.corner_radius)
    });
    (1. ..=MAX_SCALE).contains(&contents.scale)
        && crop.is_none_or(|crop| crop.is_finite())
        && has_valid_backdrop
        && annotations.iter().all(|annotation| annotation.is_usable())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{
        Annotation, AnnotationId, Backdrop, Color, Fill, Method, Shape, Stamp, Style, point, rect,
    };

    const PNG: &[u8] = b"\x89PNG data";

    fn contents() -> Contents {
        let area = rect(1.5, 2., 3., 4.);
        let points = vec![point(0., 1.), point(2., 3.)];
        let center = point(5., 6.);
        let shapes = [
            Shape::Arrow {
                start: center,
                end: point(9., 9.),
                bend: 0.25,
            },
            Shape::Rectangle {
                area,
                rounded: true,
            },
            Shape::Pen { points },
            Shape::Text {
                origin: center,
                text: "行 1\n\"2\"".into(),
            },
            Shape::Number { center, value: 3 },
            Shape::Stamp {
                center,
                stamp: Stamp::Heart,
            },
            Shape::Redaction {
                area,
                method: Method::Blur,
            },
        ];
        let annotations = shapes
            .into_iter()
            .zip(1..)
            .map(|(shape, id)| {
                Arc::new(Annotation {
                    id: AnnotationId(id),
                    shape,
                    style: Style {
                        color: Color::PALETTE[2],
                        width: 3.5,
                        filled: true,
                        outlined: false,
                        shadow: true,
                    },
                })
            })
            .collect();
        Contents {
            scale: 2.,
            state: State {
                annotations,
                crop: Some(rect(1., 2., 30., 40.)),
                backdrop: Some(Backdrop {
                    fill: Fill::PRESETS[1],
                    padding: 40.,
                    corner_radius: 10.,
                    shadow: true,
                }),
            },
        }
    }

    #[test]
    fn reading_returns_what_was_written() {
        let contents = contents();
        let file = write_file(&contents, PNG).unwrap();
        let (read, png) = read_file(&file).unwrap();
        assert_eq!(read, contents);
        assert_eq!(png, PNG);
    }

    #[test]
    fn rejects_other_files() {
        for file in [
            &b""[..],
            b"SHOTS",
            b"SHOTS\x01\x01",
            b"\x89PNG",
            b"SHOTS\x01\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF",
        ] {
            assert!(matches!(read_file(file), Err(ReadError::WrongFormat)));
        }
    }

    #[test]
    fn rejects_files_from_the_future() {
        let mut file = write_file(&contents(), PNG).unwrap();
        file[SIGNATURE.len()] = VERSION + 1;
        assert!(matches!(read_file(&file), Err(ReadError::TooNew)));
    }

    #[test]
    fn rejects_damaged_descriptions() {
        let file = write_file(&contents(), PNG).unwrap();
        let start = SIGNATURE.len() + 1 + LENGTH_SIZE;
        let mut damaged = file.clone();
        damaged[start] = b'x';
        assert!(matches!(read_file(&damaged), Err(ReadError::Damaged(_))));
        assert!(read_file(&file[..start + 10]).is_err());
    }

    #[test]
    fn rejects_numbers_that_are_not_usable() {
        let mut large = contents();
        if let Some(backdrop) = &mut large.state.backdrop {
            backdrop.padding = 1e9;
        }
        let with_scale = |scale| Contents {
            scale,
            ..contents()
        };
        let with_width = |width| {
            let mut contents = contents();
            Arc::make_mut(&mut contents.state.annotations[0])
                .style
                .width = width;
            contents
        };
        for contents in [
            large,
            with_scale(0.),
            with_scale(1e-6),
            with_scale(1e6),
            with_width(0.),
            with_width(1e9),
        ] {
            let file = write_file(&contents, PNG).unwrap();
            assert!(matches!(read_file(&file), Err(ReadError::InvalidNumber)));
        }
    }
}
