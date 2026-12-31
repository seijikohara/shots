//! The window with the settings.

use std::rc::Rc;

use gpui_kit::{
    App, Context, Div, Entity, FocusHandle, KeyDownEvent, PathPromptOptions, Render, ScrollHandle,
    SharedString, Subscription, Window,
    component::{ActiveTheme as _, Theme},
    div,
    prelude::*,
    px, size,
};
use shots_macos::{LoginItemStatus, Shortcut};

use crate::{
    assets::IconName,
    login_item::{self, LoginItem, MainApp},
    menu_bar,
    settings::{
        AfterCapture, CaptureKind, CaptureSound, Choice, Delay, FileFormat, Resolution, Settings,
        change,
    },
    theme::follow_appearance,
    ui::{
        components::{
            BUILD, Button, VERSION, close_window, control, radio_group, tooltip, window_root,
        },
        text_field::{TextField, TextFieldEvent},
    },
    windows,
};

const SIZE: gpui_kit::Size<gpui_kit::Pixels> = size(px(520.), px(694.));
const LABEL_WIDTH: gpui_kit::Pixels = px(176.);
/// The name of the setting that starts the app at login.
pub(super) const LOGIN_ITEM_NAME: &str = "Start at login";

/// The name of the setting with the private words.
pub(super) const PRIVATE_WORDS_NAME: &str = "Private words";
/// The height of three lines with private words. A longer list scrolls.
const MAX_WORDS_HEIGHT: gpui_kit::Pixels = px(62.);
const REMOVE_BUTTON_SIZE: gpui_kit::Pixels = px(18.);

/// The number of groups of settings.
const GROUPS: usize = 5;

/// The view of the settings.
pub struct Preferences {
    focus: FocusHandle,
    /// The groups in their order. Each handle knows whether a control of its
    /// group has the keyboard focus.
    groups: [FocusHandle; GROUPS],
    scroll: ScrollHandle,
    /// The command that waits for a new shortcut.
    recording: Option<CaptureKind>,
    pub(super) login_item: Rc<dyn LoginItem>,
    /// The status of the login item when the window last read it.
    pub(super) login_status: LoginItemStatus,
    /// The reason why the last change of the login item failed.
    pub(super) login_error: Option<SharedString>,
    word_field: Entity<TextField>,
    /// The reason why the last private word is not in the list.
    pub(super) words_note: Option<SharedString>,
    _group_subscriptions: [Subscription; GROUPS],
    _subscriptions: [Subscription; 5],
}

/// Shows the window with the settings.
pub fn show(cx: &mut App) {
    windows::show_single("Shots Settings", SIZE, cx, Preferences::new);
}

