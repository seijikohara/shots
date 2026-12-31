//! Commands, key bindings, and menus.

use gpui_kit::{
    Action, App, ClickEvent, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, Window, actions,
};
use shots_document::Tool;

use crate::{capture, windows};

/// The key context of every window.
pub const WINDOW_CONTEXT: &str = "Shots";
/// The key context of the editor.
pub const EDITOR_CONTEXT: &str = "Editor";
/// The key context of the editor while the user writes a text.
pub const TEXT_CONTEXT: &str = "TextEdit";
/// The key context of the controls in the editor. Return and Space belong to the
/// control with the keyboard focus.
pub const CONTROLS_CONTEXT: &str = "Controls";
/// The key context of a group of options. The arrow keys belong to the group.
pub const OPTIONS_CONTEXT: &str = "Options";

/// The key that the menu and the tooltip show for [`Delete`].
pub const DELETE_KEY: &str = "backspace";

/// The website of the project.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

actions!(
    shots,
    [
        /// Shows the version of the app.
        About,
        /// Closes the app.
        Quit,
        /// Hides all windows of the app.
        Hide,
        /// Hides the windows of all other apps.
        HideOthers,
        /// Shows the windows of all apps.
        ShowAll,
        /// Shows the settings.
        ShowSettings,
        /// Opens the website of the project.
        OpenWebsite,
        /// Selects an area or a window for a screenshot.
        CaptureArea,
        /// Takes a screenshot of the display with the pointer.
        CaptureDisplay,
        /// Takes a screenshot of the same area as the last time.
        CaptureLastArea,
        /// Copies the text in an area.
        CaptureText,
        /// Takes a screenshot of an area while the user scrolls.
        CaptureScroll,
        /// Opens an image or a document.
        OpenImage,
        /// Opens the image on the clipboard.
        NewFromClipboard,
        /// Closes the window.
        CloseWindow,
        /// Moves the window to the Dock.
        Minimize,
        /// Resizes the window to fit the screen.
        Zoom,
    ]
);

actions!(
    editor,
    [
        /// Reverses the last change.
        Undo,
        /// Repeats the last reversed change.
        Redo,
        /// Copies the selected annotations, or the whole image.
        Copy,
        /// Copies the whole image.
        CopyImage,
        /// Adds the copied annotations.
        Paste,
        /// Adds copies of the selected annotations.
        Duplicate,
        /// Removes the selected annotations.
        Delete,
        /// Selects all annotations.
        SelectAll,
        /// Moves the selection above all other annotations.
        BringToFront,
        /// Moves the selection below all other annotations.
        SendToBack,
        /// Saves the image or the document.
        Save,
        /// Saves the image with another name.
        SaveAs,
        /// Saves a document that stays editable.
        SaveEditable,
        /// Saves an editable copy without the redacted and cropped parts.
        SaveWithoutHiddenContent,
        /// Shows the image in a small window above all apps.
        Pin,
        /// Hides email addresses, numbers, and passwords.
        RedactPrivateText,
        /// Copies the text of the image.
        CopyText,
        /// Shows the image larger.
        ZoomIn,
        /// Shows the image smaller.
        ZoomOut,
        /// Shows the whole image.
        ZoomToFit,
        /// Shows the image in its original size.
        ActualSize,
        /// Applies the crop or finishes a text.
        Confirm,
        /// Ends the current action.
        Cancel,
        /// Starts a new line in a text.
        NewLine,
    ]
);

actions!(
    text_edit,
    [
        Backspace,
        DeleteForward,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        LineStart,
        LineEnd,
        SelectAllText,
        PasteText,
        CutText,
        CopySelection,
    ]
);

/// Selects a tool of the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Action)]
#[action(namespace = editor, no_json)]
pub struct SelectTool(pub Tool);

/// Moves the selection. The unit is one pixel of the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Action)]
#[action(namespace = editor, no_json)]
pub struct Nudge {
    pub x: i8,
    pub y: i8,
}

/// The distance that a nudge with the Shift key moves the selection.
const LARGE_NUDGE: i8 = 10;

