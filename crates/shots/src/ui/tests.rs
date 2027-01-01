//! Tests of the windows with simulated input.

use std::{path::PathBuf, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyWindowHandle, App, Context, Entity, HeadlessAppContext, Modifiers, MouseButton,
    NoopTextSystem, Pixels, Point, Render, TestAppContext, VisualTestContext, Window, point, px,
    size, test::TestWindowExt as _,
};
use shots_document::{Color, Method, Pixels as _, PrivateWords, Shape, State, Tool};
use shots_macos::{LoginItemStatus, decode, encode};

use crate::{
    actions::{self, CloseWindow, Copy, Delete, Paste, Quit, SelectAll, SelectTool, Undo},
    assets::Assets,
    fixtures,
    login_item::fake::FakeLoginItem,
    output::Job,
    settings::{CaptureKind, FileFormat, Resolution, Settings, Storage},
    theme,
    ui::{
        components::VERSION,
        editor::Editor,
        overlay::{Overlay, Purpose},
        preferences::{self, LOGIN_ITEM_NAME, PRIVATE_WORDS_NAME, Preferences},
    },
    windows,
};

/// A window that shows the fixture at a zoom of 50 % of its pixels.
const WINDOW: gpui_kit::Size<Pixels> = size(px(1_180.), px(800.));
/// The position of the upper left corner of the image in the window.
const ORIGIN: (f32, f32) = (143., 106.);

/// Returns the position in the window for a position in points of the image.
fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(ORIGIN.0 + x), px(ORIGIN.1 + y))
}

/// Sets the state that every window needs.
fn init(cx: &mut App) {
    gpui_kit::init(cx);
    theme::init(cx);
    cx.set_global(Settings::default());
    cx.set_global(Storage(|_, _| {}));
    actions::init(cx);
}

fn open(state: State, cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    open_file(state, None, cx)
}

fn open_file(
    state: State,
    file: Option<PathBuf>,
    cx: &mut TestAppContext,
) -> (Entity<Editor>, &mut VisualTestContext) {
    cx.update(init);
    open_view(WINDOW, cx, |window, cx| {
        Editor::new(fixtures::screenshot(), state, file, window, cx)
    })
}

/// Opens a window with the same root as in the app.
fn open_view<V: Render + 'static>(
    size: gpui_kit::Size<Pixels>,
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (Entity<V>, &mut VisualTestContext) {
    let window = cx.open_window(size, |window, cx| windows::root(window, cx, build));
    let window = AnyWindowHandle::from(window);
    let view = cx.update(|cx| {
        let views = windows::windows_with(cx).into_iter();
        let mut views = views.filter(|(handle, _)| *handle == window);
        views.next().unwrap().1
    });
    let cx = VisualTestContext::from_window(window, cx).into_mut();
    cx.run_until_parked();
    (view, cx)
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    drag_with(cx, from, to, Modifiers::default());
}

fn drag_with(
    cx: &mut VisualTestContext,
    from: Point<Pixels>,
    to: Point<Pixels>,
    modifiers: Modifiers,
) {
    cx.simulate_mouse_move(from, None, modifiers);
    cx.simulate_mouse_down(from, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(to, MouseButton::Left, modifiers);
    cx.simulate_mouse_up(to, MouseButton::Left, modifiers);
}

fn state(editor: &Entity<Editor>, cx: &VisualTestContext) -> State {
    editor.read_with(cx, |editor, _| editor.state().clone())
}

#[gpui_kit::test]
fn a_drag_draws_an_arrow(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 200.));
    let drawn = state(&editor, cx);
    let [arrow] = drawn.annotations.as_slice() else {
        panic!("{} annotations", drawn.annotations.len());
    };
    let Shape::Arrow { start, end, .. } = arrow.shape else {
        panic!("{:?}", arrow.shape);
    };
    // The picture has two pixels for each point.
    assert_eq!(start, shots_document::point(200., 200.));
    assert_eq!(end, shots_document::point(600., 400.));

    cx.simulate_keystrokes("cmd-z");
    assert_eq!(state(&editor, cx), State::default());
    cx.simulate_keystrokes("shift-cmd-z");
    assert_eq!(state(&editor, cx), drawn);
}

#[gpui_kit::test]
fn a_click_without_a_drag_draws_nothing(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_click(at(100., 100.), Modifiers::default());
    assert_eq!(state(&editor, cx), State::default());
}

#[gpui_kit::test]
fn the_keyboard_writes_a_text(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("t");
    cx.simulate_click(at(300., 300.), Modifiers::default());
    // The letters are also the keys of tools.
    cx.simulate_input("save");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("ox");
    cx.simulate_keystrokes("shift-left backspace escape");
    let texts = |state: &State| -> Vec<String> {
        let shapes = state.annotations.iter().map(|annotation| &annotation.shape);
        shapes
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(texts(&state(&editor, cx)), ["save\no"]);

    // The whole text is one step.
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(state(&editor, cx), State::default());
    cx.simulate_keystrokes("shift-cmd-z");
    assert_eq!(texts(&state(&editor, cx)), ["save\no"]);

    // An empty text disappears.
    cx.simulate_click(at(300., 300.), Modifiers::default());
    cx.simulate_keystrokes("cmd-a backspace escape");
    assert_eq!(texts(&state(&editor, cx)), Vec::<String>::new());
}

#[gpui_kit::test]
fn the_selection_moves_and_disappears(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("r");
    drag(cx, at(100., 100.), at(200., 150.));
    let area = |state: &State| match state.annotations.first()?.shape {
        Shape::Rectangle { area, .. } => Some(area),
        _ => None,
    };
    let original = area(&state(&editor, cx)).unwrap();

    // The border of a rectangle without a fill reacts to the pointer.
    cx.simulate_keystrokes("v");
    drag(cx, at(120., 100.), at(130., 130.));
    let moved = area(&state(&editor, cx)).unwrap();
    assert_eq!(moved, original.translated(shots_document::point(20., 60.)));
    cx.simulate_keystrokes("right shift-down");
    let nudged = area(&state(&editor, cx)).unwrap();
    assert_eq!(nudged, moved.translated(shots_document::point(1., 10.)));

    cx.simulate_keystrokes("cmd-d");
    assert_eq!(state(&editor, cx).annotations.len(), 2);
    cx.simulate_keystrokes("backspace");
    assert_eq!(state(&editor, cx).annotations.len(), 1);
    cx.simulate_keystrokes("cmd-a cmd-c backspace cmd-v");
    assert_eq!(state(&editor, cx).annotations.len(), 1);
}

#[gpui_kit::test]
fn a_handle_changes_the_size(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("r");
    drag(cx, at(100., 100.), at(200., 150.));
    // The new shape is selected, so the drawing tool changes it.
    drag(cx, at(200., 150.), at(300., 250.));
    let state = state(&editor, cx);
    let [rectangle] = state.annotations.as_slice() else {
        panic!("{} annotations", state.annotations.len());
    };
    let Shape::Rectangle { area, .. } = rectangle.shape else {
        panic!("{:?}", rectangle.shape);
    };
    assert_eq!(area, shots_document::rect(200., 200., 400., 300.));
}

#[gpui_kit::test]
fn a_crop_changes_the_size_of_the_result(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(300., 150.));
    assert_eq!(state(&editor, cx).crop, None, "Return applies the crop");
    cx.simulate_keystrokes("enter");
    let area = shots_document::rect(200., 100., 400., 200.);
    assert_eq!(state(&editor, cx).crop, Some(area));

    cx.simulate_keystrokes("c escape");
    assert_eq!(state(&editor, cx).crop, Some(area), "Esc keeps the crop");
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(state(&editor, cx).crop, None);
}

