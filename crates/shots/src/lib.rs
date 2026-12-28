//! The Shots user interface.
#![allow(
    missing_docs,
    missing_debug_implementations,
    clippy::missing_errors_doc,
    reason = "the library exists only for the app and its tests"
)]

#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;

pub mod actions;
pub mod assets;
pub mod capture;
pub mod menu_bar;
pub mod output;
pub mod painter;
pub mod picture;
pub mod settings;
pub mod theme;
pub mod ui;
pub mod windows;

use std::path::PathBuf;

use futures_channel::mpsc;
use gpui::{App, AppContext as _, ClipboardEntry, QuitMode};
use shots_document::State;
use shots_macos::{decode, file_from_url, has_screen_access, show_earlier_instance};

use crate::{
    actions::{
        About, CaptureArea, CaptureDisplay, CaptureLastArea, CaptureText, NewFromClipboard,
        OpenImage, ShowSettings,
    },
    assets::Assets,
    picture::Picture,
    settings::{CaptureKind, Settings},
    theme::Theme,
    ui::{editor::Editor, permission, preferences, toast},
};

/// Starts the app. The function returns when the app quits, or immediately if
/// the app already runs.
pub fn run() {
    if show_earlier_instance() {
        return;
    }
    let (sender, mut urls) = mpsc::unbounded();
    let app = gpui_platform::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::Explicit);
    app.on_open_urls(move |urls| {
        // The receiver exists until the app quits.
        let _ = sender.unbounded_send(urls);
    });
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            preferences::show(cx);
        }
    });
    app.run(|cx: &mut App| {
        cx.set_global(Theme::for_appearance(cx.window_appearance()));
        cx.set_global(Settings::load());
        actions::init(cx);
        handle_commands_of_every_window(cx);
        windows::follow_open_windows(cx);
        menu_bar::init(cx);
        output::remove_drag_files();
        cx.spawn(async move |cx| {
            while let Ok(urls) = urls.recv().await {
                let files = urls.iter().filter_map(|url| file_from_url(url));
                cx.update(|cx| files.for_each(|file| open_file(file, cx)));
            }
        })
        .detach();
        if has_screen_access() {
            toast::show_shortcut_hint(cx);
        } else {
            permission::show(cx);
        }
    });
}

/// Handles the commands that work without a window.
fn handle_commands_of_every_window(cx: &mut App) {
    cx.on_action(|_: &CaptureArea, cx| capture::start(CaptureKind::Area, cx));
    cx.on_action(|_: &CaptureDisplay, cx| capture::start(CaptureKind::Display, cx));
    cx.on_action(|_: &CaptureLastArea, cx| capture::start(CaptureKind::LastArea, cx));
    cx.on_action(|_: &CaptureText, cx| capture::start(CaptureKind::Text, cx));
    cx.on_action(|_: &OpenImage, cx| Editor::open_with_dialog(cx));
    cx.on_action(|_: &NewFromClipboard, cx| open_clipboard(cx));
    cx.on_action(|_: &ShowSettings, cx| preferences::show(cx));
    cx.on_action(|_: &About, cx| preferences::show(cx));
}

/// Opens an image or a document in a new editor.
pub fn open_file(file: PathBuf, cx: &mut App) {
    let source = file.clone();
    let content = cx.background_spawn(async move { output::load(&source) });
    cx.spawn(async move |cx| {
        let content = content.await;
        cx.update(|cx| match content {
            Ok((picture, state)) => windows::open_editor(picture, state, Some(file), cx),
            Err(error) => {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                toast::show_error(&format!("Cannot open {name}: {error}"), cx);
            }
        });
    })
    .detach();
}

/// Opens the image on the clipboard in a new editor.
pub fn open_clipboard(cx: &mut App) {
    let image = cx.read_from_clipboard().and_then(|item| {
        item.into_entries().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(image),
            _ => None,
        })
    });
    let Some(image) = image else {
        toast::show("The clipboard contains no image", cx);
        return;
    };
    let content = cx.background_spawn(async move { decode(&image.bytes) });
    cx.spawn(async move |cx| {
        let content = content.await;
        cx.update(|cx| match content {
            Ok((bitmap, scale)) => {
                windows::open_editor(Picture::new(bitmap, scale), State::default(), None, cx);
            }
            Err(error) => toast::show_error(&error, cx),
        });
    })
    .detach();
}
