//! The macOS functions that Shots needs.
//!
//! This crate contains all calls to the frameworks of macOS and therefore all
//! `unsafe` code of the app. It does not depend on a user interface framework.

mod capture;
mod codec;
mod convert;
mod defaults;
mod error;
mod hotkey;
mod memory;
mod quit;
mod recognition;
mod render;
mod status_item;
mod system;
mod text;
mod window;

pub use capture::{Capture, Display, Screen, WindowInfo, capture_screens, capture_window};
pub use codec::{Encoding, decode, encode, encode_pdf};
pub use defaults::{read_text, write_text};
pub use error::Error;
pub use hotkey::{HotKeyError, HotKeys, Shortcut};
pub use memory::ImageAllocator;
pub use quit::{allow_quit, protect_unsaved_windows};
pub use recognition::{TextLine, find_private_areas, recognize_text};
pub use render::render;
pub use status_item::{MenuEntry, StatusItem};
pub use system::{
    file_from_url, has_screen_access, open_screen_access_settings, play_capture_sound,
    pointer_position, request_screen_access, reveal_in_finder, set_starts_at_login,
    show_earlier_instance, starts_at_login,
};
pub use text::CoreTextShaper;
pub use window::{NativeWindow, free_closed_windows, pointer_display};
