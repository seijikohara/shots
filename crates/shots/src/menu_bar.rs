//! The menu in the menu bar of macOS and the shortcuts that work in every app.

use futures_channel::mpsc;
use gpui_kit::{App, Global};
use shots_macos::{HotKeys, MenuEntry, Shortcut, StatusItem};

use crate::{
    capture, open_clipboard,
    settings::{CaptureKind, Choice as _, Settings},
    ui::{editor::Editor, preferences, toast},
    windows,
};

/// The icon of macOS for the menu bar.
const SYMBOL: &str = "camera.viewfinder";

/// A command of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Capture(CaptureKind),
    CaptureLater,
    OpenClipboard,
    OpenFile,
    ShowSettings,
    Quit,
}

impl Command {
    const ALL: [Self; 10] = [
        Self::Capture(CaptureKind::Area),
        Self::Capture(CaptureKind::Display),
        Self::Capture(CaptureKind::LastArea),
        Self::Capture(CaptureKind::Text),
        Self::Capture(CaptureKind::Scroll),
        Self::CaptureLater,
        Self::OpenClipboard,
        Self::OpenFile,
        Self::ShowSettings,
        Self::Quit,
    ];

    /// Returns whether a line separates the command from the previous one.
    const fn starts_group(self) -> bool {
        matches!(
            self,
            Self::CaptureLater | Self::OpenClipboard | Self::ShowSettings | Self::Quit
        )
    }

    fn title(self, settings: &Settings) -> String {
        match self {
            Self::Capture(kind) => kind.label().to_owned(),
            Self::CaptureLater => format!("Capture in {}", settings.delay.label()),
            Self::OpenClipboard => "New from Clipboard".to_owned(),
            Self::OpenFile => "Open…".to_owned(),
            Self::ShowSettings => "Settings…".to_owned(),
            Self::Quit => "Quit Shots".to_owned(),
        }
    }

    fn run(self, cx: &mut App) {
        match self {
            Self::Capture(kind) => capture::start(kind, cx),
            Self::CaptureLater => capture::start_later(cx.global::<Settings>().delay, cx),
            Self::OpenClipboard => open_clipboard(cx),
            Self::OpenFile => {
                cx.activate(true);
                Editor::open_with_dialog(cx);
            }
            Self::ShowSettings => preferences::show(cx),
            Self::Quit => windows::quit(cx),
        }
    }
}

/// An event from macOS. The handlers run outside the updates of GPUI.
enum Event {
    HotKey(Shortcut),
    /// The index of a command.
    Menu(isize),
}

struct MenuBar {
    status: Option<StatusItem>,
    hot_keys: Option<HotKeys>,
}

impl Global for MenuBar {}

/// Adds the icon to the menu bar and registers the shortcuts. Returns whether
/// all shortcuts work.
pub fn init(cx: &mut App) -> bool {
    let (hot_key_sender, mut events) = mpsc::unbounded();
    let menu_sender = hot_key_sender.clone();
    // The receiver exists until the app quits.
    let hot_keys = HotKeys::new(move |shortcut| {
        let _ = hot_key_sender.unbounded_send(Event::HotKey(shortcut));
    });
    let status = StatusItem::new(SYMBOL, "Shots", move |tag| {
        let _ = menu_sender.unbounded_send(Event::Menu(tag));
    });
    cx.set_global(MenuBar { status, hot_keys });
    let has_all_shortcuts = update(cx);
    cx.observe_global::<Settings>(|cx| {
        update(cx);
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            cx.update(|cx| handle(&event, cx));
        }
    })
    .detach();
    has_all_shortcuts
}

fn handle(event: &Event, cx: &mut App) {
    match *event {
        Event::HotKey(shortcut) => {
            if let Some(kind) = cx.global::<Settings>().command_for(shortcut) {
                capture::start(kind, cx);
            }
        }
        Event::Menu(tag) => {
            let command = usize::try_from(tag)
                .ok()
                .and_then(|index| Command::ALL.get(index));
            if let Some(command) = command {
                command.run(cx);
            }
        }
    }
}

/// Shows the current settings in the menu and registers the shortcuts again.
/// Returns whether all shortcuts work.
fn update(cx: &mut App) -> bool {
    let settings = cx.global::<Settings>().clone();
    if let Some(status) = &cx.global::<MenuBar>().status {
        status.set_menu(&entries(&settings));
    }
    let shortcuts = CaptureKind::ALL
        .into_iter()
        .filter_map(|kind| settings.shortcut(kind));
    let errors = replace_hot_keys(shortcuts, cx);
    if let Some(error) = errors.first() {
        toast::show_error(error, cx);
    }
    errors.is_empty()
}

fn replace_hot_keys(shortcuts: impl IntoIterator<Item = Shortcut>, cx: &mut App) -> Vec<String> {
    let Some(hot_keys) = &mut cx.global_mut::<MenuBar>().hot_keys else {
        return Vec::new();
    };
    hot_keys
        .replace(shortcuts)
        .iter()
        .map(ToString::to_string)
        .collect()
}

/// Disables the shortcuts while the user records a new one.
pub fn suspend_shortcuts(cx: &mut App) {
    if cx.has_global::<MenuBar>() {
        replace_hot_keys([], cx);
    }
}

/// Enables the shortcuts again.
pub fn resume_shortcuts(cx: &mut App) {
    if cx.has_global::<MenuBar>() {
        update(cx);
    }
}

/// Shows a short text next to the icon. An empty text removes it.
pub fn set_title(title: &str, cx: &App) {
    if let Some(MenuBar {
        status: Some(status),
        ..
    }) = cx.try_global::<MenuBar>()
    {
        status.set_title(title);
    }
}

fn entries(settings: &Settings) -> Vec<MenuEntry> {
    let commands = Command::ALL.into_iter().zip(0..);
    commands
        .flat_map(|(command, tag)| {
            let entry = MenuEntry::Command {
                title: command.title(settings),
                shortcut: match command {
                    Command::Capture(kind) => settings.shortcut(kind),
                    _ => None,
                },
                tag,
            };
            let separator = command.starts_group().then_some(MenuEntry::Separator);
            separator.into_iter().chain([entry])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_shows_the_shortcuts() {
        let mut settings = Settings::default();
        let shortcut = "⌥⇧⌘4".parse().unwrap();
        settings.set_shortcut(CaptureKind::Area, Some(shortcut));
        let entries = entries(&settings);
        assert_eq!(
            entries[0],
            MenuEntry::Command {
                title: "Capture area or window".to_owned(),
                shortcut: Some(shortcut),
                tag: 0,
            }
        );
        assert!(entries.iter().any(|entry| matches!(
            entry,
            MenuEntry::Command { title, .. } if title == "Capture in 5 s"
        )));
    }

    #[test]
    fn every_menu_entry_belongs_to_a_command() {
        let commands = entries(&Settings::default());
        let tags = commands.iter().filter_map(|entry| match entry {
            MenuEntry::Command { tag, .. } => Some(*tag),
            MenuEntry::Separator => None,
        });
        assert!(tags.eq(0..Command::ALL.len() as isize));
    }
}