/// The tools with their name and their key.
pub const TOOLS: [(Tool, &str, &str); 14] = [
    (Tool::Select, "Select", "v"),
    (Tool::Arrow, "Arrow", "a"),
    (Tool::Line, "Line", "l"),
    (Tool::Rectangle, "Rectangle", "r"),
    (Tool::Ellipse, "Ellipse", "o"),
    (Tool::Pen, "Pen", "p"),
    (Tool::Highlighter, "Highlighter", "h"),
    (Tool::Text, "Text", "t"),
    (Tool::Number, "Number", "n"),
    (Tool::Stamp, "Stamp", "s"),
    (Tool::Spotlight, "Spotlight", "f"),
    (Tool::Redact, "Redact", "x"),
    (Tool::Crop, "Crop", "c"),
    (Tool::Backdrop, "Backdrop", "b"),
];

/// Registers the key bindings and the commands that work without a window.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| windows::quit(cx));
    cx.on_action(|_: &Hide, cx| {
        // The user could not end a hidden selection.
        if !capture::is_active(cx) {
            cx.hide();
        }
    });
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &OpenWebsite, cx| cx.open_url(REPOSITORY));

    let window = Some(WINDOW_CONTEXT);
    let editor = Some(EDITOR_CONTEXT);
    // Letters, arrows, and editing commands must reach a text.
    let outside_text = Some("Editor && !TextEdit");
    let outside_options = Some("Editor && !TextEdit && !Options");
    let text = Some(TEXT_CONTEXT);
    let text_outside_options = Some("TextEdit && !Options");
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-,", ShowSettings, None),
        KeyBinding::new("cmd-o", OpenImage, None),
        KeyBinding::new("cmd-n", NewFromClipboard, None),
        KeyBinding::new("cmd-w", CloseWindow, window),
        KeyBinding::new("cmd-m", Minimize, window),
    ]);
    cx.bind_keys([
        KeyBinding::new("cmd-z", Undo, editor),
        KeyBinding::new("shift-cmd-z", Redo, editor),
        KeyBinding::new("cmd-s", Save, editor),
        KeyBinding::new("shift-cmd-s", SaveAs, editor),
        KeyBinding::new("alt-cmd-s", SaveEditable, editor),
        KeyBinding::new("alt-shift-cmd-s", SaveWithoutHiddenContent, editor),
        KeyBinding::new("shift-cmd-c", CopyImage, editor),
        KeyBinding::new("cmd-p", Pin, editor),
        KeyBinding::new("shift-cmd-x", RedactPrivateText, editor),
        KeyBinding::new("alt-cmd-c", CopyText, editor),
        KeyBinding::new("cmd-=", ZoomIn, editor),
        // The key that types a plus sign needs Shift on most keyboards.
        KeyBinding::new("cmd-+", ZoomIn, editor),
        KeyBinding::new("cmd--", ZoomOut, editor),
        KeyBinding::new("cmd-9", ZoomToFit, editor),
        KeyBinding::new("cmd-0", ActualSize, editor),
        KeyBinding::new("escape", Cancel, editor),
        KeyBinding::new("cmd-enter", Confirm, editor),
        KeyBinding::new("cmd-c", Copy, outside_text),
        KeyBinding::new("cmd-v", Paste, outside_text),
        KeyBinding::new("cmd-d", Duplicate, outside_text),
        KeyBinding::new("cmd-a", SelectAll, outside_text),
        KeyBinding::new("shift-cmd-]", BringToFront, outside_text),
        KeyBinding::new("shift-cmd-[", SendToBack, outside_text),
        // A menu of macOS shows the first key of a command.
        KeyBinding::new(DELETE_KEY, Delete, outside_text),
        KeyBinding::new("delete", Delete, outside_text),
        KeyBinding::new("enter", Confirm, Some("Editor && !TextEdit && !Controls")),
    ]);
    for (key, large_key, x, y) in [
        ("left", "shift-left", -1, 0),
        ("right", "shift-right", 1, 0),
        ("up", "shift-up", 0, -1),
        ("down", "shift-down", 0, 1),
    ] {
        let large = Nudge {
            x: x * LARGE_NUDGE,
            y: y * LARGE_NUDGE,
        };
        cx.bind_keys([
            KeyBinding::new(key, Nudge { x, y }, outside_options),
            KeyBinding::new(large_key, large, outside_options),
        ]);
    }
    cx.bind_keys(TOOLS.map(|(tool, _, key)| KeyBinding::new(key, SelectTool(tool), outside_text)));
    cx.bind_keys([
        KeyBinding::new("enter", NewLine, Some("TextEdit && !Controls")),
        KeyBinding::new("backspace", Backspace, text),
        KeyBinding::new("delete", DeleteForward, text),
        KeyBinding::new("left", Left, text_outside_options),
        KeyBinding::new("right", Right, text_outside_options),
        KeyBinding::new("up", Up, text_outside_options),
        KeyBinding::new("down", Down, text_outside_options),
        KeyBinding::new("shift-left", SelectLeft, text),
        KeyBinding::new("shift-right", SelectRight, text),
        KeyBinding::new("shift-up", SelectUp, text),
        KeyBinding::new("shift-down", SelectDown, text),
        KeyBinding::new("cmd-left", LineStart, text),
        KeyBinding::new("cmd-right", LineEnd, text),
        KeyBinding::new("home", LineStart, text),
        KeyBinding::new("end", LineEnd, text),
        KeyBinding::new("cmd-a", SelectAllText, text),
        KeyBinding::new("cmd-v", PasteText, text),
        KeyBinding::new("cmd-x", CutText, text),
        KeyBinding::new("cmd-c", CopySelection, text),
    ]);
    cx.set_menus(menus());
}