#[gpui_kit::test]
fn the_shift_key_selects_several_annotations(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("l");
    for y in [100., 200., 300.] {
        drag(cx, at(100., y), at(200., y));
    }
    cx.simulate_keystrokes("v");
    cx.simulate_click(at(150., 100.), Modifiers::default());
    cx.simulate_click(at(150., 300.), Modifiers::shift());
    cx.simulate_keystrokes("backspace");
    assert_eq!(state(&editor, cx).annotations.len(), 1);

    // A drag on an empty place selects the annotations in the area.
    drag(cx, at(80., 180.), at(220., 220.));
    cx.simulate_keystrokes("delete");
    assert_eq!(state(&editor, cx).annotations.len(), 0);
}

#[gpui_kit::test]
fn numbers_count_up(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("n");
    for x in [100., 200., 300.] {
        cx.simulate_click(at(x, 100.), Modifiers::default());
    }
    let state = state(&editor, cx);
    let values: Vec<_> = state
        .annotations
        .iter()
        .filter_map(|annotation| match annotation.shape {
            Shape::Number { value, .. } => Some(value),
            _ => None,
        })
        .collect();
    assert_eq!(values, [1, 2, 3]);
}

#[gpui_kit::test]
fn the_copy_contains_no_redacted_pixels(cx: &mut TestAppContext) {
    let (_, cx) = open(fixtures::annotations(), cx);
    cx.executor().allow_parking();
    cx.simulate_keystrokes("shift-cmd-c");
    cx.run_until_parked();
    let item = cx
        .read_from_clipboard()
        .expect("the command copies an image");
    let image = item
        .into_entries()
        .find_map(|entry| match entry {
            gpui_kit::ClipboardEntry::Image(image) => Some(image),
            _ => None,
        })
        .unwrap();
    let (copy, scale) = decode(&image.bytes).unwrap();
    assert_eq!((copy.width(), copy.height(), scale), (1_880, 1_200, 2.));
    let state = fixtures::annotations();
    let area = state
        .annotations
        .iter()
        .find_map(|annotation| match annotation.shape {
            Shape::Redaction { area, .. } => Some(area),
            _ => None,
        })
        .unwrap();
    let is_plain = |image: &shots_document::Bitmap| {
        let first = image.pixel(0, 0).unwrap();
        image.bytes().chunks(4).all(|pixel| pixel == first)
    };
    assert!(!is_plain(&fixtures::screenshot().cropped(area)));
    assert!(is_plain(&copy.cropped(area)));
}

