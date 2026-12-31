//! The controls around the image.

use gpui_kit::{
    AnyElement, Context, Hsla, IntoElement, MouseButton, Role, SharedString, Toggled, Window,
    canvas, component::Theme, div, linear_color_stop, linear_gradient, prelude::*, px,
};
use shots_document::{
    Annotation, AnnotationId, Color, Fill, Method, Rect, Shape, Stamp, Style, Tool,
};

use super::{CORNER_RADIUS, Editor, PADDINGS, WIDTHS, count};
use crate::{
    actions::{
        BringToFront, CopyImage, CopyText, Delete, Pin, RedactPrivateText, Redo, Save, SelectTool,
        SendToBack, TOOLS, Undo, ZoomIn, ZoomOut, ZoomToFit, dispatch,
    },
    assets::IconName,
    output::DragFile,
    painter::{Painter, View, hsla},
    settings::Settings,
    theme::{guide, tabular_digits},
    ui::components::{Button, control, divider, radio_group, tooltip},
};

const TITLE_BAR_HEIGHT: gpui_kit::Pixels = px(46.);
const STATUS_BAR_HEIGHT: gpui_kit::Pixels = px(34.);
/// The space for the buttons that close, minimize, and zoom the window.
const WINDOW_BUTTONS_WIDTH: gpui_kit::Pixels = px(78.);
const RAIL_WIDTH: gpui_kit::Pixels = px(46.);
const TOOL_SIZE: gpui_kit::Pixels = px(32.);
const SWATCH_SIZE: gpui_kit::Pixels = px(18.);

/// The controls that apply to the selection or to the current tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Controls {
    color: bool,
    width: bool,
    filled: bool,
    outlined: bool,
    shadow: bool,
    rounded: bool,
    stamp: bool,
    method: bool,
}

impl Controls {
    fn for_tool(tool: Tool) -> Self {
        let line = Self {
            color: true,
            width: true,
            outlined: true,
            shadow: true,
            ..Self::default()
        };
        match tool {
            Tool::Select | Tool::Crop | Tool::Backdrop | Tool::Spotlight => Self::default(),
            Tool::Arrow | Tool::Line | Tool::Pen | Tool::Number => line,
            Tool::Ellipse | Tool::Text => Self {
                filled: true,
                ..line
            },
            Tool::Rectangle => Self {
                filled: true,
                rounded: true,
                ..line
            },
            Tool::Highlighter => Self {
                outlined: false,
                shadow: false,
                ..line
            },
            Tool::Stamp => Self {
                color: false,
                stamp: true,
                ..line
            },
            Tool::Redact => Self {
                width: true,
                method: true,
                ..Self::default()
            },
        }
    }
}

impl Controls {
    /// Returns the controls for several annotations. General controls apply to
    /// a part of them, and special controls need the same type.
    fn combined(self, other: Self) -> Self {
        Self {
            color: self.color || other.color,
            width: self.width || other.width,
            filled: self.filled || other.filled,
            outlined: self.outlined || other.outlined,
            shadow: self.shadow || other.shadow,
            rounded: self.rounded && other.rounded,
            stamp: self.stamp && other.stamp,
            method: self.method && other.method,
        }
    }
}

/// Returns the tool that creates a shape.
fn tool_of(shape: &Shape) -> Tool {
    match shape {
        Shape::Arrow { .. } => Tool::Arrow,
        Shape::Line { .. } => Tool::Line,
        Shape::Rectangle { .. } => Tool::Rectangle,
        Shape::Ellipse { .. } => Tool::Ellipse,
        Shape::Pen { .. } => Tool::Pen,
        Shape::Highlighter { .. } => Tool::Highlighter,
        Shape::Text { .. } => Tool::Text,
        Shape::Number { .. } => Tool::Number,
        Shape::Stamp { .. } => Tool::Stamp,
        Shape::Spotlight { .. } => Tool::Spotlight,
        Shape::Redaction { .. } => Tool::Redact,
    }
}

