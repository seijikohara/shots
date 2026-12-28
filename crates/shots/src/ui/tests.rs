//! Tests of the windows with simulated input.

use std::sync::Arc;

use gpui::{
    Entity, HeadlessAppContext, Modifiers, MouseButton, NoopTextSystem, Pixels, Point,
    TestAppContext, VisualTestContext, point, px, size,
};
use shots_document::{Color, Method, Pixels as _, Shape, State, Tool};
use shots_macos::{decode, encode};

use crate::{
    actions::{self, SelectTool},
    assets::Assets,
    fixtures,
    output::Job,
    settings::{FileFormat, Resolution, Settings},
    theme::Theme,
    ui::editor::Editor,
};

/// A window that shows the fixture at a zoom of 50 % of its pixels.
const WINDOW: gpui::Size<Pixels> = size(px(1_180.), px(800.));
/// The position of the upper left corner of the image in the window.
const ORIGIN: (f32, f32) = (143., 106.);

/// Returns the position in the window for a position in points of the image.
fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(ORIGIN.0 + x), px(ORIGIN.1 + y))
}

fn open(state: State, cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.set_global(Theme::dark());
        cx.set_global(Settings::default());
        actions::init(cx);
    });
    let window = cx.open_window(WINDOW, |window, cx| {
        Editor::new(fixtures::screenshot(), state, None, window, cx)
    });
    let editor = window.root(cx).unwrap();
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    (editor, cx)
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

#[gpui::test]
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

#[gpui::test]
fn a_click_without_a_drag_draws_nothing(cx: &mut TestAppContext) {
    let (editor, cx) = open(State::default(), cx);
    cx.simulate_click(at(100., 100.), Modifiers::default());
    assert_eq!(state(&editor, cx), State::default());
}

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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
            gpui::ClipboardEntry::Image(image) => Some(image),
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
    // The letters are the darkest pixels of the original.
    let darkest = |image: &shots_document::Bitmap| image.bytes().iter().copied().min().unwrap();
    assert!(darkest(&fixtures::screenshot().cropped(area)) < 60);
    assert!(darkest(&copy.cropped(area)) > 100);
}

/// Draws the editor on the graphics processor and the exported image with Core
/// Graphics. Returns the average and the share of strong differences between
/// both images.
fn compare_with_export(state: State) -> Option<(f32, f32)> {
    /// A difference of a color channel that people see clearly.
    const STRONG: u8 = 64;

    // A virtual machine can have no graphics processor.
    gpui_platform::current_headless_renderer().ok()??;
    // The text system of macOS needs the main thread. The image does not use it,
    // because its texts are outlines.
    let text_system = Arc::new(NoopTextSystem::new());
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(|cx| {
        cx.set_global(Theme::dark());
        cx.set_global(Settings::default());
        actions::init(cx);
    });
    let shown = state.clone();
    let window = cx
        .open_window(WINDOW, |window, cx| {
            gpui::AppContext::new(cx, |cx| {
                Editor::new(fixtures::screenshot(), shown, None, window, cx)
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
    assert_eq!(image.pixel(1_250, 700), Some([0, 0, 0, 255]));
    let encoding = FileFormat::Png.encoding().unwrap();
    let (decoded, _) = decode(&encode(image, encoding, scale).unwrap()).unwrap();
    assert_eq!(decoded.pixel(1_250, 700), Some([0, 0, 0, 255]));
}
