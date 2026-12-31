//! Renders the windows with synthetic data and saves the images.
//!
//! The example uses the headless renderer of GPUI, so it needs no permission to
//! record the screen. The images contain no data of this Mac.
//!
//! ```sh
//! cargo run --release --example screenshots --features fixtures -- <directory>
//! ```
//!
//! With `--all` after the directory, the example also renders the windows that
//! the documentation does not show.

use std::{fs::File, io::BufWriter, path::Path, sync::Arc};

use anyhow::{Context as _, Result};
use gpui::{
    Action, AnyWindowHandle, AppContext as _, HeadlessAppContext, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, Render, Size,
    Window, point, px, size,
};
use image::{
    DynamicImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use shots::{
    actions::{self, SelectTool},
    assets::Assets,
    fixtures,
    scroll::Status,
    settings::Settings,
    theme::Theme,
    ui::{
        editor::Editor,
        overlay::{Overlay, Purpose},
        permission::Permission,
        preferences::Preferences,
        scroll_panel::{self, ScrollPanel},
        toast::{self, Toast},
    },
};
use shots_document::{PrivateWords, State, Tool, Unclear};

const EDITOR_SIZE: Size<Pixels> = size(px(1_180.), px(800.));
const SMALL_EDITOR_SIZE: Size<Pixels> = size(px(840.), px(560.));
const DISPLAY_SIZE: Size<Pixels> = size(px(1_280.), px(800.));

/// A step before the picture.
enum Step {
    Action(Box<dyn Action>),
    Press(Point<Pixels>),
    Move(Point<Pixels>, Option<MouseButton>),
    Release(Point<Pixels>),
}

fn action(action: impl Action) -> Step {
    Step::Action(Box::new(action))
}

/// Presses and releases the button at one position.
fn click(x: f32, y: f32) -> [Step; 2] {
    let position = point(px(x), px(y));
    [Step::Press(position), Step::Release(position)]
}

struct Output<'a> {
    directory: &'a Path,
}

fn main() -> Result<()> {
    let mut arguments = std::env::args().skip(1);
    let directory = arguments
        .next()
        .context("Pass the directory for the images")?;
    let output = Output {
        directory: Path::new(&directory),
    };
    let is_complete = arguments.any(|argument| argument == "--all");

    let with_backdrop = || State {
        backdrop: Some(fixtures::backdrop()),
        ..fixtures::annotations()
    };
    output.editor(
        "editor-dark",
        Theme::dark,
        EDITOR_SIZE,
        fixtures::annotations(),
        [action(SelectTool(Tool::Arrow))],
    )?;
    output.editor(
        "editor-light",
        Theme::light,
        EDITOR_SIZE,
        fixtures::annotations(),
        [action(SelectTool(Tool::Arrow))],
    )?;
    output.editor(
        "backdrop-light",
        Theme::light,
        EDITOR_SIZE,
        with_backdrop(),
        [action(SelectTool(Tool::Backdrop))],
    )?;
    output.overlay(
        "area-dark",
        Theme::dark,
        [
            Step::Press(point(px(484.), px(210.))),
            // The corner of the last bar is visible in the loupe.
            Step::Move(point(px(1_184.), px(360.)), Some(MouseButton::Left)),
        ],
    )?;
    if is_complete {
        output.editor(
            "selection-dark",
            Theme::dark,
            EDITOR_SIZE,
            fixtures::annotations(),
            [action(SelectTool(Tool::Select)), action(actions::SelectAll)],
        )?;
        output.editor(
            "crop-dark",
            Theme::dark,
            SMALL_EDITOR_SIZE,
            fixtures::annotations(),
            [
                action(SelectTool(Tool::Crop)),
                Step::Press(point(px(240.), px(160.))),
                Step::Move(point(px(560.), px(380.)), Some(MouseButton::Left)),
                Step::Release(point(px(560.), px(380.))),
            ],
        )?;
        for (name, tool) in [
            ("stamp-light", Tool::Stamp),
            ("redact-dark", Tool::Redact),
            ("rectangle-light", Tool::Rectangle),
        ] {
            let theme = if name.ends_with("light") {
                Theme::light
            } else {
                Theme::dark
            };
            let steps = [action(SelectTool(tool))];
            output.editor(
                name,
                theme,
                SMALL_EDITOR_SIZE,
                fixtures::annotations(),
                steps,
            )?;
        }
        let steps = std::iter::once(action(SelectTool(Tool::Text))).chain(click(640., 700.));
        output.editor(
            "text-dark",
            Theme::dark,
            EDITOR_SIZE,
            fixtures::annotations(),
            steps,
        )?;
        let steps = [Step::Move(point(px(600.), px(500.)), None)];
        output.overlay("window-dark", Theme::dark, steps)?;
        let steps = [Step::Move(point(px(1_270.), px(60.)), None)];
        output.overlay("edge-light", Theme::light, steps)?;
        for (name, theme) in [
            ("settings-dark", Theme::dark as fn() -> Theme),
            ("settings-light", Theme::light),
        ] {
            output.window(name, theme, size(px(520.), px(694.)), [], |window, cx| {
                let words = PrivateWords::from_lines("Project Falcon\nACME");
                cx.global_mut::<Settings>().private_words = words;
                Preferences::new(window, cx)
            })?;
        }
        let pointer = [Step::Move(point(px(600.), px(400.)), None)];
        output.window(
            "scroll-dark",
            Theme::dark,
            DISPLAY_SIZE,
            pointer,
            |window, cx| Overlay::on_single_screen(fixtures::screen(), Purpose::Scroll, window, cx),
        )?;
        for (name, unclear) in [
            ("scroll-panel-light", None),
            ("scroll-panel-lost-light", Some(Unclear::NoOverlap)),
            ("scroll-panel-repetition-light", Some(Unclear::Repetition)),
        ] {
            let status = Status {
                height: 12_345,
                unclear,
            };
            output.window(name, Theme::light, scroll_panel::SIZE, [], |_, _| {
                ScrollPanel::new(status)
            })?;
        }
        let message = "Saved Shots 2026-12-31 at 10.00.00.png. Click to show it in the Finder. \
            The image ends at the last clear position: the content moved too far. \
            Scroll more slowly. Rows can be missing, because many rows look the same. \
            Scroll slowly or select a larger area";
        output.window(
            "message-light",
            Theme::light,
            toast::ERROR_SIZE,
            [],
            |_, _| Toast::new(message.into(), None),
        )?;
        // The window closes immediately if the terminal can record the screen.
        let permission = size(px(460.), px(330.));
        let result = output.window(
            "permission-light",
            Theme::light,
            permission,
            [],
            Permission::new,
        );
        if let Err(error) = result {
            println!("{error:#}");
        }
    }
    Ok(())
}

