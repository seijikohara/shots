//! Stateless building blocks that several windows use.

use gpui_kit::{
    AnyView, App, ClickEvent, Div, ElementId, Hsla, MouseButton, Pixels, Role, SharedString,
    Stateful, Toggled, Window,
    assets::IconNamed as _,
    component::{ActiveTheme as _, Theme},
    div,
    prelude::*,
    px, relative, svg,
};

use crate::{
    actions::{CONTROLS_CONTEXT, CloseWindow, Minimize, WINDOW_CONTEXT, Zoom},
    assets::IconName,
    theme::shadow,
};

/// The version of the app. `script/bundle` passes the version of a published
/// build to the compiler.
pub const VERSION: &str = match option_env!("SHOTS_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// Identifies the build. `script/bundle` passes the value to the compiler.
pub const BUILD: Option<&str> = option_env!("SHOTS_BUILD");

/// The height of buttons.
pub const CONTROL_HEIGHT: Pixels = px(26.);
/// The size of the text in controls.
pub const TEXT_SIZE: Pixels = px(12.5);

/// Prevents a button from passing the Space key to the key bindings of the
/// window.
const BUTTON_CONTEXT: &str = "Button";

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Creates the root element of a window, with the commands and the text style
/// that every window has.
///
/// The commands work only if this element or an element inside it has the
/// keyboard focus. Each window adds its own handler of [`CloseWindow`], because
/// an element runs only its first handler of a command.
pub fn window_root(theme: &Theme) -> Div {
    div()
        .key_context(WINDOW_CONTEXT)
        .on_action(|_: &Minimize, window, _| window.minimize_window())
        .on_action(|_: &Zoom, window, _| window.zoom_window())
        .size_full()
        .bg(theme.background)
        .text_color(theme.foreground)
        .text_size(TEXT_SIZE)
        .line_height(relative(1.4))
}

/// Closes a window that has nothing to save.
pub fn close_window(_: &CloseWindow, window: &mut Window, _: &mut App) {
    window.remove_window();
}

/// Draws an icon in one color.
pub fn icon(icon: IconName, color: Hsla) -> impl IntoElement {
    svg()
        .path(icon.path())
        .size(px(16.))
        .flex_none()
        .text_color(color)
}

/// Creates the base of a control that reacts to clicks, Return, and Space.
///
/// Every control has a name for screen readers and a visible focus ring.
pub fn control(
    id: impl Into<ElementId>,
    role: Role,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let focus_ring = theme.ring;
    div()
        .id(id)
        .role(role)
        .aria_label(label)
        .key_context(BUTTON_CONTEXT)
        .tab_index(0)
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |style| style.border_color(focus_ring))
        // In the title bar, the event would also move the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A button with an icon, a text, or both.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    hint: Option<SharedString>,
    icon: Option<IconName>,
    shows_label: bool,
    toggled: Option<bool>,
    is_primary: bool,
    is_enabled: bool,
    size: Pixels,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
            icon: None,
            shows_label: true,
            toggled: None,
            is_primary: false,
            is_enabled: true,
            size: CONTROL_HEIGHT,
            on_click: None,
        }
    }

    /// Creates a button that shows only an icon. A tooltip shows the label.
    pub fn icon_only(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        icon: IconName,
    ) -> Self {
        Self {
            shows_label: false,
            ..Self::new(id, label).icon(icon)
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Adds a shortcut to the tooltip.
    pub fn hint(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.hint = Some(shortcut.into());
        self
    }

    /// Turns the button into an on/off control.
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        self
    }

    /// Marks the most important button of a window.
    pub fn primary(mut self) -> Self {
        self.is_primary = true;
        self
    }

    pub fn enabled(mut self, is_enabled: bool) -> Self {
        self.is_enabled = is_enabled;
        self
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let is_inverted = self.is_primary || self.toggled == Some(true);
        let color = if is_inverted {
            theme.background
        } else {
            theme.foreground
        };
        let (active, background, hover) = (theme.primary, theme.secondary, theme.accent);
        let hint = match (self.shows_label, self.hint) {
            (true, hint) => hint,
            (false, None) => Some(self.label.clone()),
            (false, Some(hint)) => Some(format!("{}  {hint}", self.label).into()),
        };
        control(self.id, Role::Button, self.label.clone(), theme)
            .when_some(self.toggled, |this, toggled| {
                this.aria_toggled(Toggled::from(toggled))
            })
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_1p5()
            .h(self.size)
            .min_w(self.size)
            .when(self.shows_label, |this| this.px_2p5())
            .rounded(px(6.))
            .text_color(color)
            .when(is_inverted, |this| this.bg(active))
            .when(!is_inverted && self.shows_label, |this| this.bg(background))
            .when(!is_inverted && self.is_enabled, |this| {
                this.hover(move |style| style.bg(hover))
            })
            .when(!self.is_enabled, |this| this.opacity(0.35))
            .when(self.is_enabled, |this| {
                this.active(|style| style.opacity(0.7))
                    .when_some(self.on_click, |this, handler| this.on_click(handler))
            })
            .when_some(self.icon, |this, name| this.child(icon(name, color)))
            .when(self.shows_label, |this| this.child(self.label))
            .when_some(hint, |this, hint| this.tooltip(tooltip(hint)))
    }
}

/// Creates a row of options. Exactly one option is selected.
pub fn radio_group<T: Copy + PartialEq + 'static>(
    label: &'static str,
    options: &[T],
    selected: T,
    option_label: fn(T) -> &'static str,
    theme: &Theme,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Stateful<Div> {
    let (selection, hover) = (theme.background, theme.accent);
    div()
        .id(label)
        .role(Role::RadioGroup)
        .aria_label(label)
        .flex()
        .flex_none()
        .p(px(2.))
        .rounded(px(7.))
        .bg(theme.secondary)
        .children(options.iter().map(|&option| {
            let is_selected = option == selected;
            let label = option_label(option);
            let on_select = on_select.clone();
            control(label, Role::RadioButton, label, theme)
                .aria_toggled(Toggled::from(is_selected))
                .flex()
                .items_center()
                .h(CONTROL_HEIGHT - px(4.))
                .px_2()
                .rounded(px(5.))
                .text_color(if is_selected {
                    theme.foreground
                } else {
                    theme.muted_foreground
                })
                .map(|this| {
                    if is_selected {
                        this.bg(selection)
                    } else {
                        this.hover(move |style| style.bg(hover))
                    }
                })
                .on_click(move |_, window, cx| on_select(option, window, cx))
                .child(label)
        }))
}

/// Creates a line between two groups of controls.
pub fn divider(theme: &Theme) -> Div {
    div().flex_none().w(px(1.)).h(px(18.)).bg(theme.border)
}

/// Returns the content for the `tooltip` method of an element, which shows
/// `text` next to the pointer.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}

/// A short explanation next to the pointer.
struct Tooltip(SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        floating(cx)
            .px_2()
            .py_1()
            .text_size(px(11.5))
            .child(self.0.clone())
    }
}

/// Creates a row for controls on a surface that moves the window or that has
/// keys of its own.
///
/// The controls of the library pass the press of the button to the surface below
/// them, and their Return key would reach the key bindings of the editor.
pub fn controls() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .key_context(CONTROLS_CONTEXT)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Creates a surface that appears above other content.
pub fn floating(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .rounded(px(7.))
        .shadow(vec![gpui_kit::BoxShadow {
            color: shadow(cx),
            offset: gpui_kit::point(px(0.), px(4.)),
            blur_radius: px(14.),
            spread_radius: px(0.),
            inset: false,
        }])
        .text_color(theme.foreground)
}