/// Draws the editor on the graphics processor and the exported image with Core
/// Graphics. Returns the average and the share of strong differences between
/// both images.
fn compare_with_export(state: State) -> Option<(f32, f32)> {
    /// A difference of a color channel that people see clearly.
    const STRONG: u8 = 64;

    // A virtual machine can have no graphics processor.
    gpui_kit::platform::current_headless_renderer().ok()??;
    // The text system of macOS needs the main thread. The image does not use it,
    // because its texts are outlines.
    let text_system = Arc::new(NoopTextSystem::new());
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_kit::platform::current_headless_renderer()
    });
    cx.update(init);
    let shown = state.clone();
    let window = cx
        .open_window(WINDOW, |window, cx| {
            gpui_kit::AppContext::new(cx, |cx| {
                windows::root(window, cx, |window, cx| {
                    Editor::new(fixtures::screenshot(), shown, None, window, cx)
                })
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_action(Box::new(SelectTool(Tool::Select)), cx);
        window.dispatch_action(Box::new(actions::ActualSize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
        .unwrap();
    let screen = cx.capture_screenshot(window.into()).unwrap();

    let job = Job {
        picture: fixtures::screenshot(),
        state,
        resolution: Resolution::Full,
    };
    let (exported, scale) = job.render().unwrap();
    let left = (ORIGIN.0 * scale) as u32;
    let top = (ORIGIN.1 * scale) as u32;
    let (mut sum, mut strong, mut count) = (0_u64, 0_u64, 0_u64);
    for y in 0..exported.height() {
        for x in 0..exported.width() {
            let [blue, green, red, _] = exported.pixel(x, y).unwrap();
            let shown = screen.get_pixel(left + x as u32, top + y as u32).0;
            for (exported, shown) in [red, green, blue].into_iter().zip(shown) {
                let difference = exported.abs_diff(shown);
                sum += u64::from(difference);
                strong += u64::from(difference > STRONG);
                count += 1;
            }
        }
    }
    Some((sum as f32 / count as f32, strong as f32 / count as f32))
}

#[test]
fn the_window_and_the_export_look_the_same() {
    let Some((average, strong)) = compare_with_export(fixtures::annotations()) else {
        eprintln!("This Mac has no graphics processor for the test");
        return;
    };
    // The two renderers smooth the edges of shapes differently.
    assert!(average < 0.05, "average difference {average}");
    assert!(strong < 0.0005, "share of strong differences {strong}");
}

#[test]
fn a_cover_has_its_exact_color() {
    let mut state = fixtures::annotations();
    let annotations = state.annotations.iter().map(|annotation| {
        let mut annotation = shots_document::Annotation::clone(annotation);
        if let Shape::Redaction { method, .. } = &mut annotation.shape {
            *method = Method::Cover;
            annotation.style.color = Color::BLACK;
        }
        Arc::new(annotation)
    });
    state.annotations = annotations.collect();
    let job = Job {
        picture: fixtures::screenshot(),
        state,
        resolution: Resolution::Full,
    };
    let (image, scale) = job.render().unwrap();
    assert_eq!(image.pixel(1_250, 650), Some([0, 0, 0, 255]));
    let encoding = FileFormat::Png.encoding().unwrap();
    let (decoded, _) = decode(&encode(image, encoding, scale).unwrap()).unwrap();
    assert_eq!(decoded.pixel(1_250, 650), Some([0, 0, 0, 255]));
}

// Commands during another action

#[gpui_kit::test]
fn undo_during_a_drag_ends_only_the_drag(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 200.));
    let first = state(&editor, cx);

    cx.simulate_keystrokes("r");
    let modifiers = Modifiers::default();
    cx.simulate_mouse_down(at(400., 100.), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(at(450., 150.), MouseButton::Left, modifiers);
    assert_eq!(state(&editor, cx).annotations.len(), 2);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(state(&editor, cx), first);
    for x in [460., 470., 480.] {
        cx.simulate_mouse_move(at(x, 160.), MouseButton::Left, modifiers);
    }
    cx.simulate_mouse_up(at(480., 160.), MouseButton::Left, modifiers);
    assert_eq!(state(&editor, cx), first);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(state(&editor, cx), State::default());
}

#[gpui_kit::test]
fn a_command_during_a_drag_is_its_own_step(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    let modifiers = Modifiers::default();
    cx.simulate_mouse_down(at(100., 100.), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(at(300., 200.), MouseButton::Left, modifiers);
    let drawn = state(&editor, cx);
    cx.simulate_keystrokes("cmd-d");
    cx.simulate_mouse_up(at(300., 200.), MouseButton::Left, modifiers);
    assert_eq!(state(&editor, cx).annotations.len(), 2);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(state(&editor, cx), drawn);
}

#[gpui_kit::test]
fn another_tool_during_a_crop_leaves_no_crop(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    let modifiers = Modifiers::default();
    cx.simulate_keystrokes("c");
    cx.simulate_mouse_down(at(100., 50.), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(at(300., 150.), MouseButton::Left, modifiers);
    cx.simulate_keystrokes("r");
    cx.simulate_mouse_move(at(320., 160.), MouseButton::Left, modifiers);
    cx.simulate_mouse_up(at(320., 160.), MouseButton::Left, modifiers);
    drag(cx, at(100., 100.), at(200., 150.));
    let state = state(&editor, cx);
    assert_eq!(state.crop, None);
    assert_eq!(state.annotations.len(), 1, "the rectangle tool is active");
}

#[gpui_kit::test]
fn the_escape_key_restores_the_crop(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    let modifiers = Modifiers::default();
    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(300., 150.));
    cx.simulate_mouse_down(at(200., 100.), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(at(250., 180.), MouseButton::Left, modifiers);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(at(250., 180.), MouseButton::Left, modifiers);
    cx.simulate_keystrokes("enter");
    let area = shots_document::rect(200., 100., 400., 200.);
    assert_eq!(state(&editor, cx).crop, Some(area));
}

#[gpui_kit::test]
fn every_window_has_its_own_tool(cx: &mut TestAppContext) {
    let (first, first_cx) = open(State::default(), cx);
    first_cx.simulate_keystrokes("r c");
    let (second_editor, second) = open_view(WINDOW, &mut first_cx.cx, |window, cx| {
        Editor::new(fixtures::screenshot(), State::default(), None, window, cx)
    });
    // A new window starts with the last tool that draws something.
    drag(second, at(100., 100.), at(200., 150.));
    let drawn = state(&second_editor, second);
    let [rectangle] = drawn.annotations.as_slice() else {
        panic!("{} annotations", drawn.annotations.len());
    };
    assert!(matches!(rectangle.shape, Shape::Rectangle { .. }));

    // The first window still selects a crop.
    drag(first_cx, at(100., 50.), at(300., 150.));
    first_cx.simulate_keystrokes("enter");
    assert!(state(&first, first_cx).crop.is_some());
}

// Texts

fn text_of(state: &State) -> Option<&str> {
    state
        .annotations
        .iter()
        .find_map(|annotation| match &annotation.shape {
            Shape::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
}

#[gpui_kit::test]
fn the_escape_key_during_a_text_selection_keeps_the_text(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    let modifiers = Modifiers::default();
    cx.simulate_keystrokes("t");
    cx.simulate_click(at(300., 300.), modifiers);
    cx.simulate_input("hello");
    cx.simulate_mouse_down(at(302., 300.), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(at(310., 300.), MouseButton::Left, modifiers);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(at(310., 300.), MouseButton::Left, modifiers);
    cx.simulate_keystrokes("escape");
    assert_eq!(text_of(&state(&editor, cx)), Some("hello"));
}

#[gpui_kit::test]
fn undo_of_an_empty_text_keeps_the_last_annotation(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 200.));
    let drawn = state(&editor, cx);
    cx.simulate_keystrokes("t");
    cx.simulate_click(at(300., 300.), Modifiers::default());
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(state(&editor, cx), drawn);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(state(&editor, cx), State::default());
}

#[gpui_kit::test]
fn the_edit_menu_changes_the_text(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("t");
    cx.simulate_click(at(300., 300.), Modifiers::default());
    cx.simulate_input("ab");
    // The menu sends the commands for annotations.
    cx.dispatch_action(SelectAll);
    cx.dispatch_action(Copy);
    cx.simulate_keystrokes("right");
    cx.dispatch_action(Paste);
    assert_eq!(text_of(&state(&editor, cx)), Some("abab"));
    cx.dispatch_action(Delete);
    assert_eq!(text_of(&state(&editor, cx)), Some("aba"));
}

// Private text

#[gpui_kit::test]
fn the_text_recognition_reads_only_what_is_visible(cx: &mut TestAppContext) {
    let (editor, cx) = open(fixtures::annotations(), cx);
    let area = state(&editor, cx).covers().next().unwrap();
    let image = editor.read_with(cx, |editor, _| editor.visible_image())();
    let hidden = image.cropped(area);
    let first = hidden.pixel(0, 0).unwrap();
    assert!(hidden.bytes().chunks(4).all(|pixel| pixel == first));

    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(300., 150.));
    cx.simulate_keystrokes("enter");
    let image = editor.read_with(cx, |editor, _| editor.visible_image())();
    assert_eq!((image.width(), image.height()), (400, 200));
}

#[gpui_kit::test]
fn private_text_gets_only_one_cover(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    let areas = [
        shots_document::rect(10.1, 20.3, 100.7, 30.9),
        shots_document::rect(10., 200., 100., 30.),
    ];
    let mut add = |areas: &[shots_document::Rect]| {
        let areas = areas.to_vec();
        editor.update(cx, |editor, cx| editor.add_redactions(areas, cx));
        state(&editor, cx).annotations.len()
    };
    assert_eq!(add(&areas[..1]), 1);
    assert_eq!(add(&areas), 2);
    assert_eq!(add(&areas), 2);
}

#[gpui_kit::test]
fn a_finished_search_does_not_interrupt_a_text(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("t");
    cx.simulate_click(at(300., 300.), Modifiers::default());
    cx.simulate_input("ab");
    let area = shots_document::rect(10., 20., 100., 30.);
    editor.update(cx, |editor, cx| editor.add_redactions(vec![area], cx));
    cx.simulate_input("c");
    cx.simulate_keystrokes("backspace");
    cx.simulate_input("v");
    let state = state(&editor, cx);
    assert_eq!(text_of(&state), Some("abv"));
    assert_eq!(state.covers().collect::<Vec<_>>(), [area]);

    // The first step of the history is the text, and the second one is the
    // cover.
    cx.simulate_keystrokes("escape cmd-z");
    let state = self::state(&editor, cx);
    assert_eq!(text_of(&state), None);
    assert_eq!(state.covers().count(), 1);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(self::state(&editor, cx), State::default());
}

// The end of a window

#[gpui_kit::test]
fn the_app_asks_before_it_loses_annotations(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 200.));
    let drawn = state(&editor, cx);
    cx.dispatch_action(Quit);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    // The window shows only one question.
    cx.dispatch_action(Quit);
    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(state(&editor, cx), drawn);

    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Discard");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn a_window_without_changes_closes_immediately(cx: &mut TestAppContext) {
    let (_, cx) = open(State::default(), cx);
    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn two_saves_create_one_file(cx: &mut TestAppContext) {
    let folder = std::env::temp_dir().join(format!("shots-test-{}-saves", std::process::id()));
    let (_, cx) = open(State::default(), cx);
    cx.executor().allow_parking();
    cx.update(|_, cx| cx.global_mut::<Settings>().folder = Some(folder.clone()));
    drag(cx, at(100., 100.), at(300., 200.));
    cx.simulate_keystrokes("cmd-s cmd-s");
    // The window waits for the files, and then it needs no question.
    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(cx.windows().len(), 0);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn a_command_closes_the_settings(cx: &mut TestAppContext) {
    let (_, cx) = open(State::default(), cx);
    let (_, preferences) = open_view(WINDOW, &mut cx.cx, Preferences::new);
    preferences.dispatch_action(CloseWindow);
    preferences.run_until_parked();
    assert_eq!(preferences.windows().len(), 1, "the editor stays open");
}

// The login item

/// Opens the settings with a login item that exists only in the test.
fn open_settings(
    item: FakeLoginItem,
    cx: &mut TestAppContext,
) -> (
    Rc<FakeLoginItem>,
    Entity<Preferences>,
    &mut VisualTestContext,
) {
    open_settings_with_size(WINDOW, item, cx)
}

fn open_settings_with_size(
    size: gpui_kit::Size<Pixels>,
    item: FakeLoginItem,
    cx: &mut TestAppContext,
) -> (
    Rc<FakeLoginItem>,
    Entity<Preferences>,
    &mut VisualTestContext,
) {
    cx.update(init);
    let (preferences, cx) = open_view(size, cx, Preferences::new);
    let item = Rc::new(item);
    preferences.update(cx, |preferences, cx| {
        preferences.login_item = item.clone();
        preferences.update_login_status(cx);
    });
    cx.run_until_parked();
    (item, preferences, cx)
}

/// Clicks the switch of the login item, which is on the first page.
fn click_login_item(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.within(LOGIN_ITEM_NAME).click("check", cx);
    });
    cx.run_until_parked();
}

/// Selects a page of the settings.
fn show_page(page: usize, preferences: &Entity<Preferences>, cx: &mut VisualTestContext) {
    preferences.update(cx, |preferences, cx| preferences.select_page(page, cx));
    cx.run_until_parked();
}

fn login_status(preferences: &Entity<Preferences>, cx: &VisualTestContext) -> LoginItemStatus {
    preferences.read_with(cx, |preferences, _| preferences.login_status)
}

#[gpui_kit::test]
fn a_click_changes_the_login_item(cx: &mut TestAppContext) {
    let (item, preferences, cx) = open_settings(FakeLoginItem::default(), cx);

    click_login_item(cx);
    assert_eq!(login_status(&preferences, cx), LoginItemStatus::On);
    click_login_item(cx);
    assert_eq!(login_status(&preferences, cx), LoginItemStatus::Off);
    assert_eq!(*item.calls.borrow(), ["add", "remove"]);
}

#[gpui_kit::test]
fn every_page_of_the_settings_fits_the_window(cx: &mut TestAppContext) {
    let item = FakeLoginItem::default();
    let (_, preferences, cx) = open_settings_with_size(preferences::SIZE, item, cx);
    cx.update(|_, cx| {
        let words = (0..30).map(|number| format!("Private word {number}\n"));
        let words = PrivateWords::from_lines(&words.collect::<String>());
        cx.global_mut::<Settings>().private_words = words;
    });
    // The bar with the version is below the page.
    let height = preferences::SIZE.height - px(24.);
    for (page, control) in ["check", "check", CaptureKind::Scroll.label(), "All pixels"]
        .into_iter()
        .enumerate()
    {
        show_page(page, &preferences, cx);
        let bounds = cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(control).bounds()
        });
        assert!(bounds.bottom() < height, "{control}");
        assert!(bounds.right() < preferences::SIZE.width, "{control}");
    }
    show_page(4, &preferences, cx);
    let words = cx.debug_bounds("private-words").unwrap();
    assert!(words.bottom() < height);
}

#[gpui_kit::test]
fn the_keyboard_changes_the_settings(cx: &mut TestAppContext) {
    let (_, preferences, cx) = open_settings(FakeLoginItem::default(), cx);
    focus_control("check", cx);
    press("space", cx);
    assert_eq!(login_status(&preferences, cx), LoginItemStatus::On);

    // The arrow keys select the next option of a group.
    show_page(3, &preferences, cx);
    let format = |cx: &VisualTestContext| cx.read_global(|settings: &Settings, _| settings.format);
    assert_eq!(format(cx), FileFormat::Png);
    focus_control("PNG", cx);
    press("right", cx);
    assert_eq!(format(cx), FileFormat::Jpeg);
    press("right", cx);
    assert_eq!(format(cx), FileFormat::Heic);
    press("left", cx);
    assert_eq!(format(cx), FileFormat::Jpeg);
}

#[gpui_kit::test]
fn a_shortcut_waits_for_the_keys(cx: &mut TestAppContext) {
    let (_, preferences, cx) = open_settings(FakeLoginItem::default(), cx);
    show_page(2, &preferences, cx);
    let label = CaptureKind::Area.label();
    let shortcut = |cx: &VisualTestContext| {
        cx.read_global(|settings: &Settings, _| settings.shortcut(CaptureKind::Area))
    };
    let name = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(label).label().map(str::to_owned)
        })
    };
    cx.update(|_, cx| cx.set_global(Settings::with_default_shortcuts()));
    let first = shortcut(cx);
    assert!(first.is_some());
    click(label, cx);
    assert_eq!(name(cx), Some(format!("{label}: Press the keys")));
    press("escape", cx);
    assert_eq!(shortcut(cx), first);
    click(label, cx);
    press("backspace", cx);
    assert_eq!(shortcut(cx), None);
    assert_eq!(name(cx), Some(format!("{label}: None")));
}

