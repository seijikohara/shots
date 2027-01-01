//! The window with the settings.

use std::rc::Rc;

use gpui_kit::{
    Action, App, Context, Div, Entity, FocusHandle, IntoElement, KeyDownEvent, PathPromptOptions,
    Render, Role, SharedString, Subscription, Window,
    component::{
        ActiveTheme as _, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        input::{self, Input, InputEvent, InputState},
        radio::RadioGroup,
        setting::{
            SettingField, SettingGroup, SettingItem, SettingPage, Settings as SettingsPages,
            SettingsState,
        },
        status_bar::StatusBar,
        tag::Tag,
        tooltip::Tooltip,
    },
    div,
    prelude::*,
    px, size, text,
};
use shots_macos::{LoginItemStatus, Shortcut};

#[cfg(any(test, feature = "fixtures"))]
use gpui_kit::component::setting::SelectIndex;

use crate::{
    actions::{Copy, Delete, Paste, Redo, SelectAll, Undo},
    assets::IconName,
    login_item::{self, LoginItem, MainApp},
    menu_bar,
    settings::{CaptureKind, CaptureSound, Choice, Settings, change},
    theme::follow_appearance,
    ui::components::{BUILD, VERSION, close_window, window_root},
    windows,
};

pub const SIZE: gpui_kit::Size<gpui_kit::Pixels> = size(px(740.), px(420.));
const SIDEBAR_WIDTH: gpui_kit::Pixels = px(180.);
const SHORTCUT_WIDTH: gpui_kit::Pixels = px(140.);
/// The name of the setting that starts the app at login.
pub(super) const LOGIN_ITEM_NAME: &str = "Start at login";

/// The name of the setting with the private words.
pub(super) const PRIVATE_WORDS_NAME: &str = "Private words";
/// The height of five lines with private words. A longer list scrolls.
const MAX_WORDS_HEIGHT: gpui_kit::Pixels = px(140.);
/// The longest line of a tooltip with the path of a folder.
const PATH_WIDTH: gpui_kit::Pixels = px(360.);

/// The view of the settings.
pub struct Preferences {
    focus: FocusHandle,
    /// The selected page.
    pages: Entity<SettingsState>,
    /// The command that waits for a new shortcut.
    pub(super) recording: Option<CaptureKind>,
    pub(super) login_item: Rc<dyn LoginItem>,
    /// The status of the login item when the window last read it.
    pub(super) login_status: LoginItemStatus,
    /// The reason why the last change of the login item failed.
    pub(super) login_error: Option<SharedString>,
    pub(super) word_field: Entity<InputState>,
    /// The word in the field that the list already contains.
    known_word: Option<String>,
    _subscriptions: [Subscription; 6],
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
            cx.new(|cx| InputState::new(window, cx).placeholder("Name of a customer or a project"));
        let pages = cx.new(|cx| SettingsState::new(window, cx));
        Self {
            focus,
            recording: None,
            login_status: MainApp.status(),
            login_item: Rc::new(MainApp),
            login_error: None,
            known_word: None,
            _subscriptions: [
                cx.subscribe_in(
                    &word_field,
                    window,
                    |this, _, event, window, cx| match event {
                        InputEvent::Change => this.forget_known_word(cx),
                        InputEvent::PressEnter { .. } => this.add_private_word(window, cx),
                        InputEvent::Focus | InputEvent::Blur => {}
                    },
                ),
                // Another page hides the shortcut, and its fields need the keys.
                cx.observe(&pages, |this, _, cx| this.stop_recording(cx)),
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
            pages,
            word_field,
        }
    }

