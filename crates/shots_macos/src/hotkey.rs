//! Keyboard shortcuts that work in every app.

use std::{fmt, str::FromStr};

use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSEventType};

/// The keys that a shortcut can contain, with the key code of macOS and the
/// label on the keyboard.
const KEYS: &[(u16, Code, &str)] = &[
    (0, Code::KeyA, "A"),
    (1, Code::KeyS, "S"),
    (2, Code::KeyD, "D"),
    (3, Code::KeyF, "F"),
    (4, Code::KeyH, "H"),
    (5, Code::KeyG, "G"),
    (6, Code::KeyZ, "Z"),
    (7, Code::KeyX, "X"),
    (8, Code::KeyC, "C"),
    (9, Code::KeyV, "V"),
    (11, Code::KeyB, "B"),
    (12, Code::KeyQ, "Q"),
    (13, Code::KeyW, "W"),
    (14, Code::KeyE, "E"),
    (15, Code::KeyR, "R"),
    (16, Code::KeyY, "Y"),
    (17, Code::KeyT, "T"),
    (18, Code::Digit1, "1"),
    (19, Code::Digit2, "2"),
    (20, Code::Digit3, "3"),
    (21, Code::Digit4, "4"),
    (22, Code::Digit6, "6"),
    (23, Code::Digit5, "5"),
    (24, Code::Equal, "="),
    (25, Code::Digit9, "9"),
    (26, Code::Digit7, "7"),
    (27, Code::Minus, "-"),
    (28, Code::Digit8, "8"),
    (29, Code::Digit0, "0"),
    (30, Code::BracketRight, "]"),
    (31, Code::KeyO, "O"),
    (32, Code::KeyU, "U"),
    (33, Code::BracketLeft, "["),
    (34, Code::KeyI, "I"),
    (35, Code::KeyP, "P"),
    (37, Code::KeyL, "L"),
    (38, Code::KeyJ, "J"),
    (39, Code::Quote, "'"),
    (40, Code::KeyK, "K"),
    (41, Code::Semicolon, ";"),
    (42, Code::Backslash, "\\"),
    (43, Code::Comma, ","),
    (44, Code::Slash, "/"),
    (45, Code::KeyN, "N"),
    (46, Code::KeyM, "M"),
    (47, Code::Period, "."),
    (49, Code::Space, "Space"),
    (50, Code::Backquote, "`"),
    (96, Code::F5, "F5"),
    (97, Code::F6, "F6"),
    (98, Code::F7, "F7"),
    (99, Code::F3, "F3"),
    (100, Code::F8, "F8"),
    (101, Code::F9, "F9"),
    (103, Code::F11, "F11"),
    (105, Code::F13, "F13"),
    (107, Code::F14, "F14"),
    (109, Code::F10, "F10"),
    (111, Code::F12, "F12"),
    (113, Code::F15, "F15"),
    (118, Code::F4, "F4"),
    (120, Code::F2, "F2"),
    (122, Code::F1, "F1"),
];

/// The modifier keys in the order of macOS menus.
const MODIFIERS: [(Modifiers, char, NSEventModifierFlags); 4] = [
    (Modifiers::CONTROL, '⌃', NSEventModifierFlags::Control),
    (Modifiers::ALT, '⌥', NSEventModifierFlags::Option),
    (Modifiers::SHIFT, '⇧', NSEventModifierFlags::Shift),
    (Modifiers::META, '⌘', NSEventModifierFlags::Command),
];

/// A combination of modifier keys and one other key.
///
/// The text format is the same as in macOS menus, for example `⌥⇧⌘4`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    modifiers: Modifiers,
    code: Code,
}

/// Explains why a shortcut does not work.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HotKeyError {
    /// The text does not describe a shortcut.
    #[error("`{0}` is not a shortcut")]
    Invalid(String),
    /// Another app uses the shortcut.
    #[error("{0} is not available, because another app uses it")]
    Unavailable(Shortcut),
}

impl Shortcut {
    /// Returns the shortcut of the event that AppKit currently handles, or
    /// `None` if the event is not a usable key press.
    ///
    /// A shortcut needs the command, the control, or the option key. Function
    /// keys work alone.
    pub fn from_current_event() -> Option<Self> {
        let application = NSApplication::sharedApplication(MainThreadMarker::new()?);
        let event = application.currentEvent()?;
        if event.r#type() != NSEventType::KeyDown {
            return None;
        }
        Self::new(event.keyCode(), event.modifierFlags())
    }

    fn new(key_code: u16, flags: NSEventModifierFlags) -> Option<Self> {
        let &(_, code, label) = KEYS.iter().find(|(known, ..)| *known == key_code)?;
        let modifiers = MODIFIERS
            .iter()
            .filter(|(.., flag)| flags.contains(*flag))
            .fold(Modifiers::empty(), |all, (modifier, ..)| all | *modifier);
        let is_function_key = label.len() > 1 && label.starts_with('F');
        let has_modifier =
            modifiers.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META);
        (is_function_key || has_modifier).then_some(Self { modifiers, code })
    }

    /// Returns the label of the key without the modifier keys.
    pub fn key_label(self) -> &'static str {
        KEYS.iter()
            .find(|(_, code, _)| *code == self.code)
            .map_or("", |&(.., label)| label)
    }

    /// Returns the modifier keys for a menu item.
    pub(crate) fn flags(self) -> NSEventModifierFlags {
        MODIFIERS
            .iter()
            .filter(|(modifier, ..)| self.modifiers.contains(*modifier))
            .fold(NSEventModifierFlags::empty(), |all, (.., flag)| all | *flag)
    }

    fn hot_key(self) -> HotKey {
        HotKey::new(Some(self.modifiers), self.code)
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (modifier, symbol, _) in MODIFIERS {
            if self.modifiers.contains(modifier) {
                write!(formatter, "{symbol}")?;
            }
        }
        formatter.write_str(self.key_label())
    }
}