/// Returns whether the button that removes the login item is visible.
fn can_remove_login_item(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("remove-login-item").is_some()
    })
}

#[gpui_kit::test]
fn a_button_removes_a_blocked_login_item(cx: &mut TestAppContext) {
    let (item, preferences, cx) = open_settings(FakeLoginItem::new(LoginItemStatus::Blocked), cx);
    assert!(can_remove_login_item(cx));
    click("remove-login-item", cx);
    assert_eq!(*item.calls.borrow(), ["remove"]);
    assert_eq!(login_status(&preferences, cx), LoginItemStatus::Off);
    assert!(!can_remove_login_item(cx));

    click_login_item(cx);
    assert_eq!(login_status(&preferences, cx), LoginItemStatus::On);
    assert!(!can_remove_login_item(cx));
}

#[gpui_kit::test]
fn the_window_keeps_its_keys_without_the_remove_button(cx: &mut TestAppContext) {
    let (_, preferences, cx) = open_settings(FakeLoginItem::new(LoginItemStatus::Blocked), cx);
    focus_control("remove-login-item", cx);
    press("space", cx);
    assert_eq!(login_status(&preferences, cx), LoginItemStatus::Off);
    assert!(!can_remove_login_item(cx));
    cx.simulate_keystrokes("cmd-w");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn a_blocked_login_item_stays_if_macos_refuses_the_change(cx: &mut TestAppContext) {
    let item = FakeLoginItem {
        error: Some("Operation not permitted"),
        ..FakeLoginItem::new(LoginItemStatus::Blocked)
    };
    let (_, preferences, cx) = open_settings(item, cx);
    click("remove-login-item", cx);
    let error = preferences.read_with(cx, |preferences, _| preferences.login_error.clone());
    assert!(error.is_some());
    assert!(can_remove_login_item(cx), "the user can try again");
}

/// Clicks the name of a page in the list on the left side.
fn click_page(page: usize, cx: &mut VisualTestContext) {
    const FIRST: f32 = 30.;
    const HEIGHT: f32 = 32.;
    let position = point(px(60.), px(FIRST + HEIGHT * page as f32));
    cx.simulate_click(position, Modifiers::default());
    cx.run_until_parked();
}

#[gpui_kit::test]
fn another_page_ends_the_recording_of_a_shortcut(cx: &mut TestAppContext) {
    let (_, preferences, cx) = open_settings(FakeLoginItem::default(), cx);
    cx.update(|_, cx| cx.set_global(Settings::with_default_shortcuts()));
    let shortcut = |cx: &VisualTestContext| {
        cx.read_global(|settings: &Settings, _| settings.shortcut(CaptureKind::Area))
    };
    let recording =
        |cx: &VisualTestContext| preferences.read_with(cx, |preferences, _| preferences.recording);
    let text = |cx: &VisualTestContext| {
        preferences.read_with(cx, |preferences, cx| {
            preferences.word_field.read(cx).value().to_string()
        })
    };
    let first = shortcut(cx);
    assert!(first.is_some());
    click_page(2, cx);
    click(CaptureKind::Area.label(), cx);
    assert_eq!(recording(cx), Some(CaptureKind::Area));
    click_page(4, cx);
    click_word_field(cx);
    cx.simulate_input("ab");
    assert_eq!(text(cx), "ab");
    press("backspace", cx);
    assert_eq!(text(cx), "a");
    assert_eq!(recording(cx), None);
    assert_eq!(shortcut(cx), first);
}

#[gpui_kit::test]
fn a_closed_window_ends_the_recording_of_a_shortcut(cx: &mut TestAppContext) {
    let (_, preferences, cx) = open_settings(FakeLoginItem::default(), cx);
    cx.update(|_, cx| cx.set_global(Settings::with_default_shortcuts()));
    let shortcut = |cx: &VisualTestContext| {
        cx.read_global(|settings: &Settings, _| settings.shortcut(CaptureKind::Area))
    };
    let first = shortcut(cx);
    click_page(2, cx);
    click(CaptureKind::Area.label(), cx);
    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
    // The view enables the shortcuts again when the app releases it.
    let view = preferences.downgrade();
    drop(preferences);
    cx.run_until_parked();
    assert!(view.upgrade().is_none());
    assert_eq!(shortcut(cx), first);
}

#[gpui_kit::test]
fn the_settings_show_why_the_login_item_did_not_change(cx: &mut TestAppContext) {
    let item = FakeLoginItem {
        error: Some("Operation not permitted"),
        ..FakeLoginItem::default()
    };
    let (_, preferences, cx) = open_settings(item, cx);
    let error = |cx: &VisualTestContext| {
        preferences.read_with(cx, |preferences, _| preferences.login_error.clone())
    };

    click_login_item(cx);
    assert_eq!(
        error(cx).as_deref(),
        Some("the login item did not change: Operation not permitted")
    );
    assert_eq!(login_status(&preferences, cx), LoginItemStatus::Off);

    // The next change that succeeds removes the text.
    preferences.update(cx, |preferences, _| {
        preferences.login_item = Rc::new(FakeLoginItem::default());
    });
    click_login_item(cx);
    assert_eq!(error(cx), None);
}

#[gpui_kit::test]
fn the_settings_follow_the_system_settings(cx: &mut TestAppContext) {
    let (item, preferences, cx) = open_settings(FakeLoginItem::new(LoginItemStatus::On), cx);
    assert_eq!(login_status(&preferences, cx), LoginItemStatus::On);

    cx.deactivate_window();
    item.status.set(LoginItemStatus::Blocked);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(login_status(&preferences, cx), LoginItemStatus::Blocked);

    click_login_item(cx);
    assert_eq!(*item.calls.borrow(), ["show_system_settings"]);
}

#[gpui_kit::test]
fn a_copy_does_not_save_an_editable_document(cx: &mut TestAppContext) {
    let folder = std::env::temp_dir().join(format!("shots-test-{}-plan", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("plan.shots");
    let (editor, cx) = open_file(State::default(), Some(file.clone()), cx);
    cx.executor().allow_parking();
    drag(cx, at(100., 100.), at(300., 200.));
    let drawn = state(&editor, cx);
    cx.simulate_keystrokes("shift-cmd-c");
    cx.run_until_parked();
    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Save");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
    let (_, saved) = crate::output::load(&file).unwrap();
    assert_eq!(saved, drawn);
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn a_copy_without_the_hidden_content_does_not_replace_the_document(cx: &mut TestAppContext) {
    let folder = std::env::temp_dir().join(format!("shots-test-{}-clean", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("plan.shots");
    let (editor, cx) = open_file(State::default(), Some(file.clone()), cx);
    cx.executor().allow_parking();
    let save = |name: &str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("alt-shift-cmd-s");
        cx.simulate_new_path_selection(|_| Some(folder.join(name)));
        cx.run_until_parked();
        let notice = editor.read_with(cx, |editor, _| editor.notice.clone());
        notice.unwrap().to_string()
    };
    cx.simulate_keystrokes("x");
    drag(cx, at(100., 100.), at(300., 200.));
    cx.simulate_keystrokes("cmd-s");
    cx.run_until_parked();
    let original = std::fs::read(&file).unwrap();

    let notice = save("copy", cx);
    assert_eq!(notice, "Saved copy.shots without the hidden content");
    let (_, copy) = crate::output::load(&folder.join("copy.shots")).unwrap();
    assert_eq!(
        copy,
        State::default(),
        "the redaction is a part of the image"
    );

    // Another change stays in the editor only.
    cx.simulate_keystrokes("r");
    drag(cx, at(320., 100.), at(400., 200.));
    let notice = save("PLAN.shots", cx);
    let error = "Error: the file is the open document. Choose another name";
    assert_eq!(notice, error);
    assert_eq!(std::fs::read(&file).unwrap(), original);
    save("copy.shots", cx);
    assert_eq!(state(&editor, cx).annotations.len(), 2);
    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "the document has unsaved changes");
    std::fs::remove_dir_all(folder).unwrap();
}

#[gpui_kit::test]
fn the_notice_mentions_a_text_at_the_edge(cx: &mut TestAppContext) {
    let folder = std::env::temp_dir().join(format!("shots-test-{}-edge", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (editor, cx) = open(State::default(), cx);
    cx.executor().allow_parking();
    let save = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("alt-shift-cmd-s");
        cx.simulate_new_path_selection(|_| Some(folder.join("copy.shots")));
        cx.run_until_parked();
        let notice = editor.read_with(cx, |editor, _| editor.notice.clone());
        notice.unwrap().to_string()
    };
    cx.simulate_keystrokes("t");
    cx.simulate_click(at(150., 100.), Modifiers::default());
    cx.simulate_input("confidential");
    cx.simulate_keystrokes("escape");
    let saved = "Saved copy.shots without the hidden content";
    assert_eq!(save(cx), saved);

    cx.simulate_keystrokes("c");
    drag(cx, at(170., 50.), at(400., 200.));
    cx.simulate_keystrokes("enter");
    let warning = "A text at the edge stays complete in the copy";
    assert_eq!(save(cx), format!("{warning}. {saved}"));
    std::fs::remove_dir_all(folder).unwrap();
}

// Tools

#[gpui_kit::test]
fn another_tool_does_not_change_the_last_shape(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 200.));
    cx.simulate_keystrokes("x backspace");
    assert_eq!(state(&editor, cx).annotations.len(), 1);
}

#[gpui_kit::test]
fn an_output_contains_the_visible_crop(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.executor().allow_parking();
    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(300., 150.));
    cx.simulate_keystrokes("shift-cmd-c");
    cx.run_until_parked();
    let area = shots_document::rect(200., 100., 400., 200.);
    assert_eq!(state(&editor, cx).crop, Some(area));
}

#[gpui_kit::test]
fn an_empty_crop_restores_the_last_one(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(300., 150.));
    // The handle in the middle of the right side.
    drag(cx, at(300., 100.), at(100., 100.));
    cx.simulate_keystrokes("enter");
    let area = shots_document::rect(200., 100., 400., 200.);
    assert_eq!(state(&editor, cx).crop, Some(area));
}

#[gpui_kit::test]
fn the_end_of_a_window_does_not_confirm_a_crop(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 200.));
    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(300., 150.));
    let before = state(&editor, cx);
    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(state(&editor, cx), before);
    assert_eq!(before.crop, None);
}