/// The value for a drag of the whole image to another app.
struct DraggedImage;

/// The label next to the pointer during a drag.
struct DragPreview;

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::components::floating(cx)
            .px_2p5()
            .py_1()
            .text_size(px(12.))
            .child("Drop the image in another app")
    }
}

impl Editor {
    pub(super) fn title_bar(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let left = if window.is_fullscreen() {
            px(12.)
        } else {
            WINDOW_BUTTONS_WIDTH
        };
        div()
            .id("title-bar")
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(TITLE_BAR_HEIGHT)
            .pl(left)
            .pr_2p5()
            .border_b_1()
            .border_color(theme.border)
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
            .child(
                Button::icon_only("undo", "Undo", IconName::Undo)
                    .hint("⌘Z")
                    .enabled(self.document.can_undo())
                    .on_click(dispatch(Undo)),
            )
            .child(
                Button::icon_only("redo", "Redo", IconName::Redo)
                    .hint("⇧⌘Z")
                    .enabled(self.document.can_redo())
                    .on_click(dispatch(Redo)),
            )
            .child(divider(theme))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .items_center()
                    .gap_2()
                    .children(self.style_controls(theme, cx)),
            )
            .child(
                Button::icon_only("pin", "Pin above all windows", IconName::Pin)
                    .hint("⌘P")
                    .on_click(dispatch(Pin)),
            )
            .child(
                Button::new("copy", "Copy")
                    .icon(IconName::Copy)
                    .hint("⇧⌘C")
                    .on_click(dispatch(CopyImage)),
            )
            .child(
                Button::new("save", "Save")
                    .icon(IconName::Save)
                    .hint("⌘S")
                    .primary()
                    .on_click(dispatch(Save)),
            )
    }

    /// Returns the controls for the selection, or for the current tool.
    fn style_controls(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tool = self.tool;
        match tool {
            Tool::Crop => return self.crop_controls(theme, cx),
            Tool::Backdrop if self.selection.is_empty() => {
                return self.backdrop_controls(theme, cx);
            }
            _ => {}
        }
        let last = Self::last_style(cx);
        let changed: Vec<_> = self
            .styled_annotations()
            .into_iter()
            .filter_map(|id| self.document.annotation(id))
            .collect();
        let controls_of = |annotation: &Annotation| Controls::for_tool(tool_of(&annotation.shape));
        let controls = changed
            .iter()
            .map(|annotation| controls_of(annotation))
            .reduce(Controls::combined)
            .unwrap_or_else(|| Controls::for_tool(tool));
        // Only some annotations have a color. The first one with a color
        // represents the others.
        let annotation = changed
            .iter()
            .find(|annotation| controls_of(annotation).color)
            .or(changed.first());
        let style = annotation.map_or_else(|| self.new_style(cx), |found| found.style);
        let mut options = last.options;
        match annotation.map(|found| &found.shape) {
            Some(Shape::Rectangle { rounded, .. }) => options.rounded = *rounded,
            Some(Shape::Stamp { stamp, .. }) => options.stamp = *stamp,
            Some(Shape::Redaction { method, .. }) => options.method = *method,
            _ => {}
        }

        let mut elements: Vec<AnyElement> = Vec::new();
        if controls.stamp {
            elements.push(
                self.stamp_picker(options.stamp, theme, cx)
                    .into_any_element(),
            );
        }
        if controls.method {
            elements.push(
                self.method_picker(options.method, theme, cx)
                    .into_any_element(),
            );
        }
        // Only a cover has a color.
        if controls.color || (controls.method && options.method == Method::Cover) {
            elements.push(self.color_picker(style.color, theme, cx).into_any_element());
        }
        if controls.width {
            elements.push(self.width_picker(style, theme, cx).into_any_element());
        }
        if controls.filled {
            let is_on = style.filled;
            elements.push(
                Button::icon_only("filled", "Fill", IconName::Fill)
                    .toggled(is_on)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.restyle(
                            window,
                            cx,
                            |last| last.filled = !is_on,
                            |annotation| annotation.style.filled = !is_on,
                        );
                    }))
                    .into_any_element(),
            );
        }
        if controls.outlined {
            let is_on = style.outlined;
            elements.push(
                Button::icon_only("outlined", "White border", IconName::Outline)
                    .toggled(is_on)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.restyle(
                            window,
                            cx,
                            |last| last.outlined = !is_on,
                            |annotation| annotation.style.outlined = !is_on,
                        );
                    }))
                    .into_any_element(),
            );
        }
        if controls.shadow {
            let is_on = style.shadow;
            elements.push(
                Button::icon_only("shadow", "Shadow", IconName::Shadow)
                    .toggled(is_on)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.restyle(
                            window,
                            cx,
                            |last| last.shadow = !is_on,
                            |annotation| annotation.style.shadow = !is_on,
                        );
                    }))
                    .into_any_element(),
            );
        }
        if controls.rounded {
            let is_on = options.rounded;
            elements.push(
                Button::icon_only("rounded", "Round corners", IconName::Corners)
                    .toggled(is_on)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.restyle(
                            window,
                            cx,
                            |last| last.options.rounded = !is_on,
                            |annotation| {
                                if let Shape::Rectangle { rounded, .. } = &mut annotation.shape {
                                    *rounded = !is_on;
                                }
                            },
                        );
                    }))
                    .into_any_element(),
            );
        }
        if controls.method {
            elements.push(
                Button::new("private", "Find private text")
                    .icon(IconName::Shield)
                    .hint("⇧⌘X")
                    .enabled(!self.is_working)
                    .on_click(dispatch(RedactPrivateText))
                    .into_any_element(),
            );
        }
        elements
    }

    fn color_picker(
        &self,
        selected: Color,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        const NAMES: [&str; Color::PALETTE.len()] = [
            "Pink", "Orange", "Yellow", "Green", "Blue", "Purple", "Black", "White",
        ];
        let swatches = Color::PALETTE.into_iter().zip(NAMES).map(|(color, name)| {
            swatch(name, color == selected, theme)
                .bg(hsla(color))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.restyle(
                        window,
                        cx,
                        |last| last.color = color,
                        |annotation| annotation.style.color = color,
                    );
                }))
        });
        div()
            .id("colors")
            .role(Role::RadioGroup)
            .aria_label("Color")
            .flex()
            .flex_none()
            .gap_1()
            .children(swatches.collect::<Vec<_>>())
    }

    fn width_picker(
        &self,
        style: Style,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        const NAMES: [&str; WIDTHS.len()] = ["Thin", "Medium", "Thick", "Very thick"];
        let scale = self.picture.scale();
        let options = WIDTHS.into_iter().zip(NAMES).enumerate();
        let options = options.map(|(index, (width, name))| {
            // A handle can create a width between the options.
            let is_selected = (style.width - width * scale).abs() < 0.01;
            let color = if is_selected {
                theme.background
            } else {
                theme.foreground
            };
            let (active, hover) = (theme.primary, theme.accent);
            control(name, Role::RadioButton, name, theme)
                .aria_toggled(Toggled::from(is_selected))
                .flex()
                .items_center()
                .justify_center()
                .size(px(26.))
                .rounded(px(6.))
                .map(|this| match is_selected {
                    true => this.bg(active),
                    false => this.hover(move |style| style.bg(hover)),
                })
                .tooltip(tooltip(name))
                .child(
                    div()
                        .size(px(3. + 3. * index as f32))
                        .rounded_full()
                        .bg(color),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    let width = width * this.picture.scale();
                    this.restyle(
                        window,
                        cx,
                        |last| last.width = index,
                        |annotation| annotation.style.width = width,
                    );
                }))
        });
        div()
            .id("widths")
            .role(Role::RadioGroup)
            .aria_label("Size")
            .flex()
            .flex_none()
            .children(options.collect::<Vec<_>>())
    }

    fn stamp_picker(
        &self,
        selected: Stamp,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let options = Stamp::ALL.into_iter().map(|stamp| {
            let name = stamp_name(stamp);
            let is_selected = stamp == selected;
            control(name, Role::RadioButton, name, theme)
                .aria_toggled(Toggled::from(is_selected))
                .p(px(2.))
                .rounded_full()
                .when(is_selected, |this| this.border_color(guide()))
                .tooltip(tooltip(name))
                .child(stamp_preview(stamp))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.restyle(
                        window,
                        cx,
                        |last| last.options.stamp = stamp,
                        |annotation| {
                            if let Shape::Stamp { stamp: old, .. } = &mut annotation.shape {
                                *old = stamp;
                            }
                        },
                    );
                }))
        });
        div()
            .id("stamps")
            .role(Role::RadioGroup)
            .aria_label("Symbol")
            .flex()
            .flex_none()
            .gap_0p5()
            .children(options.collect::<Vec<_>>())
    }

    fn method_picker(
        &self,
        selected: Method,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let editor = cx.weak_entity();
        let name = |method| match method {
            Method::Pixelate => "Pixelate",
            Method::Blur => "Blur",
            Method::Cover => "Cover",
        };
        radio_group(
            "Method",
            &Method::ALL,
            selected,
            name,
            theme,
            move |method, window, cx| {
                let _ = editor.update(cx, |this, cx| {
                    this.restyle(
                        window,
                        cx,
                        |last| last.options.method = method,
                        |annotation| {
                            if let Shape::Redaction { method: old, .. } = &mut annotation.shape {
                                *old = method;
                            }
                        },
                    );
                });
            },
        )
    }

    fn crop_controls(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let crop = self.crop.unwrap_or_default();
        vec![
            pixel_size(crop, theme).into_any_element(),
            Button::new("reset-crop", "Whole image")
                .enabled(self.can_move_crop())
                .on_click(cx.listener(|this, _, _, cx| this.reset_crop(cx)))
                .into_any_element(),
            Button::new("apply-crop", "Crop")
                .icon(IconName::Check)
                .hint("Return")
                .on_click(cx.listener(|this, _, _, cx| this.apply_crop(cx)))
                .into_any_element(),
        ]
    }

    fn backdrop_controls(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        const NAMES: [&str; Fill::PRESETS.len()] = [
            "Dusk", "Sunrise", "Lagoon", "Orchid", "Slate", "Fog", "White", "Black",
        ];
        const PADDING_NAMES: [&str; PADDINGS.len()] = ["S", "M", "L"];
        let current = self.document.state().backdrop;
        let default = self.default_backdrop();
        let scale = self.picture.scale();

        let none = Button::new("no-backdrop", "None")
            .toggled(current.is_none())
            .on_click(cx.listener(|this, _, window, cx| {
                this.set_backdrop(|_| None, window, cx);
            }));
        let fills = Fill::PRESETS.into_iter().zip(NAMES).map(|(fill, name)| {
            let is_selected = current.is_some_and(|backdrop| backdrop.fill == fill);
            let gradient = linear_gradient(
                135.,
                linear_color_stop(hsla(fill.0), 0.),
                linear_color_stop(hsla(fill.1), 1.),
            );
            swatch(name, is_selected, theme)
                .bg(gradient)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_backdrop(
                        |old| {
                            Some(shots_document::Backdrop {
                                fill,
                                ..old.unwrap_or(default)
                            })
                        },
                        window,
                        cx,
                    );
                }))
        });
        let mut elements = vec![
            none.into_any_element(),
            div()
                .flex()
                .flex_none()
                .gap_1()
                .children(fills.collect::<Vec<_>>())
                .into_any_element(),
        ];
        let Some(backdrop) = current else {
            return elements;
        };
        let selected = PADDINGS
            .iter()
            .position(|padding| (padding * scale - backdrop.padding).abs() < 0.01)
            .unwrap_or(PADDINGS.len());
        let editor = cx.weak_entity();
        elements.push(
            radio_group(
                "Space",
                &[0, 1, 2],
                selected,
                |index| PADDING_NAMES[index],
                theme,
                move |index, window, cx| {
                    let _ = editor.update(cx, |this, cx| {
                        let padding = PADDINGS[index] * scale;
                        let change = |old: Option<shots_document::Backdrop>| {
                            old.map(|old| shots_document::Backdrop { padding, ..old })
                        };
                        this.set_backdrop(change, window, cx);
                    });
                },
            )
            .into_any_element(),
        );
        let is_round = backdrop.corner_radius > 0.;
        elements.push(
            Button::icon_only("backdrop-corners", "Round corners", IconName::Corners)
                .toggled(is_round)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let corner_radius = if is_round { 0. } else { CORNER_RADIUS * scale };
                    let change = |old: Option<shots_document::Backdrop>| {
                        old.map(|old| shots_document::Backdrop {
                            corner_radius,
                            ..old
                        })
                    };
                    this.set_backdrop(change, window, cx);
                }))
                .into_any_element(),
        );
        let shadow = backdrop.shadow;
        elements.push(
            Button::icon_only("backdrop-shadow", "Shadow", IconName::Shadow)
                .toggled(shadow)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let change = |old: Option<shots_document::Backdrop>| {
                        old.map(|old| shots_document::Backdrop {
                            shadow: !shadow,
                            ..old
                        })
                    };
                    this.set_backdrop(change, window, cx);
                }))
                .into_any_element(),
        );
        elements
    }

    pub(super) fn tool_rail(&self, theme: &Theme) -> impl IntoElement + use<> {
        let current = self.tool;
        div()
            .id("tools")
            .role(Role::Toolbar)
            .aria_label("Tools")
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .gap_0p5()
            .w(RAIL_WIDTH)
            .py_1p5()
            .border_r_1()
            .border_color(theme.border)
            .overflow_y_scroll()
            .children(TOOLS.iter().map(|&(tool, name, key)| {
                Button::icon_only(name, name, IconName::of_tool(tool))
                    .hint(key.to_uppercase())
                    .size(TOOL_SIZE)
                    .toggled(tool == current)
                    .on_click(dispatch(SelectTool(tool)))
            }))
    }

    pub(super) fn status_bar(
        &self,
        theme: &Theme,
        _: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let percent = (self.relative_zoom() * 100.).round();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .h(STATUS_BAR_HEIGHT)
            .px_2p5()
            .border_t_1()
            .border_color(theme.border)
            .child(pixel_size(self.document.canvas(), theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .children(self.notice.clone()),
            )
            .when(!self.selection.is_empty(), |this| {
                let selected = count(self.selection.len(), "annotation");
                this.child(div().text_color(theme.muted_foreground).child(selected))
                    .child(
                        Button::icon_only("front", "Bring to front", IconName::Front)
                            .hint("⇧⌘]")
                            .on_click(dispatch(BringToFront)),
                    )
                    .child(
                        Button::icon_only("back", "Send to back", IconName::Back)
                            .hint("⇧⌘[")
                            .on_click(dispatch(SendToBack)),
                    )
                    .child(
                        Button::icon_only("delete", "Delete", IconName::Trash)
                            .hint("⌫")
                            .on_click(dispatch(Delete)),
                    )
                    .child(divider(theme))
            })
            .child(
                Button::icon_only("copy-text", "Copy the text of the image", IconName::Scan)
                    .hint("⌥⌘C")
                    .enabled(!self.is_working)
                    .on_click(dispatch(CopyText)),
            )
            .child(divider(theme))
            .child(
                Button::icon_only("zoom-out", "Zoom out", IconName::Minus)
                    .hint("⌘−")
                    .on_click(dispatch(ZoomOut)),
            )
            .child(
                control("zoom-to-fit", Role::Button, "Zoom to fit", theme)
                    .w(px(46.))
                    .rounded(px(6.))
                    .text_center()
                    .font_features(tabular_digits())
                    .tooltip(tooltip("Zoom to fit  ⌘9"))
                    .on_click(dispatch(ZoomToFit))
                    .child(format!("{percent}%")),
            )
            .child(
                Button::icon_only("zoom-in", "Zoom in", IconName::Plus)
                    .hint("⌘+")
                    .on_click(dispatch(ZoomIn)),
            )
            .child(divider(theme))
            .child(self.drag_source(theme, cx))
    }

    /// Returns the control for a drag of the image to another app.
    fn drag_source(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let editor = cx.weak_entity();
        let hover = theme.accent;
        div()
            .id("drag-image")
            .role(Role::Button)
            .aria_label("Drag the image to another app")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(26.))
            .px_2()
            .rounded(px(6.))
            .cursor_grab()
            .hover(move |style| style.bg(hover))
            .child(crate::ui::components::icon(
                IconName::Grip,
                theme.muted_foreground,
            ))
            .child("Drag image")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.complete(window, cx);
                    let format = cx.global::<Settings>().format;
                    this.drag_file = Some(DragFile::create(this.job(cx), format, cx));
                }),
            )
            .on_drag(DraggedImage, |_, _, _, cx| cx.new(|_| DragPreview))
            .external_drag_payload(move |_: &DraggedImage, _, cx| {
                // The annotations stay unsaved, because the other app can refuse
                // the file.
                let file = editor
                    .update(cx, |this, _| this.drag_file.take()?.wait())
                    .ok()??;
                Some(gpui_kit::ExternalDragPayload::Files(
                    gpui_kit::FileDragPaths::new([(file, false)]),
                ))
            })
    }
}