impl FromStr for Shortcut {
    type Err = HotKeyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut modifiers = Modifiers::empty();
        let mut rest = text;
        for (modifier, symbol, _) in MODIFIERS {
            if let Some(after) = rest.strip_prefix(symbol) {
                modifiers |= modifier;
                rest = after;
            }
        }
        KEYS.iter()
            .find(|(.., label)| *label == rest)
            .map(|&(_, code, _)| Self { modifiers, code })
            .ok_or_else(|| HotKeyError::Invalid(text.to_owned()))
    }
}

/// The active shortcuts of the app.
///
/// macOS removes the shortcuts when this value is dropped.
pub struct HotKeys {
    manager: GlobalHotKeyManager,
    active: Vec<Shortcut>,
}

impl HotKeys {
    /// Prepares the shortcuts. macOS calls `on_press` on the main thread.
    ///
    /// Call this function only once and only on the main thread.
    pub fn new(on_press: impl Fn(Shortcut) + Send + Sync + 'static) -> Option<Self> {
        MainThreadMarker::new()?;
        let manager = GlobalHotKeyManager::new()
            .inspect_err(|error| log::error!("The shortcuts are not available: {error}"))
            .ok()?;
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state() == HotKeyState::Pressed
                && let Some(shortcut) = shortcut_with_id(event.id())
            {
                on_press(shortcut);
            }
        }));
        Some(Self {
            manager,
            active: Vec::new(),
        })
    }

    /// Replaces all shortcuts. Returns an error for each shortcut that is not
    /// available.
    pub fn replace(&mut self, shortcuts: impl IntoIterator<Item = Shortcut>) -> Vec<HotKeyError> {
        for shortcut in self.active.drain(..) {
            if let Err(error) = self.manager.unregister(shortcut.hot_key()) {
                log::warn!("The shortcut {shortcut} stays active: {error}");
            }
        }
        let mut errors = Vec::new();
        for shortcut in shortcuts {
            match self.manager.register(shortcut.hot_key()) {
                Ok(()) => self.active.push(shortcut),
                Err(error) => {
                    log::warn!("The shortcut {shortcut} is not available: {error}");
                    errors.push(HotKeyError::Unavailable(shortcut));
                }
            }
        }
        errors
    }
}

impl fmt::Debug for HotKeys {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HotKeys")
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

/// Finds a shortcut by the identifier of its hot key. The identifier contains
/// the modifier keys and the key.
fn shortcut_with_id(id: u32) -> Option<Shortcut> {
    let modifiers = Modifiers::from_bits_truncate(id >> 16);
    KEYS.iter()
        .map(|&(_, code, _)| Shortcut { modifiers, code })
        .find(|shortcut| shortcut.hot_key().id() == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_format_keeps_the_shortcut() {
        for text in ["⌥⇧⌘4", "⌃⌥⇧⌘Space", "⌘,", "F6", "⇧⌘]"] {
            let shortcut: Shortcut = text.parse().unwrap();
            assert_eq!(shortcut.to_string(), text);
            assert_eq!(shortcut_with_id(shortcut.hot_key().id()), Some(shortcut));
        }
        for text in ["", "⌘", "⌘⌥4", "4x", "⌘Enter"] {
            assert!(text.parse::<Shortcut>().is_err(), "{text}");
        }
    }

    #[test]
    fn a_letter_needs_a_modifier_key() {
        const KEY_A: u16 = 0;
        const KEY_F5: u16 = 96;
        const KEY_ESCAPE: u16 = 53;
        let command = NSEventModifierFlags::Command;
        let shift = NSEventModifierFlags::Shift;
        assert_eq!(Shortcut::new(KEY_A, shift), None);
        assert_eq!(Shortcut::new(KEY_ESCAPE, command), None);
        let text = |shortcut: Option<Shortcut>| shortcut.map(|shortcut| shortcut.to_string());
        assert_eq!(
            text(Shortcut::new(KEY_A, command | shift)).as_deref(),
            Some("⇧⌘A")
        );
        assert_eq!(
            text(Shortcut::new(KEY_F5, NSEventModifierFlags::empty())).as_deref(),
            Some("F5")
        );
    }

    #[test]
    fn every_key_is_unique() {
        for (index, (key_code, code, label)) in KEYS.iter().enumerate() {
            for (other_key_code, other_code, other_label) in &KEYS[index + 1..] {
                assert_ne!(key_code, other_key_code);
                assert_ne!(code, other_code);
                assert_ne!(label, other_label);
            }
        }
    }
}
