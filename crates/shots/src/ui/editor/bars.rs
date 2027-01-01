//! The controls around the image.

use std::{panic::Location, rc::Rc};

use gpui_kit::{
    AnyElement, App, Axis, ClickEvent, Context, Div, ElementId, Hsla, IntoElement, Keystroke,
    MouseButton, Role, SharedString, Text, Window,
    base::{Radio, RadioGroup},
    canvas,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _, Size, TitleBar,
        button::{Button, ButtonVariants as _, Toggle, ToggleGroup, ToggleVariants as _},
        kbd::Kbd,
        separator::Separator,
        status_bar::StatusBar,
        tooltip::Tooltip,
    },
    div, linear_color_stop, linear_gradient,
    prelude::*,
    px, text,
};
use shots_document::{
    Annotation, AnnotationId, Color, Fill, Method, Rect, Shape, Stamp, Style, Tool,
};

use super::{CORNER_RADIUS, Editor, PADDINGS, WIDTHS, count};
use crate::{
    actions::{
        BringToFront, Confirm, CopyImage, CopyText, DELETE_KEY, Delete, EDITOR_CONTEXT,
        OPTIONS_CONTEXT, Pin, RedactPrivateText, Redo, Save, SelectTool, SendToBack, TOOLS, Undo,
        ZoomIn, ZoomOut, ZoomToFit, dispatch,
    },
    assets::IconName,
    output::DragFile,
    painter::{Painter, View, hsla},
    settings::Settings,
    theme::{BODY, guide, tabular_digits},
    ui::components::{controls, floating},
};

const TITLE_BAR_HEIGHT: gpui_kit::Pixels = px(46.);
const STATUS_BAR_HEIGHT: gpui_kit::Pixels = px(34.);
/// The space before the first control in a full screen, which hides the buttons
/// of the window.
const FULL_SCREEN_MARGIN: gpui_kit::Pixels = px(12.);
const RAIL_WIDTH: gpui_kit::Pixels = px(46.);
const SWATCH_SIZE: gpui_kit::Pixels = px(18.);
/// A window that is not as wide has no space for the longest label.
const WIDE_WINDOW: gpui_kit::Pixels = px(960.);
const SEPARATOR_HEIGHT: gpui_kit::Pixels = px(18.);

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
        floating(cx)
            .px_2p5()
            .py_1()
            .text_size(BODY)
            .child(text!("Drop the image in another app"))
    }
}