#[gpui_kit::test]
fn a_crop_alone_does_not_cause_a_question(cx: &mut TestAppContext) {
    let (_, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(300., 150.));
    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn a_short_movement_does_not_crop(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(105., 54.));
    cx.simulate_keystrokes("enter");
    assert_eq!(state(&editor, cx).crop, None);
}

// The controls

/// Moves the keyboard focus to a control with the Tab key.
fn focus_control(id: &'static str, cx: &mut VisualTestContext) {
    const MOST_CONTROLS: usize = 60;
    cx.update(|window, _| window.activate_window());
    for _ in 0..MOST_CONTROLS {
        if is_focused(id, cx) {
            return;
        }
        cx.simulate_keystrokes("tab");
    }
    panic!("the Tab key does not reach {id}");
}

fn is_focused(id: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find(id)
            .is_some_and(|control| control.focused() == Some(true))
    })
}

fn is_checked(id: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).checked() == Some(true)
    })
}

fn click(id: &'static str, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
}

/// Presses and releases a key. A button reacts to the release.
fn press(key: &str, cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.press(key, cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_return_key_on_a_button_does_not_confirm(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(300., 150.));
    focus_control("reset-crop", cx);
    press("enter", cx);
    assert_eq!(
        state(&editor, cx).crop,
        None,
        "the button only resets the crop"
    );
    assert!(cx.update(|window, _| window.try_find("apply-crop").is_some()));

    // The same key outside the controls confirms the crop.
    drag(cx, at(100., 50.), at(300., 150.));
    press("enter", cx);
    let area = shots_document::rect(200., 100., 400., 200.);
    assert_eq!(state(&editor, cx).crop, Some(area));
}

/// Presses the button at a position and moves the pointer. The window of a test
/// panics if a part of the interface moves it.
fn press_and_move(position: Point<Pixels>, cx: &mut VisualTestContext) {
    let modifiers = Modifiers::default();
    let end = position + point(px(5.), px(0.));
    cx.simulate_mouse_down(position, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(end, MouseButton::Left, modifiers);
    cx.simulate_mouse_up(end, MouseButton::Left, modifiers);
}

#[gpui_kit::test]
fn a_press_on_a_control_does_not_move_the_window(cx: &mut TestAppContext) {
    let (_, cx) = open(State::default(), cx);
    // The button for undo is disabled.
    for id in ["undo", "Orange", "Thick", "shadow", "pin", "copy", "save"] {
        let control = cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        });
        press_and_move(control.center(), cx);
    }
}