    /// Shows a page. The first page has the index 0.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn select_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let index = SelectIndex {
            page_ix: page,
            group_ix: None,
        };
        self.pages
            .update(cx, |pages, cx| pages.set_selected_index(index, cx));
    }

    /// Moves the text of the field to the list.
    fn add_private_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let word = self.word_field.read(cx).value().trim().to_owned();
        if word.is_empty() {
            return;
        }
        let mut is_new = false;
        change(cx, |settings| is_new = settings.private_words.add(&word));
        if is_new {
            self.word_field
                .update(cx, |field, cx| field.set_value("", window, cx));
        }
        self.known_word = (!is_new).then_some(word);
        cx.notify();
    }

    /// Removes the note about the word after the user changes the text. The
    /// Return key also reports a change, but the text stays the same.
    fn forget_known_word(&mut self, cx: &mut Context<Self>) {
        if self.known_word.as_deref() != Some(self.word_field.read(cx).value().trim()) {
            self.known_word = None;
            cx.notify();
        }
    }

    /// Returns the reason why the last private word is not in the list.
    pub(super) fn words_note(&self) -> Option<String> {
        let word = self.known_word.as_ref()?;
        Some(format!("The list already contains {word}."))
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

    fn remove_login_item(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_login_item(false, cx);
        if self.login_status != LoginItemStatus::Blocked {
            // The button disappears, but the window needs the keyboard focus.
            self.focus.focus(window, cx);
        }
    }

    fn general_page(&self, cx: &Context<Self>) -> SettingPage {
        let theme = cx.theme();
        let note = match (&self.login_error, self.login_status) {
            (Some(error), _) => Some((error.clone(), theme.danger)),
            (None, LoginItemStatus::Blocked) => Some((
                "macOS blocks the start. Turn on the switch, and allow Shots in the \
                 System Settings. Remove deletes the entry from the login items."
                    .into(),
                theme.muted_foreground,
            )),
            (None, LoginItemStatus::Off | LoginItemStatus::On) => None,
        };
        let is_on = self.login_status == LoginItemStatus::On;
        let is_blocked = self.login_status == LoginItemStatus::Blocked;
        let preferences = cx.weak_entity();
        let remove = preferences.clone();
        let login_item = SettingField::switch(
            move |_| is_on,
            move |is_enabled, cx| {
                let _ = preferences.update(cx, |this, cx| this.change_login_item(is_enabled, cx));
            },
        );
        let mut group = SettingGroup::new()
            .item(SettingItem::new(LOGIN_ITEM_NAME, login_item).id(LOGIN_ITEM_NAME));
        if let Some((text, color)) = note {
            group = group.footer(move |_, _| {
                let preferences = remove.clone();
                // The switch of a blocked login item is off, so it cannot remove
                // the login item.
                let remove = is_blocked.then(|| {
                    Button::new("remove-login-item")
                        .outline()
                        .small()
                        .label("Remove")
                        .on_click(move |_, window, cx| {
                            let _ = preferences
                                .update(cx, |this, cx| this.remove_login_item(window, cx));
                        })
                });
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .child(div().text_sm().text_color(color).child(text!(text.clone())))
                    .children(remove)
            });
        }
        page("General").group(group)
    }

    fn capture_page() -> SettingPage {
        let sound = SettingField::switch(
            |cx| cx.global::<Settings>().sound == CaptureSound::On,
            |is_on, cx| {
                let sound = if is_on {
                    CaptureSound::On
                } else {
                    CaptureSound::Off
                };
                change(cx, |settings| settings.sound = sound);
            },
        );
        page("Capture").group(
            SettingGroup::new()
                .item(choice(
                    "After a capture",
                    |settings| settings.after_capture,
                    |settings, choice| settings.after_capture = choice,
                ))
                .item(choice(
                    "Delay of a timed capture",
                    |settings| settings.delay,
                    |settings, choice| settings.delay = choice,
                ))
                .item(SettingItem::new("Sound", sound).id("Sound")),
        )
    }

    fn shortcuts_page(&self, cx: &Context<Self>) -> SettingPage {
        let rows = CaptureKind::ALL.map(|kind| self.shortcut_row(kind, cx));
        page("Shortcuts")
            .description(
                "Click a shortcut, and press the new keys. Delete removes the shortcut. \
                 Esc cancels.",
            )
            .group(SettingGroup::new().items(rows))
    }

    /// Creates a button that waits for the keys of a new shortcut.
    ///
    /// The library shows shortcuts but does not record them, so the window reads
    /// the keys.
    fn shortcut_row(&self, kind: CaptureKind, cx: &Context<Self>) -> SettingItem {
        let is_recording = self.recording == Some(kind);
        let preferences = cx.weak_entity();
        let field = SettingField::render(move |_, _, cx| {
            let shortcut = cx.global::<Settings>().shortcut(kind);
            let text = match (is_recording, shortcut) {
                (true, _) => "Press the keys".to_owned(),
                (false, Some(shortcut)) => shortcut.label(),
                (false, None) => "None".to_owned(),
            };
            let preferences = preferences.clone();
            Button::new(kind.label())
                .outline()
                .small()
                .w(SHORTCUT_WIDTH)
                .accessibility_label(format!("{}: {text}", kind.label()))
                .label(text)
                .selected(is_recording)
                .on_click(move |_, window, cx| {
                    let _ = preferences.update(cx, |this, cx| this.record(kind, window, cx));
                })
        });
        SettingItem::new(kind.label(), field)
    }

    fn files_page(cx: &Context<Self>) -> SettingPage {
        let preferences = cx.weak_entity();
        let folder = SettingField::render(move |_, _, cx| {
            let folder = cx.global::<Settings>().save_folder();
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            let location = SharedString::from(folder.to_string_lossy().into_owned());
            let preferences = preferences.clone();
            // The tooltip of a button does not wrap a long path.
            div()
                .id("folder-location")
                .tooltip(move |window, cx| {
                    Tooltip::new(location.clone())
                        .max_w(PATH_WIDTH)
                        .build(window, cx)
                })
                .child(
                    Button::new("folder")
                        .outline()
                        .small()
                        .icon(IconName::Folder)
                        .accessibility_label(format!("Save to {name}"))
                        .label(name.into_owned())
                        .on_click(move |_, _, cx| {
                            let _ = preferences.update(cx, |this, cx| this.choose_folder(cx));
                        }),
                )
        });
        page("Files").group(
            SettingGroup::new()
                .item(SettingItem::new("Save to", folder))
                .item(choice(
                    "File format",
                    |settings| settings.format,
                    |settings, choice| settings.format = choice,
                ))
                .item(choice(
                    "Resolution",
                    |settings| settings.resolution,
                    |settings, choice| settings.resolution = choice,
                )),
        )
    }

    fn private_words_page(&self, cx: &Context<Self>) -> SettingPage {
        let preferences = cx.weak_entity();
        let field = self.word_field.clone();
        let note = self.words_note();
        let words = SettingItem::render(move |_, _, cx| {
            let preferences = preferences.clone();
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            with_edit_menu(div())
                                .debug_selector(|| PRIVATE_WORDS_NAME.to_owned())
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&field).small().aria_label(PRIVATE_WORDS_NAME)),
                        )
                        .child(
                            Button::new("add-private-word")
                                .outline()
                                .small()
                                .label("Add")
                                .on_click(move |_, window, cx| {
                                    let _ = preferences
                                        .update(cx, |this, cx| this.add_private_word(window, cx));
                                }),
                        ),
                )
                .children(note.clone().map(|note| {
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(text!(note))
                }))
                .children(private_words(cx))
        });
        page("Private text")
            .description("Find private text also covers the words in the list.")
            .group(SettingGroup::new().item(words))
    }
}