impl Editor {
    pub(super) fn title_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        TitleBar::new()
            .h(TITLE_BAR_HEIGHT)
            .when(window.is_fullscreen(), |this| this.pl(FULL_SCREEN_MARGIN))
            .child(
                div()
                    .flex()
                    .size_full()
                    .items_center()
                    .gap_2()
                    .pr_2p5()
                    .child(
                        controls()
                            .gap_1()
                            .child(
                                icon_button("undo", IconName::Undo)
                                    .tooltip_with_action("Undo", &Undo, Some(EDITOR_CONTEXT))
                                    .disabled(!self.document.can_undo())
                                    .on_click(dispatch(Undo)),
                            )
                            .child(
                                icon_button("redo", IconName::Redo)
                                    .tooltip_with_action("Redo", &Redo, Some(EDITOR_CONTEXT))
                                    .disabled(!self.document.can_redo())
                                    .on_click(dispatch(Redo)),
                            )
                            .child(separator()),
                    )
                    .child(
                        // The space after the controls moves the window.
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(controls().gap_2().children(self.style_controls(window, cx))),
                    )
                    .child(
                        controls()
                            .gap_2()
                            .child(
                                icon_button("pin", IconName::Pin)
                                    .tooltip_with_action(
                                        "Pin above all windows",
                                        &Pin,
                                        Some(EDITOR_CONTEXT),
                                    )
                                    .on_click(dispatch(Pin)),
                            )
                            .child(
                                Button::new("copy")
                                    .outline()
                                    .small()
                                    .icon(IconName::Copy)
                                    .label("Copy")
                                    .tooltip_with_action(
                                        "Copy the image",
                                        &CopyImage,
                                        Some(EDITOR_CONTEXT),
                                    )
                                    .on_click(dispatch(CopyImage)),
                            )
                            .child(
                                Button::new("save")
                                    .primary()
                                    .small()
                                    .icon(IconName::Save)
                                    .label("Save")
                                    .tooltip_with_action(
                                        "Save the image",
                                        &Save,
                                        Some(EDITOR_CONTEXT),
                                    )
                                    .on_click(dispatch(Save)),
                            ),
                    ),
            )
    }

    /// Returns the controls for the selection, or for the current tool.
    fn style_controls(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tool = self.tool;
        match tool {
            Tool::Crop => return self.crop_controls(cx),
            Tool::Backdrop if self.selection.is_empty() => {
                return self.backdrop_controls(cx);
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
            elements.push(self.stamp_picker(options.stamp, cx).into_any_element());
        }
        if controls.method {
            elements.push(self.method_picker(options.method, cx).into_any_element());
        }
        // Only a cover has a color.
        if controls.color || (controls.method && options.method == Method::Cover) {
            elements.push(self.color_picker(style.color, cx).into_any_element());
        }
        if controls.width {
            elements.push(self.width_picker(style, cx).into_any_element());
        }
        if controls.filled {
            let is_on = style.filled;
            elements.push(
                switch_button("filled", "Fill", IconName::Fill, is_on)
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
                switch_button("outlined", "White border", IconName::Outline, is_on)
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
                switch_button("shadow", "Shadow", IconName::Shadow, is_on)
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
                switch_button("rounded", "Round corners", IconName::Corners, is_on)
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
            let is_wide = window.viewport_size().width >= WIDE_WINDOW;
            elements.push(
                Button::new("private")
                    .outline()
                    .small()
                    .icon(IconName::Shield)
                    .when(is_wide, |this| this.label("Find private text"))
                    .accessibility_label("Find private text")
                    .tooltip_with_action(
                        "Find private text",
                        &RedactPrivateText,
                        Some(EDITOR_CONTEXT),
                    )
                    .disabled(self.is_working)
                    .on_click(dispatch(RedactPrivateText))
                    .into_any_element(),
            );
        }
        elements
    }

    fn color_picker(&self, selected: Color, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const NAMES: [&str; Color::PALETTE.len()] = [
            "Pink", "Orange", "Yellow", "Green", "Blue", "Purple", "Black", "White",
        ];
        let swatches = Color::PALETTE.into_iter().zip(NAMES).map(|(color, name)| {
            let select = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.restyle(
                    window,
                    cx,
                    |last| last.color = color,
                    |annotation| annotation.style.color = color,
                );
            };
            swatch(name, color == selected, select, cx).bg(hsla(color))
        });
        options("colors", "Color", swatches.collect::<Vec<_>>())
    }

    fn width_picker(&self, style: Style, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const NAMES: [&str; WIDTHS.len()] = ["Thin", "Medium", "Thick", "Very thick"];
        let scale = self.picture.scale();
        // A handle can create a width between the options.
        let selected = WIDTHS
            .iter()
            .position(|width| (style.width - width * scale).abs() < 0.01);
        let items = NAMES.into_iter().enumerate().map(|(index, name)| {
            let dot = div()
                .size(px(3. + 3. * index as f32))
                .rounded_full()
                .bg(cx.theme().foreground);
            option(name, selected == Some(index), cx)
                .tooltip(name)
                .child(dot)
        });
        choice("widths", "Size", items)
            .on_click(select_with(selected, cx, |this, index, window, cx| {
                let width = WIDTHS[index] * this.picture.scale();
                this.restyle(
                    window,
                    cx,
                    |last| last.width = index,
                    |annotation| annotation.style.width = width,
                );
            }))
            .in_options()
    }

    fn stamp_picker(&self, selected: Stamp, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let items = Stamp::ALL.into_iter().map(|stamp| {
            let name = stamp_name(stamp);
            option(name, stamp == selected, cx)
                .tooltip(name)
                .child(stamp_preview(stamp))
        });
        let selected = Stamp::ALL.iter().position(|stamp| *stamp == selected);
        choice("stamps", "Symbol", items)
            .on_click(select_with(selected, cx, |this, index, window, cx| {
                let stamp = Stamp::ALL[index];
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
            .in_options()
    }

    fn method_picker(&self, selected: Method, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let items = Method::ALL.into_iter().map(|method| {
            let name = match method {
                Method::Pixelate => "Pixelate",
                Method::Blur => "Blur",
                Method::Cover => "Cover",
            };
            option(name, method == selected, cx).label(name)
        });
        let selected = Method::ALL.iter().position(|method| *method == selected);
        choice("methods", "Method", items)
            .outline()
            .segmented()
            .on_click(select_with(selected, cx, |this, index, window, cx| {
                let method = Method::ALL[index];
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
            }))
            .in_options()
    }

    fn crop_controls(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let crop = self.crop.unwrap_or_default();
        vec![
            pixel_size(crop).into_any_element(),
            Button::new("reset-crop")
                .outline()
                .small()
                .label("Whole image")
                .disabled(!self.can_move_crop())
                .on_click(cx.listener(|this, _, _, cx| this.reset_crop(cx)))
                .into_any_element(),
            Button::new("apply-crop")
                .outline()
                .small()
                .icon(IconName::Check)
                .label("Crop")
                .tooltip_with_action("Apply the crop", &Confirm, Some(EDITOR_CONTEXT))
                .on_click(cx.listener(|this, _, _, cx| this.apply_crop(cx)))
                .into_any_element(),
        ]
    }

    fn backdrop_controls(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        const NAMES: [&str; Fill::PRESETS.len()] = [
            "Dusk", "Sunrise", "Lagoon", "Orchid", "Slate", "Fog", "White", "Black",
        ];
        const PADDING_NAMES: [&str; PADDINGS.len()] = ["S", "M", "L"];
        let current = self.document.state().backdrop;
        let default = self.default_backdrop();
        let scale = self.picture.scale();

        let none = Button::new("no-backdrop")
            .ghost()
            .small()
            .label("None")
            .selected(current.is_none())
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
            let select = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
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
            };
            swatch(name, is_selected, select, cx).bg(gradient)
        });
        let mut elements = vec![
            none.into_any_element(),
            options("backdrops", "Backdrop", fills.collect::<Vec<_>>()).into_any_element(),
        ];
        let Some(backdrop) = current else {
            return elements;
        };
        let selected = PADDINGS
            .iter()
            .position(|padding| (padding * scale - backdrop.padding).abs() < 0.01);
        let paddings = PADDING_NAMES.into_iter().enumerate();
        let paddings =
            paddings.map(|(index, name)| option(name, selected == Some(index), cx).label(name));
        elements.push(
            choice("paddings", "Space", paddings)
                .outline()
                .segmented()
                .on_click(select_with(selected, cx, move |this, index, window, cx| {
                    let padding = PADDINGS[index] * scale;
                    let change = |old: Option<shots_document::Backdrop>| {
                        old.map(|old| shots_document::Backdrop { padding, ..old })
                    };
                    this.set_backdrop(change, window, cx);
                }))
                .in_options()
                .into_any_element(),
        );
        let is_round = backdrop.corner_radius > 0.;
        elements.push(
            switch_button(
                "backdrop-corners",
                "Round corners",
                IconName::Corners,
                is_round,
            )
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
            switch_button("backdrop-shadow", "Shadow", IconName::Shadow, shadow)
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

    /// Returns the tools.
    ///
    /// The toolbar of the library arranges its buttons only in a row, so the app
    /// draws the column.
    pub(super) fn tool_rail(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let current = self.tool;
        controls()
            .id("tools")
            .role(Role::Toolbar)
            .aria_label("Tools")
            .flex_col()
            .gap_0p5()
            .w(RAIL_WIDTH)
            .py_1p5()
            .border_r_1()
            .border_color(cx.theme().border)
            .overflow_y_scroll()
            .children(TOOLS.iter().map(|&(tool, name, _)| {
                icon_button(name, IconName::of_tool(tool))
                    .with_size(Size::Medium)
                    .tooltip_with_action(name, &SelectTool(tool), Some(EDITOR_CONTEXT))
                    .selected(tool == current)
                    .toggled(tool == current)
                    .on_click(dispatch(SelectTool(tool)))
            }))
    }

    pub(super) fn status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let zoom = format!("{}%", (self.relative_zoom() * 100.).round());
        let selection = (!self.selection.is_empty()).then(|| {
            controls()
                .gap_1p5()
                .child(text!(count(self.selection.len(), "annotation")))
                .child(
                    icon_button("front", IconName::Front)
                        .tooltip_with_action("Bring to front", &BringToFront, Some(EDITOR_CONTEXT))
                        .on_click(dispatch(BringToFront)),
                )
                .child(
                    icon_button("back", IconName::Back)
                        .tooltip_with_action("Send to back", &SendToBack, Some(EDITOR_CONTEXT))
                        .on_click(dispatch(SendToBack)),
                )
                .child(delete_button())
                .child(separator())
        });
        let image = controls()
            .gap_1p5()
            .child(
                icon_button("copy-text", IconName::Scan)
                    .tooltip_with_action(
                        "Copy the text of the image",
                        &CopyText,
                        Some(EDITOR_CONTEXT),
                    )
                    .disabled(self.is_working)
                    .on_click(dispatch(CopyText)),
            )
            .child(separator())
            .child(
                icon_button("zoom-out", IconName::Minus)
                    .tooltip_with_action("Zoom out", &ZoomOut, Some(EDITOR_CONTEXT))
                    .on_click(dispatch(ZoomOut)),
            )
            .child(
                Button::new("zoom-to-fit")
                    .ghost()
                    .small()
                    .w(px(56.))
                    .font_features(tabular_digits())
                    .accessibility_label(format!("Zoom to fit, {zoom}"))
                    .label(zoom)
                    .tooltip_with_action("Zoom to fit", &ZoomToFit, Some(EDITOR_CONTEXT))
                    .on_click(dispatch(ZoomToFit)),
            )
            .child(
                icon_button("zoom-in", IconName::Plus)
                    .tooltip_with_action("Zoom in", &ZoomIn, Some(EDITOR_CONTEXT))
                    .on_click(dispatch(ZoomIn)),
            )
            .child(separator());
        StatusBar::new()
            .flex_none()
            .h(STATUS_BAR_HEIGHT)
            .left(pixel_size(self.document.canvas()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .children(self.notice.clone().map(|notice| text!(notice))),
            )
            .when_some(selection, StatusBar::right)
            .right(image)
            .right(self.drag_source(cx))
    }

    /// Returns the control for a drag of the image to another app.
    ///
    /// No component of the library starts a drag of a file to another app.
    fn drag_source(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const NAME: &str = "Drag image";
        let editor = cx.weak_entity();
        let (color, hover) = (cx.theme().foreground, cx.theme().accent);
        div()
            .id("drag-image")
            .role(Role::Button)
            .aria_label(NAME)
            .aria_description("Drag the image to another app")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(26.))
            .px_2()
            .rounded(px(6.))
            .text_color(color)
            .cursor_grab()
            .hover(move |style| style.bg(hover))
            .child(Icon::new(IconName::Grip).small())
            .child(NAME)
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

/// Creates a button that shows only an icon. Its tooltip is also its name.
fn icon_button(id: &'static str, icon: IconName) -> Button {
    Button::new(id).ghost().small().icon(icon)
}

/// Creates the button that removes the selection.
///
/// The tooltip of a button shows the last key of a command, but the menu shows
/// the first one. The element around the button therefore has the tooltip.
fn delete_button() -> impl IntoElement {
    div()
        .id("delete-tooltip")
        .tooltip(|window, cx| {
            let key = Keystroke::parse(DELETE_KEY).ok().map(Kbd::new);
            Tooltip::new("Delete").key_binding(key).build(window, cx)
        })
        .child(
            icon_button("delete", IconName::Trash)
                .accessibility_label("Delete")
                .on_click(dispatch(Delete)),
        )
}

/// Creates a button that turns an option on or off.
fn switch_button(id: &'static str, name: &'static str, icon: IconName, is_on: bool) -> Button {
    icon_button(id, icon)
        .tooltip(name)
        .selected(is_on)
        .toggled(is_on)
}

fn separator() -> Separator {
    Separator::vertical().h(SEPARATOR_HEIGHT)
}

/// Creates a group of options. Exactly one option is selected.
fn choice(
    id: &'static str,
    name: &'static str,
    items: impl IntoIterator<Item = Toggle>,
) -> ToggleGroup {
    ToggleGroup::new(id)
        .accessibility_label(name)
        .single()
        .small()
        .gap_0p5()
        .children(items)
}

/// Creates an option of a [`choice`]. A selected option has the same background
/// as a selected button, because the color of the library is hardly visible.
fn option(name: &'static str, is_selected: bool, cx: &Context<Editor>) -> Toggle {
    let selection = cx.theme().secondary_active;
    Toggle::new(name)
        .checked(is_selected)
        .when(is_selected, |this| this.bg(selection))
}

/// Returns the handler for a [`choice`]. A click on any option applies its value,
/// also if the option is already `selected`.
fn select_with(
    selected: Option<usize>,
    cx: &Context<Editor>,
    select: impl Fn(&mut Editor, usize, &mut Window, &mut Context<Editor>) + 'static,
) -> impl Fn(&Vec<bool>, &mut Window, &mut App) + 'static {
    let editor = cx.weak_entity();
    move |checks, window, cx| {
        // The group turns the selected option off, so no other option is on.
        let changed = checks.iter().position(|is_checked| *is_checked);
        let Some(index) = changed.or(selected) else {
            return;
        };
        let focused = window.focused(cx);
        let _ = editor.update(cx, |editor, cx| select(editor, index, window, cx));
        // The keyboard stays on the selected option.
        if changed.is_none()
            && window.last_input_was_keyboard()
            && let Some(focused) = focused
        {
            focused.focus(window, cx);
        }
    }
}

/// Lets the arrow keys move between the options of a group.
trait Options: IntoElement + Sized {
    fn in_options(self) -> Div {
        div().flex().key_context(OPTIONS_CONTEXT).child(self)
    }
}

impl Options for ToggleGroup {}
impl Options for RadioGroup {}

/// Creates a group of swatches. The arrow keys select the next color.
///
/// The components of the library show no colors in a group of radio buttons, so
/// the app draws them. The base library supplies the keys and the roles.
fn options(id: &'static str, name: &'static str, swatches: Vec<Radio>) -> Div {
    let size = swatches.len();
    let swatches = swatches.into_iter().zip(1..);
    RadioGroup::new(id)
        .axis(Axis::Horizontal)
        .aria_label(name)
        .flex()
        .flex_none()
        .gap_1()
        .children(swatches.map(|(swatch, position)| swatch.set_position(position, size)))
        .in_options()
}

/// Creates a round button that shows a color.
fn swatch(
    name: &'static str,
    is_selected: bool,
    select: impl Fn(&mut Editor, &mut Window, &mut Context<Editor>) + 'static,
    cx: &Context<Editor>,
) -> Radio {
    let editor = cx.weak_entity();
    let theme = cx.theme();
    let ring: Hsla = if is_selected { guide() } else { theme.border };
    let focus_ring = theme.ring;
    let apply = Rc::new(
        move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
            let focused = window.focused(cx);
            let _ = editor.update(cx, |editor, cx| select(editor, window, cx));
            // The next arrow key must select the next color.
            if event.is_keyboard()
                && let Some(focused) = focused
            {
                focused.focus(window, cx);
            }
        },
    );
    let change = apply.clone();
    Radio::new(name)
        .accessibility_label(name)
        .checked(is_selected)
        .size(SWATCH_SIZE)
        .rounded_full()
        .border_1()
        .border_color(ring)
        .when(is_selected, |this| this.border_2())
        .focus_visible(move |style| style.border_2().border_color(focus_ring))
        .tooltip(move |window, cx| Tooltip::new(name).build(window, cx))
        .on_change(move |_, event, window, cx| change(event, window, cx))
        // The selected radio button reports no change, but a click still applies
        // the color.
        .when(is_selected, |this| {
            this.on_click(move |event, window, cx| apply(event, window, cx))
        })
}

/// Creates the text with the size of an area.
///
/// The place of the call identifies the text for VoiceOver, because a window can
/// show two sizes.
#[track_caller]
fn pixel_size(area: Rect) -> impl IntoElement + use<> {
    let id = ElementId::CodeLocation(*Location::caller());
    let text: SharedString = format!(
        "{} × {} px",
        area.size.width.round(),
        area.size.height.round()
    )
    .into();
    div()
        .flex_none()
        .font_features(tabular_digits())
        .child(Text::new(id, text))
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