#[gpui_kit::test]
#[should_panic(expected = "not implemented")]
fn the_empty_part_of_the_title_bar_moves_the_window(cx: &mut TestAppContext) {
    let (_, cx) = open(State::default(), cx);
    press_and_move(point(px(800.), px(20.)), cx);
}

#[gpui_kit::test]
fn the_arrow_keys_select_the_next_color(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 200.));
    let drawn = state(&editor, cx);
    focus_control("Pink", cx);
    press("right", cx);
    press("right", cx);
    let changed = state(&editor, cx);
    assert_eq!(changed.annotations[0].style.color, Color::PALETTE[2]);
    assert_eq!(changed.annotations[0].shape, drawn.annotations[0].shape);
    assert!(is_focused("Yellow", cx));

    // A click returns the keyboard focus to the image.
    click("Blue", cx);
    press("right", cx);
    let moved = state(&editor, cx);
    assert_eq!(moved.annotations[0].style.color, Color::PALETTE[4]);
    assert_ne!(moved.annotations[0].shape, drawn.annotations[0].shape);
}

#[gpui_kit::test]
fn one_option_stays_selected(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 200.));
    let drawn = state(&editor, cx);
    assert!(is_checked("Medium", cx));
    click("Medium", cx);
    assert!(is_checked("Medium", cx));
    assert_eq!(state(&editor, cx), drawn);

    click("Very thick", cx);
    assert!(is_checked("Very thick", cx));
    assert!(!is_checked("Medium", cx));
    let thick = state(&editor, cx);
    assert!(thick.annotations[0].style.width > drawn.annotations[0].style.width);

    // The arrow keys move the focus in the group and not the annotation.
    focus_control("Very thick", cx);
    press("left", cx);
    assert!(is_focused("Thick", cx));
    assert_eq!(state(&editor, cx), thick);
    press("space", cx);
    assert!(is_checked("Thick", cx));
}

