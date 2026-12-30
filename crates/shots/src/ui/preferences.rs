//! The window with the settings.

use gpui::{
    App, Context, Div, FocusHandle, KeyDownEvent, PathPromptOptions, Render, SharedString,
    Subscription, Window, div, prelude::*, px, size,
};
use shots_macos::{Shortcut, set_starts_at_login, starts_at_login};

use crate::{
    assets::Icon,
    menu_bar,
    settings::{
        AfterCapture, CaptureKind, CaptureSound, Choice, Delay, FileFormat, Resolution, Settings,
        change,
    },
    theme::{ActiveTheme as _, Theme, follow_appearance},
    ui::components::{
        BUILD, Button, VERSION, close_window, control, radio_group, tooltip, window_root,
    },
    windows,
};

const SIZE: gpui::Size<gpui::Pixels> = size(px(520.), px(520.));
const LABEL_WIDTH: gpui::Pixels = px(176.);

/// The view of the settings.
pub struct Preferences {
    focus: FocusHandle,
    /// The command that waits for a new shortcut.
    recording: Option<CaptureKind>,
    starts_at_login: bool,
    error: Option<SharedString>,
    _subscriptions: [Subscription; 4],
}

/// Shows the window with the settings.
pub fn show(cx: &mut App) {
    windows::show_single("Shots Settings", SIZE, cx, Preferences::new);
}

impl Preferences {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            focus,
            recording: None,
            starts_at_login: starts_at_login(),
            error: None,
            _subscriptions: [
                follow_appearance(window, cx),
                cx.observe_global::<Settings>(|_, cx| cx.notify()),
                // The shortcuts must work in the other apps.
                cx.observe_window_activation(window, |this, window, cx| {
                    if !window.is_window_active() {
                        this.stop_recording(cx);
                    }
                }),
                // The shortcuts must work again after the window closes.
                cx.on_release(|this, cx| {
                    if this.recording.is_some() {
                        menu_bar::resume_shortcuts(cx);
                    }
                }),
            ],
        }
    }

    fn record(&mut self, kind: CaptureKind, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = Some(kind);
        self.focus.focus(window, cx);
        menu_bar::suspend_shortcuts(cx);
        cx.notify();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            menu_bar::resume_shortcuts(cx);
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.recording else {
            return;
        };
        cx.stop_propagation();
        let key = event.keystroke.key.as_str();
        let has_modifiers = event.keystroke.modifiers.modified();
        let shortcut = match (key, has_modifiers) {
            ("escape", false) => {
                self.stop_recording(cx);
                return;
            }
            ("backspace" | "delete", false) => None,
            _ => match Shortcut::from_current_event() {
                Some(shortcut) => Some(shortcut),
                // The user has pressed only a part of the shortcut.
                None => return,
            },
        };
        self.recording = None;
        change(cx, |settings| settings.set_shortcut(kind, shortcut));
        menu_bar::resume_shortcuts(cx);
        cx.notify();
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(folders))) = answer.await {
                cx.update(|cx| change(cx, |settings| settings.folder = folders.into_iter().next()));
            }
        })
        .detach();
    }

    fn change_login_item(&mut self, is_enabled: bool, cx: &mut Context<Self>) {
        self.error = set_starts_at_login(is_enabled)
            .err()
            .map(|error| error.to_string().into());
        self.starts_at_login = starts_at_login();
        cx.notify();
    }

    fn shortcut_row(
        &self,
        kind: CaptureKind,
        settings: &Settings,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_recording = self.recording == Some(kind);
        let text = match (is_recording, settings.shortcut(kind)) {
            (true, _) => "Press the keys".to_owned(),
            (false, Some(shortcut)) => shortcut.label(),
            (false, None) => "None".to_owned(),
        };
        let field = control(kind.label(), gpui::Role::Button, kind.label(), theme)
            .w(px(140.))
            .py(px(3.))
            .rounded(px(6.))
            .text_center()
            .bg(theme.control)
            .when(is_recording, |this| this.border_color(theme.focus_ring))
            .tooltip(tooltip(
                "Click and press the new keys. Delete removes the shortcut. Esc cancels.",
            ))
            .on_click(cx.listener(move |this, _, window, cx| this.record(kind, window, cx)))
            .child(text);
        row(kind.label(), theme, field)
    }
}

/// Creates a line with a name and a control.
fn row(label: &'static str, theme: &Theme, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(px(30.))
        .child(
            div()
                .w(LABEL_WIDTH)
                .flex_none()
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(control)
}

/// Creates a line for a setting with a fixed list of values.
fn choice_row<T: Choice>(
    label: &'static str,
    selected: T,
    theme: &Theme,
    set: fn(&mut Settings, T),
) -> Div {
    let group = radio_group(
        label,
        T::ALL,
        selected,
        T::label,
        theme,
        move |choice, _, cx| change(cx, |settings| set(settings, choice)),
    );
    row(label, theme, group)
}

fn group(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .py_3()
        .border_b_1()
        .border_color(theme.border)
}

impl Render for Preferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let settings = cx.global::<Settings>().clone();
        let shortcuts: Vec<_> = CaptureKind::ALL
            .into_iter()
            .map(|kind| self.shortcut_row(kind, &settings, &theme, cx))
            .collect();
        let preferences = cx.weak_entity();
        let login = radio_group(
            "Start at login",
            &[true, false],
            self.starts_at_login,
            |is_enabled| if is_enabled { "On" } else { "Off" },
            &theme,
            move |is_enabled, _, cx| {
                let _ = preferences.update(cx, |this, cx| this.change_login_item(is_enabled, cx));
            },
        );
        let folder = settings.save_folder();
        let folder_name = folder.file_name().unwrap_or_default().to_string_lossy();
        let folder_button = Button::new("folder", folder_name.into_owned())
            .icon(Icon::Folder)
            .hint(folder.to_string_lossy().into_owned())
            .on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx)));
        let version = match BUILD {
            Some(build) => format!("Shots {VERSION} ({build})"),
            None => format!("Shots {VERSION}"),
        };
        window_root(&theme)
            .track_focus(&self.focus)
            .on_action(close_window)
            .capture_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .px_6()
            .pt_2()
            .pb_4()
            .child(group(&theme).children(shortcuts))
            .child(
                group(&theme)
                    .child(choice_row(
                        "After a capture",
                        settings.after_capture,
                        &theme,
                        |settings, choice: AfterCapture| settings.after_capture = choice,
                    ))
                    .child(choice_row(
                        "Delay of a timed capture",
                        settings.delay,
                        &theme,
                        |settings, choice: Delay| settings.delay = choice,
                    ))
                    .child(choice_row(
                        "Sound",
                        settings.sound,
                        &theme,
                        |settings, choice: CaptureSound| settings.sound = choice,
                    )),
            )
            .child(
                group(&theme)
                    .child(row("Save to", &theme, folder_button))
                    .child(choice_row(
                        "File format",
                        settings.format,
                        &theme,
                        |settings, choice: FileFormat| settings.format = choice,
                    ))
                    .child(choice_row(
                        "Resolution",
                        settings.resolution,
                        &theme,
                        |settings, choice: Resolution| settings.resolution = choice,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .py_3()
                    .child(row("Start at login", &theme, login))
                    .children(
                        self.error
                            .clone()
                            .map(|error| div().text_color(theme.critical).child(error)),
                    ),
            )
            .child(div().flex_1())
            .child(div().text_color(theme.text_muted).child(version))
    }
}
