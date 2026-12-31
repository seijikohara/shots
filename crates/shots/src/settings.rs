//! The settings that the app keeps between two starts.

use std::{path::PathBuf, time::Duration};

use gpui_kit::{App, Global};
use shots_document::PrivateWords;
use shots_macos::{Encoding, Shortcut, read_text, write_text};

/// The name of the save folder in the user defaults.
const FOLDER_KEY: &str = "SaveFolder";
/// The name of the private words in the user defaults.
const PRIVATE_WORDS_KEY: &str = "PrivateWords";
/// The text for a command without a shortcut.
const NO_SHORTCUT: &str = "None";

/// A setting with a fixed list of values.
pub trait Choice: Copy + Default + PartialEq + 'static {
    /// The name of the setting in the user defaults.
    const KEY: &'static str;
    const ALL: &'static [Self];

    /// Returns a short text. The user defaults contain the same text.
    fn label(self) -> &'static str;

    /// Returns the value with the given label, or the default value.
    fn from_label(label: Option<&str>) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|choice| Some(choice.label()) == label)
            .unwrap_or_default()
    }
}

/// What happens with a new screenshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AfterCapture {
    /// Opens the editor.
    #[default]
    Edit,
    /// Copies the image without a window.
    Copy,
    /// Writes a file without a window.
    Save,
}

impl Choice for AfterCapture {
    const KEY: &'static str = "AfterCapture";
    const ALL: &'static [Self] = &[Self::Edit, Self::Copy, Self::Save];

    fn label(self) -> &'static str {
        match self {
            Self::Edit => "Open the editor",
            Self::Copy => "Copy",
            Self::Save => "Save",
        }
    }
}

/// The type of saved files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileFormat {
    #[default]
    Png,
    Jpeg,
    Heic,
    Pdf,
}

impl Choice for FileFormat {
    const KEY: &'static str = "FileFormat";
    const ALL: &'static [Self] = &[Self::Png, Self::Jpeg, Self::Heic, Self::Pdf];

    fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Heic => "HEIC",
            Self::Pdf => "PDF",
        }
    }
}

impl FileFormat {
    /// Returns the extension of the file name.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Heic => "heic",
            Self::Pdf => "pdf",
        }
    }

    /// Returns the format for an extension in any case.
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "heic" => Some(Self::Heic),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    /// Returns the encoding, or `None` for a PDF document.
    pub fn encoding(self) -> Option<Encoding> {
        match self {
            Self::Png => Some(Encoding::Png),
            Self::Jpeg => Some(Encoding::Jpeg),
            Self::Heic => Some(Encoding::Heic),
            Self::Pdf => None,
        }
    }
}

/// The number of pixels in copied and saved images.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Resolution {
    /// The pixels of the display.
    #[default]
    Full,
    /// One pixel for each point. Images from a Retina display have a quarter of
    /// the pixels.
    Points,
}

impl Choice for Resolution {
    const KEY: &'static str = "Resolution";
    const ALL: &'static [Self] = &[Self::Full, Self::Points];

    fn label(self) -> &'static str {
        match self {
            Self::Full => "All pixels",
            Self::Points => "1x",
        }
    }
}

/// The time before a delayed capture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delay {
    Three,
    #[default]
    Five,
    Ten,
}

impl Choice for Delay {
    const KEY: &'static str = "Delay";
    const ALL: &'static [Self] = &[Self::Three, Self::Five, Self::Ten];

    fn label(self) -> &'static str {
        match self {
            Self::Three => "3 s",
            Self::Five => "5 s",
            Self::Ten => "10 s",
        }
    }
}

impl Delay {
    pub fn duration(self) -> Duration {
        Duration::from_secs(match self {
            Self::Three => 3,
            Self::Five => 5,
            Self::Ten => 10,
        })
    }
}

/// Whether the app plays a sound after a capture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureSound {
    #[default]
    On,
    Off,
}

impl Choice for CaptureSound {
    const KEY: &'static str = "CaptureSound";
    const ALL: &'static [Self] = &[Self::On, Self::Off];

    fn label(self) -> &'static str {
        match self {
            Self::On => "On",
            Self::Off => "Off",
        }
    }
}