/// Returns a click handler that runs `action`. Buttons, menus, and keys
/// therefore share one implementation.
pub fn dispatch(
    action: impl Action + Clone,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx)
}

fn menus() -> Vec<Menu> {
    let menu = |name: &'static str, items: Vec<MenuItem>| Menu::new(name).items(items);
    vec![
        menu(
            "Shots",
            vec![
                MenuItem::action("About Shots", About),
                MenuItem::separator(),
                MenuItem::action("Settings…", ShowSettings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide Shots", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit Shots", Quit),
            ],
        ),
        menu(
            "File",
            vec![
                MenuItem::action("Capture Area or Window", CaptureArea),
                MenuItem::action("Capture Display", CaptureDisplay),
                MenuItem::action("Capture Last Area", CaptureLastArea),
                MenuItem::action("Copy Text from the Screen", CaptureText),
                MenuItem::action("Capture While You Scroll", CaptureScroll),
                MenuItem::separator(),
                MenuItem::action("New from Clipboard", NewFromClipboard),
                MenuItem::action("Open…", OpenImage),
                MenuItem::separator(),
                MenuItem::action("Save", Save),
                MenuItem::action("Save As…", SaveAs),
                MenuItem::action("Save Editable Document…", SaveEditable),
                MenuItem::action(
                    "Save a Copy without the Hidden Content…",
                    SaveWithoutHiddenContent,
                ),
                MenuItem::separator(),
                MenuItem::action("Close", CloseWindow),
            ],
        ),
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Undo", Undo, OsAction::Undo),
                MenuItem::os_action("Redo", Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::action("Copy Image", CopyImage),
                MenuItem::action("Copy Text of the Image", CopyText),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::action("Duplicate", Duplicate),
                MenuItem::action("Delete", Delete),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Bring to Front", BringToFront),
                MenuItem::action("Send to Back", SendToBack),
                MenuItem::separator(),
                MenuItem::action("Redact Private Text", RedactPrivateText),
            ],
        ),
        menu(
            "Tools",
            TOOLS
                .iter()
                .map(|&(tool, name, _)| MenuItem::action(name, SelectTool(tool)))
                .collect(),
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Zoom In", ZoomIn),
                MenuItem::action("Zoom Out", ZoomOut),
                MenuItem::action("Zoom to Fit", ZoomToFit),
                MenuItem::action("Actual Size", ActualSize),
                MenuItem::separator(),
                MenuItem::action("Pin above All Windows", Pin),
            ],
        ),
        menu(
            "Window",
            vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
            ],
        ),
        menu(
            "Help",
            vec![MenuItem::action("Shots on GitHub", OpenWebsite)],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    #[test]
    fn every_tool_has_its_own_key() {
        for (index, (tool, name, key)) in TOOLS.iter().enumerate() {
            for (other_tool, other_name, other_key) in &TOOLS[index + 1..] {
                assert_ne!(tool, other_tool);
                assert_ne!(name, other_name);
                assert_ne!(key, other_key);
            }
        }
    }

    #[gpui_kit::test]
    fn the_menu_shows_the_backspace_key_for_delete(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init(cx);
            let bindings = cx.key_bindings();
            let bindings = bindings.borrow();
            let mut keys = bindings
                .bindings_for_action(&Delete)
                .map(|binding| binding.keystrokes()[0].inner().key.clone());
            // A menu of macOS shows the first key of a command.
            assert_eq!(keys.next().as_deref(), Some("backspace"));
            assert_eq!(keys.next().as_deref(), Some("delete"));
        });
    }
}
