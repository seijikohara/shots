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
pub mod login_item;
pub mod menu_bar;
pub mod output;
pub mod painter;
pub mod picture;
pub mod scroll;
pub mod settings;
pub mod theme;
pub mod ui;
pub mod windows;

use std::path::PathBuf;

use futures_channel::mpsc;
use gpui::{Action, App, AppContext as _, ClipboardEntry, QuitMode};
use shots_document::State;
use shots_macos::{
    decode, file_from_url, has_screen_access, protect_unsaved_windows, show_earlier_instance,
};

use crate::{
    actions::{
        About, CaptureArea, CaptureDisplay, CaptureLastArea, CaptureScroll, CaptureText,
        NewFromClipboard, OpenImage, ShowSettings,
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
    let (quit_sender, mut quit_requests) = mpsc::unbounded();
    // The receiver exists until the app quits.
    if !protect_unsaved_windows(move || drop(quit_sender.unbounded_send(()))) {
        log::warn!("The Dock can quit the app without a question");
    }
    let app = gpui_platform::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::Explicit);
    app.on_open_urls(move |urls| {
        // The receiver exists until the app quits.
        let _ = sender.unbounded_send(urls);
    });
    app.on_reopen(|cx| {
        if !windows::has_normal_window(cx) {
            preferences::show(cx);
        }
    });
    app.run(|cx: &mut App| {
        cx.set_global(Theme::for_appearance(cx.window_appearance()));
        cx.set_global(Settings::load());
        actions::init(cx);
        handle_commands_of_every_window(cx);
        windows::follow_open_windows(cx);
        let has_all_shortcuts = menu_bar::init(cx);
        output::remove_drag_files();
        cx.spawn(async move |cx| {
            while let Ok(urls) = urls.recv().await {
                let files = urls.iter().filter_map(|url| file_from_url(url));
                cx.update(|cx| files.for_each(|file| open_file(file, cx)));
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            while quit_requests.recv().await.is_ok() {
                cx.update(|cx| {
                    cx.activate(true);
                    windows::quit(cx);
                });
            }
        })
        .detach();
        if !has_screen_access() {
            permission::show(cx);
        } else if has_all_shortcuts {
            // Otherwise, a message about the shortcut is visible.
            toast::show_shortcut_hint(cx);
        }
    });
}

/// Handles the commands that work without a window.
fn handle_commands_of_every_window(cx: &mut App) {
    cx.on_action(|_: &CaptureArea, cx| capture::start(CaptureKind::Area, cx));
    cx.on_action(|_: &CaptureDisplay, cx| capture::start(CaptureKind::Display, cx));
    cx.on_action(|_: &CaptureLastArea, cx| capture::start(CaptureKind::LastArea, cx));
    cx.on_action(|_: &CaptureText, cx| capture::start(CaptureKind::Text, cx));
    cx.on_action(|_: &CaptureScroll, cx| capture::start(CaptureKind::Scroll, cx));
    on_action_outside_capture(cx, |_: &OpenImage, cx| Editor::open_with_dialog(cx));
    on_action_outside_capture(cx, |_: &NewFromClipboard, cx| open_clipboard(cx));
    on_action_outside_capture(cx, |_: &ShowSettings, cx| preferences::show(cx));
    on_action_outside_capture(cx, |_: &About, cx| preferences::show(cx));
}

/// Handles a command that opens a window. The selection of a screenshot would
/// cover the window.
fn on_action_outside_capture<A: Action>(cx: &mut App, handler: impl Fn(&A, &mut App) + 'static) {
    cx.on_action(move |action: &A, cx| {
        if !capture::is_active(cx) {
            handler(action, cx);
        }
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_can_protect_unsaved_windows() {
        // The framework must have the class that the protection extends.
        assert!(protect_unsaved_windows(|| {}));
    }
}