/// A command that works in every app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureKind {
    /// The user selects an area or a window.
    Area,
    /// The whole display with the pointer.
    Display,
    /// The same area as the last time.
    LastArea,
    /// The text in an area.
    Text,
    /// An area whose content the user scrolls.
    Scroll,
}

impl CaptureKind {
    pub const ALL: [Self; 5] = [
        Self::Area,
        Self::Display,
        Self::LastArea,
        Self::Text,
        Self::Scroll,
    ];

    /// Returns the name of the command.
    pub fn label(self) -> &'static str {
        match self {
            Self::Area => "Capture area or window",
            Self::Display => "Capture display",
            Self::LastArea => "Capture last area",
            Self::Text => "Copy text from the screen",
            Self::Scroll => "Capture while you scroll",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Area => "ShortcutArea",
            Self::Display => "ShortcutDisplay",
            Self::LastArea => "ShortcutLastArea",
            Self::Text => "ShortcutText",
            Self::Scroll => "ShortcutScroll",
        }
    }

    /// Returns the shortcut of a new installation. macOS uses the same digits
    /// without the option key. Another app can already use further shortcuts.
    fn default_shortcut(self) -> &'static str {
        match self {
            Self::Area => "⌥⇧⌘4",
            Self::Display => "⌥⇧⌘3",
            Self::LastArea => "⌥⇧⌘5",
            Self::Text => "⌥⇧⌘6",
            Self::Scroll => NO_SHORTCUT,
        }
    }
}

/// The choices of the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub after_capture: AfterCapture,
    pub format: FileFormat,
    pub resolution: Resolution,
    pub delay: Delay,
    pub sound: CaptureSound,
    /// The folder for saved files, or `None` for the desktop.
    pub folder: Option<PathBuf>,
    /// The words that the search for private text also covers.
    pub private_words: PrivateWords,
    shortcuts: [Option<Shortcut>; CaptureKind::ALL.len()],
}

impl Global for Settings {}

impl Settings {
    /// Reads the settings from the user defaults of macOS.
    pub fn load() -> Self {
        Self::read_from(read_text)
    }

    fn read_from(read_text: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            after_capture: read(&read_text),
            format: read(&read_text),
            resolution: read(&read_text),
            delay: read(&read_text),
            sound: read(&read_text),
            folder: read_text(FOLDER_KEY)
                .filter(|folder| !folder.is_empty())
                .map(PathBuf::from),
            private_words: PrivateWords::from_lines(
                &read_text(PRIVATE_WORDS_KEY).unwrap_or_default(),
            ),
            shortcuts: CaptureKind::ALL
                .map(|kind| parse_shortcut(kind, read_text(kind.key()).as_deref())),
        }
    }

    /// Returns the settings of a new installation.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn with_default_shortcuts() -> Self {
        Self {
            shortcuts: CaptureKind::ALL.map(|kind| parse_shortcut(kind, None)),
            ..Self::default()
        }
    }

    /// Writes each setting with its name.
    fn write_to(&self, write_text: impl Fn(&str, &str)) {
        write(self.after_capture, &write_text);
        write(self.format, &write_text);
        write(self.resolution, &write_text);
        write(self.delay, &write_text);
        write(self.sound, &write_text);
        let folder = self
            .folder
            .as_deref()
            .map(|folder| folder.to_string_lossy());
        write_text(FOLDER_KEY, &folder.unwrap_or_default());
        write_text(PRIVATE_WORDS_KEY, &self.private_words.to_lines());
        for kind in CaptureKind::ALL {
            let shortcut = self.shortcut(kind);
            let text = shortcut.map_or_else(|| NO_SHORTCUT.to_owned(), |value| value.to_string());
            write_text(kind.key(), &text);
        }
    }

    /// Returns the folder for saved files.
    pub fn save_folder(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(|| {
            let home = std::env::home_dir().unwrap_or_default();
            home.join("Desktop")
        })
    }

    /// Returns the shortcut of a command.
    pub fn shortcut(&self, kind: CaptureKind) -> Option<Shortcut> {
        self.shortcuts[kind as usize]
    }

    /// Changes the shortcut of a command. Another command with the same shortcut
    /// loses it.
    pub fn set_shortcut(&mut self, kind: CaptureKind, shortcut: Option<Shortcut>) {
        for other in &mut self.shortcuts {
            if other.is_some() && *other == shortcut {
                *other = None;
            }
        }
        self.shortcuts[kind as usize] = shortcut;
    }

    /// Returns the command with the given shortcut.
    pub fn command_for(&self, shortcut: Shortcut) -> Option<CaptureKind> {
        CaptureKind::ALL
            .into_iter()
            .find(|&kind| self.shortcut(kind) == Some(shortcut))
    }
}

