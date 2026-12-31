//! A short message at the lower edge of the display.

use std::{fmt::Display, path::PathBuf, time::Duration};

use gpui::{
    App, Bounds, ClipboardItem, Context, Global, Render, SharedString, Task, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point,
    prelude::*, px, size,
};
use shots_macos::{NativeWindow, TextLine, reveal_in_finder};

use crate::{
    settings::{CaptureKind, Settings},
    theme::ActiveTheme as _,
    ui::{components::floating, editor::count},
    windows,
};

const SIZE: gpui::Size<gpui::Pixels> = size(px(560.), px(64.));
/// The distance to the lower edge of the display.
const MARGIN: gpui::Pixels = px(110.);
const DURATION: Duration = Duration::from_secs(3);
/// The user needs more time to read an error.
const ERROR_DURATION: Duration = Duration::from_secs(8);

/// The current message.
#[derive(Default)]
struct Current {
    window: Option<WindowHandle<Toast>>,
    task: Option<Task<()>>,
}

impl Global for Current {}

struct Toast {
    message: SharedString,
    /// A click shows this file in the Finder.
    file: Option<PathBuf>,
}

/// Shows a message for some seconds.
pub fn show(message: impl Into<SharedString>, cx: &mut App) {
    open(message.into(), None, DURATION, cx);
}

/// Shows a message, and a warning after it.
pub fn show_with_warning(message: &str, warning: Option<&str>, cx: &mut App) {
    let (message, duration) = add_warning(message, warning);
    open(message, None, duration, cx);
}

/// Shows that the app wrote a file, and a warning after it.
pub fn show_file(file: PathBuf, warning: Option<&str>, cx: &mut App) {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let message = format!("Saved {name}. Click to show it in the Finder");
    let (message, duration) = add_warning(&message, warning);
    open(message, Some(file), duration, cx);
}

/// Returns the whole text and its duration.
fn add_warning(message: &str, warning: Option<&str>) -> (SharedString, Duration) {
    match warning {
        Some(warning) => (format!("{message}. {warning}").into(), ERROR_DURATION),
        None => (message.to_owned().into(), DURATION),
    }
}

/// Shows why a command failed.
pub fn show_error(error: &(impl Display + ?Sized), cx: &mut App) {
    log::error!("{error}");
    open(error.to_string().into(), None, ERROR_DURATION, cx);
}

/// Shows how to take a screenshot. The app has no window after the start.
pub fn show_shortcut_hint(cx: &mut App) {
    let shortcut = cx.global::<Settings>().shortcut(CaptureKind::Area);
    let message = match shortcut {
        Some(shortcut) => format!(
            "Shots is ready. Press {} to take a screenshot",
            shortcut.label()
        ),
        None => "Shots is ready. Use the icon in the menu bar to take a screenshot".to_owned(),
    };
    show(message, cx);
}

/// Copies recognized text and returns a message about the result.
pub fn copy_lines(lines: &[TextLine], cx: &mut App) -> String {
    if lines.is_empty() {
        return "Found no text".to_owned();
    }
    let text: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    cx.write_to_clipboard(ClipboardItem::new_string(text.join("\n")));
    format!("Copied {} of text", count(lines.len(), "line"))
}

/// Removes the message. Returns whether a message was visible.
pub fn dismiss(cx: &mut App) -> bool {
    let current = std::mem::take(cx.default_global::<Current>());
    let Some(window) = current.window else {
        return false;
    };
    windows::close(window, cx);
    true
}

fn open(message: SharedString, file: Option<PathBuf>, duration: Duration, cx: &mut App) {
    dismiss(cx);
    let display_id = windows::display_with_pointer(cx);
    let display = windows::display_size(display_id, cx);
    let origin = point(
        (display.width - SIZE.width) / 2.,
        display.height - SIZE.height - MARGIN,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, SIZE))),
        titlebar: None,
        kind: WindowKind::PopUp,
        display_id,
        is_movable: false,
        show: false,
        focus: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    };
    let window = cx.open_window(options, |_, cx| cx.new(|_| Toast { message, file }));
    let task = cx.spawn(async move |cx| {
        let window = match window.await {
            Ok(window) => window,
            Err(error) => {
                log::error!("Cannot show a message: {error}");
                return;
            }
        };
        cx.update(|cx| cx.default_global::<Current>().window = Some(window));
        let native = window.update(cx, |_, window, _| NativeWindow::new(window));
        if let Ok(Some(native)) = native {
            native.float_above_windows();
        }
        cx.background_executor().timer(duration).await;
        cx.update(|cx| {
            windows::close(window, cx);
            cx.default_global::<Current>().window = None;
        });
    });
    cx.default_global::<Current>().task = Some(task);
}

impl Render for Toast {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("toast")
            .role(gpui::Role::Status)
            .aria_label(self.message.clone())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, window, _| {
                if let Some(file) = &this.file {
                    reveal_in_finder(file);
                }
                window.remove_window();
            }))
            .child(
                floating(cx.theme())
                    .max_w(SIZE.width - px(32.))
                    .px_4()
                    .py_2()
                    .text_size(px(13.))
                    .child(self.message.clone()),
            )
    }
}