/// Creates a round button that shows a color.
fn swatch(
    name: &'static str,
    is_selected: bool,
    theme: &Theme,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let ring: Hsla = if is_selected { guide() } else { theme.border };
    control(name, Role::RadioButton, name, theme)
        .aria_toggled(Toggled::from(is_selected))
        .size(SWATCH_SIZE)
        .rounded_full()
        .border_color(ring)
        .when(is_selected, |this| this.border_2())
        .tooltip(tooltip(name))
}

fn pixel_size(area: Rect, theme: &Theme) -> impl IntoElement + use<> {
    let text: SharedString = format!(
        "{} × {} px",
        area.size.width.round(),
        area.size.height.round()
    )
    .into();
    div()
        .flex_none()
        .text_color(theme.muted_foreground)
        .font_features(tabular_digits())
        .child(text)
}

const fn stamp_name(stamp: Stamp) -> &'static str {
    match stamp {
        Stamp::Check => "Correct",
        Stamp::Cross => "Wrong",
        Stamp::Attention => "Attention",
        Stamp::Question => "Question",
        Stamp::Heart => "Heart",
        Stamp::Star => "Star",
    }
}

/// Draws a stamp with the same code as the image.
fn stamp_preview(stamp: Stamp) -> impl IntoElement {
    const SIDE: f32 = 20.;
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let annotation = Annotation {
                id: AnnotationId::default(),
                shape: Shape::Stamp {
                    center: shots_document::point(SIDE / 2., SIDE / 2.),
                    stamp,
                },
                style: Style {
                    color: Color::WHITE,
                    width: 2.,
                    filled: false,
                    outlined: false,
                    shadow: false,
                },
            };
            let shaper = shots_macos::CoreTextShaper::new();
            let view = View {
                origin: bounds.origin,
                zoom: 1.,
            };
            let items = shots_document::draw(&annotation, &shaper);
            Painter::default().paint(&items, view, window);
        },
    )
    .size(px(SIDE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawing_tool_has_controls() {
        for (tool, name, _) in TOOLS {
            let creates_shape = tool
                .shape_at(Default::default(), Default::default(), 1)
                .inspect(|shape| assert_eq!(tool_of(shape), tool))
                .is_some();
            let has_controls = Controls::for_tool(tool) != Controls::default();
            assert_eq!(
                creates_shape && tool != Tool::Spotlight,
                has_controls,
                "{name}"
            );
        }
    }
}
