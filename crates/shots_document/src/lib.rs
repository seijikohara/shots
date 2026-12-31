//! The model of an annotated screenshot.
//!
//! This crate contains no user interface and no calls to the operating system,
//! so every part of it is easy to test.
//!
//! # Overview
//!
//! A [`Document`] contains the annotations of a screenshot and the history of
//! the changes. It does not contain the pixels, which can be large. The caller
//! owns them and implements [`Pixels`].
//!
//! A [`Composer`] converts a document to simple [`Item`]s. The window and the
//! exported image draw the same items, so both look the same.

#![forbid(unsafe_code)]

mod annotation;
mod backdrop;
mod bitmap;
mod color;
mod composer;
mod document;
mod file;
mod geometry;
mod iban;
mod opacity;
mod path;
mod private_words;
mod redaction;
mod scene;
mod sensitive;
mod shadow;
mod stitch;
mod text;
mod tool;

pub use annotation::{Annotation, AnnotationId, Handle, Shape, Stamp, Style};
pub use backdrop::{Backdrop, Fill, Layer, frame};
pub use bitmap::{BYTES_PER_PIXEL, Bitmap, Pixels};
pub use color::{Color, ParseColorError};
pub use composer::{Composer, Composition};
pub use document::{Document, Order, Redactions, State};
pub use file::{Contents, MAX_SCALE, ReadError, read_file, write_file};
pub use geometry::{Point, Rect, Size, point, rect, size, snap_to_45_degrees, snap_to_square};
pub use path::{Path, Segment};
pub use private_words::PrivateWords;
pub use redaction::{Method, blur, pixelate};
pub use scene::{Item, bounds, dimming, draw};
pub use sensitive::{SensitiveKind, find_sensitive};
pub use stitch::{Step, StitchError, Stitcher, Unclear};
pub use text::{TextLayout, TextLine, TextShaper};
pub use tool::{Tool, ToolOptions};