/// Draws a thick blue arrow after a pink one, and selects both. The controls show
/// the style of the first arrow.
fn select_two_styles(cx: &mut VisualTestContext) {
    drag(cx, at(100., 100.), at(300., 100.));
    cx.simulate_keystrokes("escape");
    click("Blue", cx);
    click("Thick", cx);
    drag(cx, at(100., 200.), at(300., 200.));
    cx.simulate_keystrokes("v cmd-a");
    assert!(is_checked("Pink", cx));
    assert!(is_checked("Medium", cx));
}

/// Returns the color and the width of each annotation.
fn styles(editor: &Entity<Editor>, cx: &VisualTestContext) -> Vec<(Color, f32)> {
    let annotations = state(editor, cx).annotations;
    let styles = annotations.iter().map(|annotation| annotation.style);
    styles.map(|style| (style.color, style.width)).collect()
}

#[gpui_kit::test]
fn a_click_on_the_selected_option_continues_the_text(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    for option in ["Pink", "Medium"] {
        cx.simulate_keystrokes("t");
        cx.simulate_click(at(300., 300.), Modifiers::default());
        cx.simulate_input("ab");
        assert!(is_checked(option, cx));
        click(option, cx);
        cx.simulate_input("cd");
        let last = state(&editor, cx).annotations.last().cloned().unwrap();
        let Shape::Text { text, .. } = &last.shape else {
            panic!("{:?}", last.shape);
        };
        assert_eq!(text, "abcd", "{option}");
        cx.simulate_keystrokes("escape backspace");
        assert_eq!(state(&editor, cx), State::default());
    }
}

#[gpui_kit::test]
fn a_click_on_the_selected_option_changes_the_whole_selection(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    select_two_styles(cx);
    let [first, second] = styles(&editor, cx)[..] else {
        panic!("two arrows");
    };
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
    click("Pink", cx);
    assert_eq!(styles(&editor, cx), [first, (first.0, second.1)]);
    click("Medium", cx);
    assert_eq!(styles(&editor, cx), [first, first]);
    assert!(is_checked("Pink", cx));
    assert!(is_checked("Medium", cx));

    // Each click is one step.
    cx.simulate_keystrokes("cmd-z cmd-z");
    assert_eq!(styles(&editor, cx), [first, second]);
}

#[gpui_kit::test]
fn the_keyboard_applies_the_selected_option(cx: &mut TestAppContext) {
    for key in ["space", "enter"] {
        let (editor, cx) = open(State::default(), cx);
        select_two_styles(cx);
        let first = styles(&editor, cx)[0];
        for option in ["Pink", "Medium"] {
            focus_control(option, cx);
            press(key, cx);
            assert!(is_focused(option, cx), "{option} {key}");
            assert!(is_checked(option, cx), "{option} {key}");
        }
        assert_eq!(styles(&editor, cx), [first, first], "{key}");
    }
}

#[gpui_kit::test]
fn a_click_on_the_selected_option_returns_the_focus(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 200.));
    for option in ["Pink", "Medium"] {
        let before = state(&editor, cx);
        click(option, cx);
        press("right", cx);
        let after = state(&editor, cx);
        assert_ne!(after.annotations[0].shape, before.annotations[0].shape);
        assert_eq!(after.annotations[0].style, before.annotations[0].style);
    }

    cx.simulate_keystrokes("escape b");
    click("Sunrise", cx);
    let before = state(&editor, cx).backdrop;
    for option in ["Sunrise", "M"] {
        click(option, cx);
        press("right", cx);
        assert!(!is_focused(option, cx), "{option}");
        assert_eq!(state(&editor, cx).backdrop, before, "{option}");
    }

    for (tool, options) in [
        ("s", &["Correct", "Wrong", "Attention"][..]),
        ("x", &["Pixelate", "Blur", "Cover"]),
    ] {
        press(tool, cx);
        let option = options.iter().find(|option| is_checked(option, cx));
        let option = option.expect("one option is selected");
        click(option, cx);
        assert!(is_checked(option, cx), "{option}");
        assert!(!is_focused(option, cx), "{option}");
    }
}

#[gpui_kit::test]
fn the_next_annotation_has_the_color_of_the_last_click(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    drag(cx, at(100., 100.), at(300., 100.));
    cx.simulate_keystrokes("escape");
    click("Blue", cx);
    cx.simulate_keystrokes("v");
    cx.simulate_click(at(200., 100.), Modifiers::default());
    assert!(is_checked("Pink", cx));
    click("Pink", cx);
    cx.simulate_keystrokes("a");
    drag(cx, at(100., 300.), at(300., 300.));
    let colors: Vec<_> = styles(&editor, cx).iter().map(|style| style.0).collect();
    assert_eq!(colors, [Color::PALETTE[0]; 2]);
}

#[gpui_kit::test]
fn the_tools_show_the_current_tool(cx: &mut TestAppContext) {
    let (_, cx) = open(State::default(), cx);
    assert!(is_checked("Arrow", cx));
    click("Rectangle", cx);
    assert!(is_checked("Rectangle", cx));
    assert!(!is_checked("Arrow", cx));
    // The click returns the keyboard focus to the image.
    press("e", cx);
    press("o", cx);
    assert!(is_checked("Ellipse", cx));
}