/// Returns the list of the private words, or `None` if there are none.
fn private_words(cx: &App) -> Option<impl IntoElement + use<>> {
    let words = &cx.global::<Settings>().private_words;
    let words: Vec<Tag> = words
        .iter()
        .enumerate()
        .map(|(index, word)| {
            let removed = word.to_owned();
            Tag::secondary()
                .max_w_full()
                .gap_1()
                .pr_0p5()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(text!(id = ("word", index), removed.clone())),
                )
                .child(
                    Button::new(("private-word", index))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Close)
                        .tooltip(format!("Remove {word}"))
                        .on_click(move |_, _, cx| {
                            change(cx, |settings| settings.private_words.remove(&removed));
                        }),
                )
        })
        .collect();
    (!words.is_empty()).then(|| {
        div()
            .id("private-words")
            .debug_selector(|| "private-words".to_owned())
            .role(Role::List)
            .aria_label(PRIVATE_WORDS_NAME)
            .max_h(MAX_WORDS_HEIGHT)
            .overflow_y_scroll()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(words)
    })
}

/// Sends the commands of the Edit menu to the text field inside `element`. The
/// menu contains the commands of the editor, which the library does not know.
fn with_edit_menu<E: InteractiveElement>(element: E) -> E {
    fn send<A: Action>(command: impl Action + Clone) -> impl Fn(&A, &mut Window, &mut App) {
        move |_, window, cx| window.dispatch_action(command.boxed_clone(), cx)
    }
    element
        .on_action(send::<Undo>(input::Undo))
        .on_action(send::<Redo>(input::Redo))
        .on_action(send::<Copy>(input::Copy))
        .on_action(send::<Paste>(input::Paste))
        .on_action(send::<Delete>(input::Backspace))
        .on_action(send::<SelectAll>(input::SelectAll))
}

fn page(title: &'static str) -> SettingPage {
    SettingPage::new(title).resettable(false)
}

/// Creates a line for a setting with a fixed list of values.
fn choice<T: Choice>(
    label: &'static str,
    get: fn(&Settings) -> T,
    set: fn(&mut Settings, T),
) -> SettingItem {
    let field = SettingField::render(move |_, _, cx| {
        let selected = get(cx.global::<Settings>());
        div().id(label).role(Role::Group).aria_label(label).child(
            RadioGroup::horizontal(label)
                .children(T::ALL.iter().map(|choice| choice.label()))
                .selected_index(T::ALL.iter().position(|choice| *choice == selected))
                .on_change(move |index, _, cx| {
                    let choice = T::ALL[*index];
                    change(cx, |settings| set(settings, choice));
                }),
        )
    });
    SettingItem::new(label, field)
}

impl Render for Preferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let version = match BUILD {
            Some(build) => format!("Shots {VERSION} ({build})"),
            None => format!("Shots {VERSION}"),
        };
        let pages: Div = div().flex_1().min_h_0().child(
            SettingsPages::new("settings")
                .state(&self.pages)
                .searchable(false)
                .sidebar_width(SIDEBAR_WIDTH)
                .page(self.general_page(cx))
                .page(Self::capture_page())
                .page(self.shortcuts_page(cx))
                .page(Self::files_page(cx))
                .page(self.private_words_page(cx)),
        );
        window_root(cx.theme())
            .track_focus(&self.focus)
            .on_action(close_window)
            .capture_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .child(pages)
            .child(StatusBar::new().flex_none().child(text!(version)))
    }
}