/// The function that saves a setting. Without the global value, the settings
/// belong to the user defaults of macOS. Tests must not change them.
pub struct Storage(pub fn(&str, &str));

impl Global for Storage {}

/// Changes the settings and saves them.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut settings = cx.global::<Settings>().clone();
    change(&mut settings);
    if settings != *cx.global::<Settings>() {
        let write_text = cx.try_global::<Storage>().map_or(write_text as _, |s| s.0);
        settings.write_to(write_text);
        cx.set_global(settings);
    }
}

fn parse_shortcut(kind: CaptureKind, text: Option<&str>) -> Option<Shortcut> {
    match text {
        Some(NO_SHORTCUT) => None,
        text => text
            .and_then(|text| text.parse().ok())
            .or_else(|| kind.default_shortcut().parse().ok()),
    }
}

fn read<T: Choice>(read_text: impl Fn(&str) -> Option<String>) -> T {
    T::from_label(read_text(T::KEY).as_deref())
}

fn write<T: Choice>(choice: T, write_text: impl Fn(&str, &str)) {
    write_text(T::KEY, choice.label());
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::HashMap};

    use super::*;

    #[test]
    fn the_settings_survive_a_restart() {
        let mut settings = Settings::with_default_shortcuts();
        settings.format = FileFormat::Heic;
        settings.folder = Some(PathBuf::from("/tmp/a b"));
        settings.private_words = PrivateWords::from_lines("Project Falcon\nアクメ");
        settings.set_shortcut(CaptureKind::Text, None);
        let storage = RefCell::new(HashMap::new());
        settings.write_to(|key, text| {
            storage.borrow_mut().insert(key.to_owned(), text.to_owned());
        });
        let read = Settings::read_from(|key| storage.borrow().get(key).cloned());
        assert_eq!(read, settings);
        let new = Settings::read_from(|_| None);
        assert_eq!(new, Settings::with_default_shortcuts());
    }

    fn labels_are_unique<T: Choice + std::fmt::Debug>() {
        for &choice in T::ALL {
            assert_eq!(T::from_label(Some(choice.label())), choice);
        }
        assert_eq!(T::from_label(Some("unknown")), T::default());
        assert_eq!(T::from_label(None), T::default());
    }

    #[test]
    fn every_choice_survives_a_restart() {
        labels_are_unique::<AfterCapture>();
        labels_are_unique::<FileFormat>();
        labels_are_unique::<Resolution>();
        labels_are_unique::<Delay>();
        labels_are_unique::<CaptureSound>();
    }

    #[test]
    fn the_extension_selects_the_format() {
        for &format in FileFormat::ALL {
            assert_eq!(FileFormat::from_extension(format.extension()), Some(format));
        }
        assert_eq!(FileFormat::from_extension("JPEG"), Some(FileFormat::Jpeg));
        assert_eq!(FileFormat::from_extension("txt"), None);
    }

    #[test]
    fn only_the_scroll_command_has_no_default_shortcut() {
        for kind in CaptureKind::ALL {
            let has_shortcut = parse_shortcut(kind, None).is_some();
            assert_eq!(has_shortcut, kind != CaptureKind::Scroll, "{kind:?}");
            assert_eq!(
                parse_shortcut(kind, Some("damaged")),
                parse_shortcut(kind, None)
            );
            assert_eq!(parse_shortcut(kind, Some(NO_SHORTCUT)), None);
        }
    }

    #[test]
    fn a_shortcut_belongs_to_one_command() {
        let shortcut: Shortcut = "⌥⌘1".parse().unwrap();
        let mut settings = Settings::default();
        settings.set_shortcut(CaptureKind::Area, Some(shortcut));
        settings.set_shortcut(CaptureKind::Text, Some(shortcut));
        assert_eq!(settings.shortcut(CaptureKind::Area), None);
        assert_eq!(settings.command_for(shortcut), Some(CaptureKind::Text));
        settings.set_shortcut(CaptureKind::Text, None);
        assert_eq!(settings.command_for(shortcut), None);
    }
}