impl Preferences {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let word_field =
            cx.new(|cx| TextField::new(PRIVATE_WORDS_NAME, "Name of a customer or a project", cx));
        let groups = std::array::from_fn(|_| cx.focus_handle());
        let group_subscriptions = std::array::from_fn(|index| {
            cx.on_focus_in(
                &groups[index],
                window,
                move |this: &mut Self, window, cx| {
                    // The pointer selects only visible controls. A movement during a
                    // click would cancel the click.
                    if window.last_input_was_keyboard() {
                        this.scroll.scroll_to_item(index);
                        // The framework ignores a change while it draws.
                        cx.defer_in(window, |_, _, cx| cx.notify());
                    }
                },
            )
        });
        Self {
            focus,
            groups,
            scroll: ScrollHandle::new(),
            _group_subscriptions: group_subscriptions,
            recording: None,
            login_status: MainApp.status(),
            login_item: Rc::new(MainApp),
            login_error: None,
            words_note: None,
            _subscriptions: [
                cx.subscribe(&word_field, |this, _, event, cx| match event {
                    TextFieldEvent::Change => {
                        this.words_note = None;
                        cx.notify();
                    }
                    TextFieldEvent::Submit => this.add_private_word(cx),
                }),
                follow_appearance(window, cx),
                cx.observe_global::<Settings>(|_, cx| cx.notify()),
                cx.observe_window_activation(window, |this, window, cx| {
                    if window.is_window_active() {
                        this.update_login_status(cx);
                    } else {
                        // The shortcuts must work in the other apps.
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
            word_field,
        }
    }

    /// Moves the text of the field to the list.
    fn add_private_word(&mut self, cx: &mut Context<Self>) {
        let word = self.word_field.read(cx).text().trim().to_owned();
        if word.is_empty() {
            return;
        }
        let mut is_new = false;
        change(cx, |settings| is_new = settings.private_words.add(&word));
        if is_new {
            self.word_field.update(cx, TextField::clear);
        }
        self.words_note = (!is_new).then(|| format!("The list already contains {word}.").into());
        cx.notify();
    }

    fn private_words_row(&self, settings: &Settings, theme: &Theme, cx: &Context<Self>) -> Div {
        let words = settings
            .private_words
            .iter()
            .enumerate()
            .map(|(index, word)| {
                let removed = word.to_owned();
                let label = format!("Remove {word}");
                let selector = label.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .max_w_full()
                    .pl_2()
                    .pr_0p5()
                    .rounded(px(6.))
                    .bg(theme.secondary)
                    .child(div().min_w_0().truncate().child(word.to_owned()))
                    .child(
                        div().debug_selector(|| selector).child(
                            Button::icon_only(("private-word", index), label, IconName::Close)
                                .size(REMOVE_BUTTON_SIZE)
                                .on_click(move |_, _, cx| {
                                    change(cx, |settings| settings.private_words.remove(&removed));
                                }),
                        ),
                    )
            });
        let words: Vec<Div> = words.collect();
        let field = div()
            .flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(
                div()
                    .debug_selector(|| PRIVATE_WORDS_NAME.to_owned())
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .child(self.word_field.clone()),
            )
            .child(
                Button::new("add-private-word", "Add")
                    .hint("Find private text also covers the words in the list")
                    .on_click(cx.listener(|this, _, _, cx| this.add_private_word(cx))),
            );
        group(theme)
            .child(row(PRIVATE_WORDS_NAME, theme, field))
            .when(!words.is_empty(), |this| {
                this.child(
                    div()
                        .id("private-words")
                        .role(gpui_kit::Role::List)
                        .aria_label(PRIVATE_WORDS_NAME)
                        .ml(LABEL_WIDTH)
                        .max_h(MAX_WORDS_HEIGHT)
                        .overflow_y_scroll()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .children(words),
                )
            })
            .children(
                self.words_note
                    .clone()
                    .map(|note| div().ml(LABEL_WIDTH).text_color(theme.danger).child(note)),
            )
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

    /// Reads the status of the login item again. The user can change it in the
    /// System Settings.
    pub(super) fn update_login_status(&mut self, cx: &mut Context<Self>) {
        self.login_status = self.login_item.status();
        cx.notify();
    }

    fn change_login_item(&mut self, is_enabled: bool, cx: &mut Context<Self>) {
        self.login_error = login_item::change(&*self.login_item, is_enabled)
            .err()
            .map(|error| error.to_string().into());
        self.update_login_status(cx);
    }

    fn login_row(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let preferences = cx.weak_entity();
        let options = radio_group(
            LOGIN_ITEM_NAME,
            &[true, false],
            self.login_status == LoginItemStatus::On,
            |is_enabled| if is_enabled { "On" } else { "Off" },
            theme,
            move |is_enabled, _, cx| {
                let _ = preferences.update(cx, |this, cx| this.change_login_item(is_enabled, cx));
            },
        )
        .debug_selector(|| LOGIN_ITEM_NAME.to_owned());
        let note = match (&self.login_error, self.login_status) {
            (Some(error), _) => Some((error.clone(), theme.danger)),
            // The text fits on one line of the window.
            (None, LoginItemStatus::Blocked) => Some((
                "macOS blocks the start. Select On, and allow Shots in the System Settings.".into(),
                theme.muted_foreground,
            )),
            (None, LoginItemStatus::Off | LoginItemStatus::On) => None,
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .py_3()
            .child(row(LOGIN_ITEM_NAME, theme, options))
            .children(note.map(|(text, color)| div().text_color(color).child(text)))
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
        let field = control(kind.label(), gpui_kit::Role::Button, kind.label(), theme)
            .w(px(140.))
            .py(px(3.))
            .rounded(px(6.))
            .text_center()
            .bg(theme.secondary)
            .when(is_recording, |this| this.border_color(theme.ring))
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
                .text_color(theme.muted_foreground)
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
        let folder = settings.save_folder();
        let folder_name = folder.file_name().unwrap_or_default().to_string_lossy();
        let folder_button = Button::new("folder", folder_name.into_owned())
            .icon(IconName::Folder)
            .hint(folder.to_string_lossy().into_owned())
            .on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx)));
        let version = match BUILD {
            Some(build) => format!("Shots {VERSION} ({build})"),
            None => format!("Shots {VERSION}"),
        };
        let groups = [
            group(&theme).children(shortcuts),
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
            self.private_words_row(&settings, &theme, cx),
            self.login_row(&theme, cx),
        ];
        let groups = groups
            .into_iter()
            .zip(&self.groups)
            .map(|(group, focus)| group.track_focus(focus));
        window_root(&theme)
            .track_focus(&self.focus)
            .on_action(close_window)
            .capture_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .id("settings")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px_6()
            .pt_2()
            .pb_4()
            .children(groups)
            .child(div().flex_1())
            .child(div().text_color(theme.muted_foreground).child(version))
    }
}