#[gpui_kit::test]
fn the_controls_of_a_backdrop_change_it(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    press("b", cx);
    let backdrop = |cx: &VisualTestContext| state(&editor, cx).backdrop;
    assert!(is_checked("no-backdrop", cx));
    click("Sunrise", cx);
    let first = backdrop(cx).unwrap();
    assert!(is_checked("M", cx));
    click("L", cx);
    assert!(backdrop(cx).unwrap().padding > first.padding);
    click("backdrop-shadow", cx);
    assert!(!backdrop(cx).unwrap().shadow);
    click("no-backdrop", cx);
    assert_eq!(backdrop(cx), None);
}

// The private words

fn private_words(cx: &VisualTestContext) -> Vec<String> {
    let words = cx.read_global(|settings: &Settings, _| settings.private_words.clone());
    words.iter().map(str::to_owned).collect()
}

fn click_word_field(cx: &mut VisualTestContext) {
    let field = cx.debug_bounds(PRIVATE_WORDS_NAME).unwrap();
    cx.simulate_click(field.center(), Modifiers::default());
}

#[gpui_kit::test]
fn the_settings_contain_the_private_words(cx: &mut TestAppContext) {
    let (_, preferences, cx) = open_settings(FakeLoginItem::default(), cx);
    let note = |cx: &VisualTestContext| {
        preferences.read_with(cx, |preferences, _| preferences.words_note())
    };
    show_page(4, &preferences, cx);
    click_word_field(cx);
    cx.simulate_input("Project Falcom");
    cx.simulate_keystrokes("backspace");
    cx.simulate_input("n");
    cx.simulate_keystrokes("enter");
    assert_eq!(private_words(cx), ["Project Falcon"]);

    // The field is empty and still has the keyboard focus.
    cx.simulate_input("ＡＣＭＥ");
    cx.simulate_keystrokes("enter");
    assert_eq!(private_words(cx), ["Project Falcon", "ＡＣＭＥ"]);
    assert_eq!(note(cx), None);

    cx.simulate_input("acme");
    cx.simulate_keystrokes("enter");
    assert_eq!(private_words(cx).len(), 2);
    assert_eq!(note(cx).as_deref(), Some("The list already contains acme."));
    // The user can correct the text.
    cx.simulate_keystrokes("backspace");
    assert_eq!(note(cx), None);

    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(("private-word", 0_usize), cx);
    });
    assert_eq!(private_words(cx), ["ＡＣＭＥ"]);
}

#[gpui_kit::test]
fn a_field_has_one_line(cx: &mut TestAppContext) {
    let (_, preferences, cx) = open_settings(FakeLoginItem::default(), cx);
    show_page(4, &preferences, cx);
    click_word_field(cx);
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
        "Blue\nHeron\n".to_owned(),
    ));
    // The menu sends the commands for annotations.
    cx.dispatch_action(Paste);
    cx.simulate_keystrokes("left shift-left cmd-x cmd-left cmd-v enter");
    // The line break at the end becomes a space, and the list does not contain it.
    assert_eq!(private_words(cx), ["nBlue Hero"]);
}

#[gpui_kit::test]
fn the_edit_menu_changes_the_field_of_the_settings(cx: &mut TestAppContext) {
    let (_, preferences, cx) = open_settings(FakeLoginItem::default(), cx);
    show_page(4, &preferences, cx);
    click_word_field(cx);
    cx.simulate_input("Heron");
    cx.dispatch_action(SelectAll);
    cx.dispatch_action(Copy);
    cx.dispatch_action(Delete);
    cx.dispatch_action(Paste);
    cx.dispatch_action(Paste);
    cx.dispatch_action(Undo);
    cx.simulate_keystrokes("enter");
    assert_eq!(private_words(cx), ["Heron"]);
}

// VoiceOver

/// Returns the names, the values, and the descriptions that VoiceOver reads.
fn spoken(cx: &mut VisualTestContext) -> Vec<String> {
    cx.simulate_accessibility_activation();
    let tree = cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.debug_a11y_tree_json().unwrap()
    });
    let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
    let nodes = tree["nodes"].as_object().unwrap().values();
    nodes
        .flat_map(|node| ["label", "value", "description"].map(|key| node["aria"][key].as_str()))
        .flatten()
        .map(str::to_owned)
        .collect()
}

fn expect_spoken(texts: &[&str], cx: &mut VisualTestContext) {
    let spoken = spoken(cx);
    for text in texts {
        assert!(
            spoken.iter().any(|spoken| spoken == text),
            "VoiceOver does not read {text:?}: {spoken:#?}"
        );
    }
}

#[gpui_kit::test]
fn voiceover_reads_the_texts_of_the_editor(cx: &mut TestAppContext) {
    let (_, cx) = open(fixtures::annotations(), cx);
    cx.simulate_keystrokes("v cmd-a cmd-c");
    expect_spoken(
        &[
            "1880 × 1200 px",
            "Copied 13 annotations",
            "13 annotations",
            "Zoom to fit, 100%",
            "Drag image",
        ],
        cx,
    );
    // The crop has a size of its own.
    cx.simulate_keystrokes("c");
    drag(cx, at(100., 50.), at(300., 150.));
    expect_spoken(&["1880 × 1200 px", "400 × 200 px"], cx);
}

#[gpui_kit::test]
fn voiceover_reads_the_texts_of_the_selection(cx: &mut TestAppContext) {
    cx.update(init);
    let display = size(px(1_280.), px(800.));
    let (_, cx) = open_view(display, cx, |window, cx| {
        Overlay::on_single_screen(fixtures::screen(), Purpose::Text, window, cx)
    });
    cx.simulate_mouse_move(point(px(1_270.), px(60.)), None, Modifiers::default());
    expect_spoken(
        &[
            "2540, 120",
            "#4F6D7A",
            "Drag over the text to copy it. Click for all text in a window. Esc to cancel.",
        ],
        cx,
    );
}

#[gpui_kit::test]
fn voiceover_reads_the_texts_of_the_settings(cx: &mut TestAppContext) {
    let item = FakeLoginItem {
        error: Some("Operation not permitted"),
        ..FakeLoginItem::default()
    };
    let (_, preferences, cx) = open_settings(item, cx);
    click_login_item(cx);
    let version = format!("Shots {VERSION}");
    expect_spoken(
        &[
            "the login item did not change: Operation not permitted",
            &version,
        ],
        cx,
    );

    show_page(4, &preferences, cx);
    click_word_field(cx);
    for word in ["Project Falcon", "ACME", "acme"] {
        cx.simulate_input(word);
        cx.simulate_keystrokes("enter");
    }
    expect_spoken(
        &["Project Falcon", "ACME", "The list already contains acme."],
        cx,
    );
}