impl Output<'_> {
    fn editor(
        &self,
        name: &str,
        theme: fn() -> Theme,
        size: Size<Pixels>,
        state: State,
        steps: impl IntoIterator<Item = Step>,
    ) -> Result<()> {
        self.window(name, theme, size, steps, |window, cx| {
            Editor::new(fixtures::screenshot(), state, None, window, cx)
        })
    }

    fn overlay(
        &self,
        name: &str,
        theme: fn() -> Theme,
        steps: impl IntoIterator<Item = Step>,
    ) -> Result<()> {
        self.window(name, theme, DISPLAY_SIZE, steps, |window, cx| {
            Overlay::on_single_screen(fixtures::screen(), Purpose::Image, window, cx)
        })
    }

    /// Opens a window, performs the steps, and writes the image.
    fn window<V: Render + 'static>(
        &self,
        name: &str,
        theme: fn() -> Theme,
        size: Size<Pixels>,
        steps: impl IntoIterator<Item = Step>,
        build: impl FnOnce(&mut Window, &mut gpui::Context<V>) -> V,
    ) -> Result<()> {
        let mut cx = app(theme);
        let window = cx.open_window(size, |window, cx| cx.new(|cx| build(window, cx)))?;
        cx.run_until_parked();
        // GPUI announces the appearance of a new window, which replaces the theme.
        cx.update(|cx| cx.set_global(theme()));
        for step in steps {
            cx.update_window(window.into(), |_, window, cx| {
                window.draw(cx).clear(cx);
                perform(step, window, cx);
            })?;
            cx.run_until_parked();
        }
        self.save(&mut cx, window.into(), name)
            .with_context(|| format!("Failed to render {name}"))
    }

    /// Draws the window and writes the image.
    fn save(&self, cx: &mut HeadlessAppContext, window: AnyWindowHandle, name: &str) -> Result<()> {
        cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))?;
        let path = self.directory.join(format!("{name}.png"));
        // The window is opaque, so the image needs no transparency.
        let image = DynamicImage::from(cx.capture_screenshot(window)?).into_rgb8();
        let file = BufWriter::new(File::create(&path)?);
        image.write_with_encoder(PngEncoder::new_with_quality(
            file,
            CompressionType::Best,
            FilterType::Adaptive,
        ))?;
        println!("{}", path.display());
        Ok(())
    }
}

/// Creates an app without a display.
fn app(theme: fn() -> Theme) -> HeadlessAppContext {
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(|cx| {
        cx.set_global(theme());
        cx.set_global(Settings::with_default_shortcuts());
        actions::init(cx);
    });
    cx
}

fn perform(step: Step, window: &mut Window, cx: &mut gpui::App) {
    let modifiers = Modifiers::default();
    let event = match step {
        Step::Action(action) => {
            window.dispatch_action(action, cx);
            return;
        }
        Step::Press(position) => PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        Step::Move(position, pressed_button) => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button,
            modifiers,
        }),
        Step::Release(position) => PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        }),
    };
    window.dispatch_event(event, cx);
}
