//! The window that shows and changes a screenshot.

mod bars;
mod canvas;
mod input;

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{
    App, Bounds, Context, CursorStyle, FocusHandle, Focusable, Global, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathPromptOptions, Pixels, PromptButton, PromptLevel, Render,
    SharedString, Subscription, Task, Window, div, prelude::*, px,
};
use jiff::ZonedDateTime;
use shots_document::{
    Annotation, AnnotationId, Backdrop, Color, Composer, Document, Handle, Method, Order,
    Pixels as _, Point, Rect, Shape, State, Style, Tool, ToolOptions, point,
};
use shots_macos::{CoreTextShaper, find_private_areas, recognize_text};

use self::canvas::HANDLE_REACH;
use crate::{
    actions::{
        ActualSize, BringToFront, Cancel, CloseWindow, Confirm, Copy, CopyImage, CopyText, Delete,
        Duplicate, EDITOR_CONTEXT, Nudge, Paste, Pin, RedactPrivateText, Redo, Save, SaveAs,
        SaveEditable, SelectAll, SelectTool, SendToBack, TEXT_CONTEXT, Undo, WINDOW_CONTEXT,
        ZoomIn, ZoomOut, ZoomToFit,
    },
    output::{self, DOCUMENT_EXTENSION, DragFile, Job, OutputError},
    painter::{Painter, View},
    picture::{Picture, Thumbnail},
    settings::Settings,
    theme::{ActiveTheme as _, follow_appearance},
    ui::{components::window_root, pin, text_edit::TextEdit, toast},
};

/// The stroke widths that the user can select, in points of the display.
const WIDTHS: [f32; 4] = [2.5, 4., 6.5, 10.];
const DEFAULT_WIDTH: usize = 1;
/// The distances between the screenshot and the edge of the backdrop, in points
/// of the display.
const PADDINGS: [f32; 3] = [32., 64., 112.];
const DEFAULT_PADDING: usize = 1;
/// The radius of the round corners in a backdrop, in points of the display.
const CORNER_RADIUS: f32 = 10.;
/// A shape that is smaller comes from a click without a movement. The unit is
/// one point of the window.
const MIN_DRAG: f32 = 3.;
/// The distance between the pointer and a line that the pointer still reaches,
/// in points of the window.
const LINE_REACH: f32 = 5.;
/// The distance between an annotation and its copy, in points of the display.
const COPY_OFFSET: f32 = 12.;
/// How long the editor shows the result of a command.
const NOTICE_DURATION: Duration = Duration::from_secs(4);
/// The color of automatic redactions.
const PRIVATE_COLOR: Color = Color::rgb(0x11_14_18);

/// The annotations that the user copied in any editor.
#[derive(Default)]
struct CopiedAnnotations(Vec<Annotation>);

impl Global for CopiedAnnotations {}

/// The style of new annotations. All editors share it.
#[derive(Clone, Copy)]
struct LastStyle {
    tool: Tool,
    options: ToolOptions,
    color: Color,
    width: usize,
    filled: bool,
    outlined: bool,
}

impl Default for LastStyle {
    fn default() -> Self {
        Self {
            tool: Tool::Arrow,
            options: ToolOptions::default(),
            color: Color::PALETTE[0],
            width: DEFAULT_WIDTH,
            filled: false,
            outlined: true,
        }
    }
}

impl Global for LastStyle {}

/// What the pointer currently changes.
#[derive(Clone, Debug)]
enum Gesture {
    /// Creates an annotation.
    Draw { id: AnnotationId, start: Point },
    /// Moves the selection. The annotations have their original positions.
    Move {
        start: Point,
        originals: Vec<Arc<Annotation>>,
    },
    /// Changes the form of an annotation.
    Reshape {
        handle: Handle,
        original: Arc<Annotation>,
        bounds: Rect,
    },
    /// Selects all annotations in an area.
    Marquee { start: Point, current: Point },
    /// Selects a part of a text.
    SelectText,
    /// Draws a new crop.
    NewCrop { start: Point },
    /// Moves the crop.
    MoveCrop { start: Point, original: Rect },
    /// Moves an edge or a corner of the crop.
    ReshapeCrop { handle: Handle, original: Rect },
}

/// The view that shows and changes a screenshot.
pub struct Editor {
    focus: FocusHandle,
    document: Document,
    picture: Picture,
    thumbnail: Thumbnail,
    composer: Composer,
    painter: Painter,
    shaper: CoreTextShaper,
    selection: Vec<AnnotationId>,
    gesture: Option<Gesture>,
    /// The text that the user currently writes.
    text: Option<(AnnotationId, TextEdit)>,
    /// The visible area while the crop tool is active.
    crop: Option<Rect>,
    /// The number of points for each pixel, or `None` to show the whole image.
    zoom: Option<f32>,
    /// The distance between the center of the image and the center of the
    /// window.
    pan: gpui::Point<Pixels>,
    viewport: Bounds<Pixels>,
    cursor: CursorStyle,
    /// The file that `Save` replaces.
    file: Option<PathBuf>,
    name: SharedString,
    notice: Option<SharedString>,
    notice_timer: Task<()>,
    is_working: bool,
    drag_file: Option<DragFile>,
    _appearance: Subscription,
}

impl Editor {
    /// Creates an editor for a new screenshot, or for the content of `file`.
    pub fn new(
        picture: Picture,
        state: State,
        file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let editor = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            editor
                .update(cx, |editor, cx| editor.confirm_close(window, cx))
                .unwrap_or(true)
        });
        let name = file.as_ref().and_then(|file| file.file_name()).map_or_else(
            || output::file_name(&ZonedDateTime::now()),
            |name| name.to_string_lossy().into_owned(),
        );
        window.set_window_title(&name);
        // Only a document returns to the same file. An image would lose its
        // original pixels.
        let file = file.filter(|file| output::is_document(file));
        Self {
            focus,
            document: Document::with_state(picture.size(), state),
            picture,
            thumbnail: Thumbnail::default(),
            composer: Composer::new(),
            painter: Painter::default(),
            shaper: CoreTextShaper::new(),
            selection: Vec::new(),
            gesture: None,
            text: None,
            crop: None,
            zoom: None,
            pan: gpui::Point::default(),
            viewport: Bounds::default(),
            cursor: CursorStyle::Arrow,
            file,
            name: name.into(),
            notice: None,
            notice_timer: Task::ready(()),
            is_working: false,
            drag_file: None,
            _appearance: follow_appearance(window, cx),
        }
    }

    /// Returns the size of the image in points of the display.
    pub fn natural_size(picture: &Picture, state: &State) -> gpui::Size<Pixels> {
        let canvas = state.canvas(picture.size());
        let scale = picture.scale();
        gpui::size(
            px(canvas.size.width / scale),
            px(canvas.size.height / scale),
        )
    }

    /// Returns the annotations, the crop, and the backdrop.
    pub fn state(&self) -> &State {
        self.document.state()
    }

    fn last_style(cx: &App) -> LastStyle {
        cx.try_global::<LastStyle>().copied().unwrap_or_default()
    }

    fn tool(cx: &App) -> Tool {
        Self::last_style(cx).tool
    }

    /// Returns the style of a new annotation.
    fn new_style(&self, cx: &App) -> Style {
        let last = Self::last_style(cx);
        Style {
            color: last.color,
            width: WIDTHS[last.width] * self.picture.scale(),
            filled: last.filled,
            outlined: last.outlined,
        }
    }

    /// Changes the style of new annotations and of the selection.
    fn restyle(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change_last: impl FnOnce(&mut LastStyle),
        change_selected: impl FnMut(&mut Annotation),
    ) {
        let mut last = Self::last_style(cx);
        change_last(&mut last);
        cx.set_global(last);
        let selection = self.styled_annotations();
        self.document.update(&selection, change_selected);
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Returns the annotations that a new style applies to.
    fn styled_annotations(&self) -> Vec<AnnotationId> {
        match &self.text {
            Some((id, _)) => vec![*id],
            None => self.selection.clone(),
        }
    }

    fn job(&self, cx: &App) -> Job {
        Job {
            picture: self.picture.clone(),
            state: self.state().clone(),
            resolution: cx.global::<Settings>().resolution,
        }
    }

    /// Shows the result of a command for some seconds.
    fn show_notice(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice = Some(text.into());
        self.notice_timer = cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(NOTICE_DURATION).await;
            let _ = editor.update(cx, |editor, cx| {
                editor.notice = None;
                cx.notify();
            });
        });
        cx.notify();
    }

    fn show_error(&mut self, error: &dyn std::fmt::Display, cx: &mut Context<Self>) {
        log::error!("{error}");
        self.show_notice(format!("Error: {error}"), cx);
    }

    // Selection and shapes

    fn bounds_of(&self, annotation: &Annotation) -> Rect {
        shots_document::bounds(annotation, &self.shaper)
    }

    /// Returns the selected annotation if there is exactly one.
    fn single_selection(&self) -> Option<&Arc<Annotation>> {
        match self.selection.as_slice() {
            [id] => self.document.annotation(*id),
            _ => None,
        }
    }

    fn selected_annotations(&self) -> Vec<Arc<Annotation>> {
        self.selection
            .iter()
            .filter_map(|id| self.document.annotation(*id).cloned())
            .collect()
    }

    /// Removes annotations from the selection that do not exist any more.
    fn clean_selection(&mut self) {
        let document = &self.document;
        self.selection
            .retain(|id| document.annotation(*id).is_some());
    }

    fn handle_at(&self, position: gpui::Point<Pixels>, view: View) -> Option<Handle> {
        let annotation = self.single_selection()?;
        let bounds = self.bounds_of(annotation);
        nearest_handle(annotation.handles(bounds), position, view)
    }

    fn hit(&self, position: Point, view: View) -> Option<AnnotationId> {
        self.document
            .hit(position, LINE_REACH / view.zoom, &self.shaper)
    }

    // Pointer

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        let view = self.view(window);
        let position = view.to_image(event.position);
        if self.text.is_some() {
            self.click_in_text(event, position, window, cx);
            return;
        }
        let tool = Self::tool(cx);
        if tool == Tool::Crop {
            self.start_crop_gesture(event.position, view);
            cx.notify();
            return;
        }
        if let (Some(handle), Some(original)) = (
            self.handle_at(event.position, view),
            self.single_selection(),
        ) {
            let (original, bounds) = (original.clone(), self.bounds_of(original));
            self.document.begin();
            self.gesture = Some(Gesture::Reshape {
                handle,
                original,
                bounds,
            });
            return;
        }
        let hit = self.hit(position, view);
        let hit_text = hit.filter(|id| {
            self.document
                .annotation(*id)
                .is_some_and(|annotation| matches!(annotation.shape, Shape::Text { .. }))
        });
        if let Some(id) = hit_text
            && (tool == Tool::Text || event.click_count == 2)
        {
            self.start_text(id, window, cx);
            return;
        }
        let selects = matches!(tool, Tool::Select | Tool::Backdrop) || event.modifiers.platform;
        match hit {
            // A drawing tool moves only the selected shape, so the user can
            // draw on top of the others.
            Some(id) if selects || self.selection.contains(&id) => {
                self.select(id, event.modifiers.shift);
                self.document.begin();
                self.gesture = Some(Gesture::Move {
                    start: position,
                    originals: self.selected_annotations(),
                });
            }
            _ if selects => {
                if !event.modifiers.shift {
                    self.selection.clear();
                }
                self.gesture = Some(Gesture::Marquee {
                    start: position,
                    current: position,
                });
            }
            _ => self.start_shape(tool, position, window, cx),
        }
        cx.notify();
    }

    fn select(&mut self, id: AnnotationId, extends: bool) {
        let is_selected = self.selection.contains(&id);
        match (is_selected, extends) {
            (true, true) => self.selection.retain(|selected| *selected != id),
            (false, true) => self.selection.push(id),
            (false, false) => self.selection = vec![id],
            (true, false) => {}
        }
    }

    fn start_shape(
        &mut self,
        tool: Tool,
        position: Point,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = Self::last_style(cx).options;
        let number = self.document.next_number();
        let Some(mut shape) = tool.shape_at(position, options, number) else {
            return;
        };
        let style = self.new_style(cx);
        if let Shape::Text { origin, .. } = &mut shape {
            // The pointer has the form of a line, so its middle is the middle of
            // the first line of the text.
            let size = shots_document::TextShaper::shape(&self.shaper, "", style.font_size()).size;
            origin.y -= size.height / 2.;
        }
        self.selection.clear();
        self.document.begin();
        let id = self.document.add(shape, style);
        if tool == Tool::Text {
            self.start_text(id, window, cx);
        } else {
            self.gesture = Some(Gesture::Draw {
                id,
                start: position,
            });
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view(window);
        if self.gesture.is_some() && !event.dragging() {
            // The window did not receive the release of the button.
            self.finish_gesture(view, cx);
        }
        let position = view.to_image(event.position);
        let is_constrained = event.modifiers.shift;
        let Some(gesture) = self.gesture.clone() else {
            self.update_cursor(event.position, view, cx);
            return;
        };
        match gesture {
            Gesture::Draw { id, start } => {
                if let Some(annotation) = self.document.annotation(id) {
                    let mut annotation = Annotation::clone(annotation);
                    annotation.shape.drag(start, position, is_constrained);
                    self.document.replace(annotation);
                }
            }
            Gesture::Move { start, originals } => {
                let offset = position - start;
                let offset = match (is_constrained, offset.x.abs() > offset.y.abs()) {
                    (true, true) => point(offset.x, 0.),
                    (true, false) => point(0., offset.y),
                    (false, _) => offset,
                };
                for original in originals {
                    self.document.replace(original.translated(offset));
                }
            }
            Gesture::Reshape {
                handle,
                original,
                bounds,
            } => {
                let changed = original.with_handle_at(handle, position, is_constrained, bounds);
                self.document.replace(changed);
            }
            Gesture::Marquee { start, .. } => {
                self.gesture = Some(Gesture::Marquee {
                    start,
                    current: position,
                });
            }
            Gesture::SelectText => self.extend_text_selection(position),
            Gesture::NewCrop { start } => {
                let area = Tool::Spotlight
                    .shape_at(start, ToolOptions::default(), 0)
                    .map(|mut shape| {
                        shape.drag(start, position, is_constrained);
                        shape
                    });
                if let Some(Shape::Spotlight { area }) = area {
                    self.set_crop_draft(area);
                }
            }
            Gesture::MoveCrop { start, original } => {
                let moved = original.translated(position - start);
                self.crop = Some(moved.fitted(self.picture.area()).rounded());
            }
            Gesture::ReshapeCrop { handle, original } => {
                self.set_crop_draft(handle.resize(original, position, is_constrained));
            }
        }
        cx.notify();
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.view(window);
        self.finish_gesture(view, cx);
    }

    fn finish_gesture(&mut self, view: View, cx: &mut Context<Self>) {
        let Some(gesture) = self.gesture.take() else {
            return;
        };
        match gesture {
            Gesture::Draw { id, .. } => {
                let shape = self.document.annotation(id).map(|new| new.shape.clone());
                let is_accidental = shape
                    .as_ref()
                    .is_none_or(|shape| shape.is_negligible(MIN_DRAG / view.zoom));
                if is_accidental {
                    self.document.cancel();
                } else {
                    self.document.commit();
                    // The next line can start on the last one.
                    let is_freehand =
                        matches!(shape, Some(Shape::Pen { .. } | Shape::Highlighter { .. }));
                    if !is_freehand {
                        self.selection = vec![id];
                    }
                }
            }
            Gesture::Move { .. } | Gesture::Reshape { .. } => self.document.commit(),
            Gesture::Marquee { start, current } => {
                let area = Rect::from_corners(start, current);
                let found: Vec<AnnotationId> = self
                    .document
                    .state()
                    .annotations
                    .iter()
                    .filter(|annotation| self.bounds_of(annotation).intersects(area))
                    .map(|annotation| annotation.id)
                    .filter(|id| !self.selection.contains(id))
                    .collect();
                self.selection.extend(found);
            }
            Gesture::NewCrop { .. } => {
                let is_accidental = self
                    .crop
                    .is_none_or(|crop| crop.size.width < 1. || crop.size.height < 1.);
                if is_accidental {
                    self.crop = Some(self.document.visible_area());
                }
            }
            Gesture::SelectText | Gesture::MoveCrop { .. } | Gesture::ReshapeCrop { .. } => {}
        }
        cx.notify();
    }

    fn update_cursor(&mut self, position: gpui::Point<Pixels>, view: View, cx: &mut Context<Self>) {
        let cursor = self.cursor_at(position, view, Self::tool(cx));
        if cursor != self.cursor {
            self.cursor = cursor;
            cx.notify();
        }
    }

    fn cursor_at(&self, position: gpui::Point<Pixels>, view: View, tool: Tool) -> CursorStyle {
        let image_position = view.to_image(position);
        if let Some((id, _)) = &self.text {
            let is_in_text = self
                .document
                .annotation(*id)
                .is_some_and(|text| self.bounds_of(text).contains(image_position));
            return if is_in_text {
                CursorStyle::IBeam
            } else {
                CursorStyle::Arrow
            };
        }
        if let (Tool::Crop, Some(crop)) = (tool, self.crop) {
            return match self.crop_handle_at(position, view) {
                Some(handle) => resize_cursor(handle),
                None if self.can_move_crop() && crop.contains(image_position) => {
                    CursorStyle::OpenHand
                }
                None => CursorStyle::Crosshair,
            };
        }
        if let Some(handle) = self.handle_at(position, view) {
            return resize_cursor(handle);
        }
        let hit = self.hit(image_position, view);
        match tool {
            _ if hit.is_some_and(|id| self.selection.contains(&id)) => CursorStyle::OpenHand,
            Tool::Select | Tool::Backdrop => match hit {
                Some(_) => CursorStyle::PointingHand,
                None => CursorStyle::Arrow,
            },
            Tool::Text => CursorStyle::IBeam,
            _ => CursorStyle::Crosshair,
        }
    }

    // Crop

    fn can_move_crop(&self) -> bool {
        self.crop.is_some_and(|crop| crop != self.picture.area())
    }

    fn crop_handle_at(&self, position: gpui::Point<Pixels>, view: View) -> Option<Handle> {
        let crop = self.crop?;
        let handles = Handle::BOX.map(|handle| (handle, handle.position(crop)));
        nearest_handle(handles, position, view)
    }

    fn start_crop_gesture(&mut self, position: gpui::Point<Pixels>, view: View) {
        let start = view.to_image(position);
        let original = self.crop.unwrap_or_else(|| self.document.visible_area());
        self.gesture = Some(match self.crop_handle_at(position, view) {
            Some(handle) => Gesture::ReshapeCrop { handle, original },
            None if self.can_move_crop() && original.contains(start) => {
                Gesture::MoveCrop { start, original }
            }
            None => Gesture::NewCrop { start },
        });
    }

    fn set_crop_draft(&mut self, area: Rect) {
        self.crop = Some(area.intersection(self.picture.area()).rounded());
    }

    fn reset_crop(&mut self, cx: &mut Context<Self>) {
        self.crop = Some(self.picture.area());
        cx.notify();
    }

    fn apply_crop(&mut self, cx: &mut Context<Self>) {
        if let Some(crop) = self.crop.take() {
            self.document.set_crop(Some(crop));
        }
        self.leave_crop(cx);
    }

    /// Returns to the select tool. The image has a new size, so the window
    /// shows all of it.
    fn leave_crop(&mut self, cx: &mut Context<Self>) {
        self.crop = None;
        self.set_tool(Tool::Select, cx);
        self.zoom_to_fit(cx);
    }

    // Commands

    fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        let mut last = Self::last_style(cx);
        let was_cropping = last.tool == Tool::Crop && self.crop.is_some();
        last.tool = tool;
        cx.set_global(last);
        if tool == Tool::Crop {
            self.selection.clear();
            self.crop = Some(self.document.visible_area());
            self.zoom_to_fit(cx);
        } else if was_cropping {
            self.crop = None;
            self.zoom_to_fit(cx);
        }
        cx.notify();
    }

    fn select_tool(&mut self, action: &SelectTool, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_text(cx);
        self.set_tool(action.0, cx);
        self.focus.focus(window, cx);
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.finish_text(cx);
        self.document.undo();
        self.after_history(cx);
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.finish_text(cx);
        self.document.redo();
        self.after_history(cx);
    }

    fn after_history(&mut self, cx: &mut Context<Self>) {
        self.clean_selection();
        if self.crop.is_some() {
            self.crop = Some(self.document.visible_area());
        }
        cx.notify();
    }

    /// Copies the selected annotations. With a drawing tool, the last shape is
    /// always selected, so the command copies the image.
    fn copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if Self::tool(cx) != Tool::Select || self.selection.is_empty() {
            self.copy_image(&CopyImage, window, cx);
            return;
        }
        let copied: Vec<Annotation> = self
            .selected_annotations()
            .iter()
            .map(|annotation| Annotation::clone(annotation))
            .collect();
        let count = count(copied.len(), "annotation");
        cx.set_global(CopiedAnnotations(copied));
        self.show_notice(format!("Copied {count}"), cx);
    }

    fn copy_image(&mut self, _: &CopyImage, _: &mut Window, cx: &mut Context<Self>) {
        self.finish_text(cx);
        let job = self.job(cx);
        let state = job.state.clone();
        let result = output::copy(job, cx);
        cx.spawn(async move |editor, cx| {
            let result = result.await;
            let _ = editor.update(cx, |editor, cx| match result {
                Ok(()) => {
                    editor.document.mark_saved(state);
                    editor.show_notice("Copied the image", cx);
                }
                Err(error) => editor.show_error(&error, cx),
            });
        })
        .detach();
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let offset = COPY_OFFSET * self.picture.scale();
        let annotations = cx
            .try_global::<CopiedAnnotations>()
            .map(|copied| {
                copied
                    .0
                    .iter()
                    .map(|annotation| annotation.translated(point(offset, offset)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if annotations.is_empty() {
            self.show_notice("The clipboard contains no annotations", cx);
            return;
        }
        // The next copy has a distance to this one.
        cx.set_global(CopiedAnnotations(annotations.clone()));
        self.selection = self.document.insert(annotations);
        self.set_tool(Tool::Select, cx);
    }

    fn duplicate(&mut self, _: &Duplicate, _: &mut Window, cx: &mut Context<Self>) {
        let offset = COPY_OFFSET * self.picture.scale();
        let selection = std::mem::take(&mut self.selection);
        self.selection = self.document.duplicate(&selection, point(offset, offset));
        cx.notify();
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        let selection = std::mem::take(&mut self.selection);
        self.document.remove(&selection);
        cx.notify();
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        let annotations = &self.document.state().annotations;
        self.selection = annotations.iter().map(|annotation| annotation.id).collect();
        self.set_tool(Tool::Select, cx);
    }

    fn reorder(&mut self, order: Order, cx: &mut Context<Self>) {
        let selection = self.selection.clone();
        self.document.reorder(&selection, order);
        cx.notify();
    }

    fn nudge(&mut self, action: &Nudge, _: &mut Window, cx: &mut Context<Self>) {
        let offset = point(action.x.into(), action.y.into());
        let selection = self.selection.clone();
        self.document.update(&selection, |annotation| {
            *annotation = annotation.translated(offset)
        });
        cx.notify();
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if self.crop.is_some() {
            self.apply_crop(cx);
        } else {
            self.finish_text(cx);
        }
    }

    /// Ends the current action. Each call ends only one.
    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.gesture.take().is_some() {
            self.document.cancel();
            self.clean_selection();
        } else if self.text.is_some() {
            self.finish_text(cx);
        } else if self.crop.is_some() {
            self.leave_crop(cx);
        } else if !self.selection.is_empty() {
            self.selection.clear();
        } else {
            self.set_tool(Tool::Select, cx);
        }
        cx.notify();
    }

    fn set_backdrop(
        &mut self,
        change: impl FnOnce(Option<Backdrop>) -> Option<Backdrop>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.document
            .edit(|state| state.backdrop = change(state.backdrop));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Returns the backdrop that a click on a color creates.
    fn default_backdrop(&self) -> Backdrop {
        let scale = self.picture.scale();
        Backdrop {
            fill: shots_document::Fill::PRESETS[0],
            padding: PADDINGS[DEFAULT_PADDING] * scale,
            corner_radius: CORNER_RADIUS * scale,
            shadow: true,
        }
    }

    // Files

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        let file = self.file.clone().unwrap_or_else(|| {
            let settings = cx.global::<Settings>();
            let name = output::file_name(&ZonedDateTime::now());
            output::unused_path(&settings.save_folder(), &name, settings.format.extension())
        });
        self.save_to(file, cx).detach();
    }

    fn save_as(&mut self, _: &SaveAs, _: &mut Window, cx: &mut Context<Self>) {
        let extension = cx.global::<Settings>().format.extension();
        self.save_with_dialog(extension, cx);
    }

    fn save_editable(&mut self, _: &SaveEditable, _: &mut Window, cx: &mut Context<Self>) {
        self.save_with_dialog(DOCUMENT_EXTENSION, cx);
    }

    fn save_with_dialog(&mut self, extension: &str, cx: &mut Context<Self>) {
        let folder = cx.global::<Settings>().save_folder();
        let name = format!("{}.{extension}", self.base_name());
        let answer = cx.prompt_for_new_path(&folder, Some(&name));
        let extension = extension.to_owned();
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(mut file))) = answer.await else {
                return;
            };
            if file.extension().is_none() {
                file.set_extension(extension);
            }
            if let Ok(saving) = editor.update(cx, |editor, cx| editor.save_to(file, cx)) {
                saving.await;
            }
        })
        .detach();
    }

    /// Returns the name of the document without an extension.
    fn base_name(&self) -> String {
        let name = self.name.to_string();
        match name.rsplit_once('.') {
            // The time in the name of a new screenshot contains periods.
            Some((base, extension)) if !extension.bytes().all(|byte| byte.is_ascii_digit()) => {
                base.to_owned()
            }
            _ => name,
        }
    }

    /// Writes the file and returns whether it was successful.
    fn save_to(&mut self, file: PathBuf, cx: &mut Context<Self>) -> Task<bool> {
        self.finish_text(cx);
        let job = self.job(cx);
        let state = job.state.clone();
        let target = file.clone();
        let result = cx.background_spawn(async move { job.save(&target) });
        cx.spawn(async move |editor, cx| {
            let result = result.await;
            let is_saved = result.is_ok();
            let _ = editor.update(cx, |editor, cx| editor.after_save(file, state, result, cx));
            is_saved
        })
    }

    fn after_save(
        &mut self,
        file: PathBuf,
        state: State,
        result: Result<(), OutputError>,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = result {
            self.show_error(&error, cx);
            return;
        }
        self.document.mark_saved(state);
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let notice = if output::is_document(&file) {
            format!("Saved {name}. The file contains the original image without redactions")
        } else {
            format!("Saved {name}")
        };
        self.show_notice(notice, cx);
        self.name = name.into_owned().into();
        self.file = Some(file);
    }

    /// Asks what to do with unsaved annotations. Returns whether the window can
    /// close immediately.
    fn confirm_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.finish_text(cx);
        if !self.document.is_modified() {
            return true;
        }
        const SAVE: usize = 0;
        const DISCARD: usize = 1;
        let answers = [
            PromptButton::ok("Save"),
            PromptButton::new("Discard"),
            PromptButton::cancel("Cancel"),
        ];
        let answer = window.prompt(
            PromptLevel::Warning,
            "Save the annotated screenshot?",
            Some("The annotations are lost if you discard them."),
            &answers,
            cx,
        );
        cx.spawn_in(window, async move |editor, cx| {
            let can_close = match answer.await {
                Ok(SAVE) => {
                    let saving = editor.update(cx, |editor, cx| {
                        let file = editor.file.clone().unwrap_or_else(|| {
                            let settings = cx.global::<Settings>();
                            output::unused_path(
                                &settings.save_folder(),
                                &editor.base_name(),
                                settings.format.extension(),
                            )
                        });
                        editor.save_to(file, cx)
                    });
                    match saving {
                        Ok(saving) => saving.await,
                        Err(_) => false,
                    }
                }
                Ok(DISCARD) => true,
                _ => false,
            };
            if can_close {
                let _ = cx.update(|window, _| window.remove_window());
            }
        })
        .detach();
        false
    }

    fn close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_close(window, cx) {
            window.remove_window();
        }
    }

    fn pin(&mut self, _: &Pin, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_text(cx);
        let job = self.job(cx);
        let display = window.display(cx).map(|display| display.id());
        let image = cx.background_spawn(async move { pin::render_pin(&job) });
        cx.spawn(async move |editor, cx| {
            let result = image.await;
            let _ = editor.update(cx, |editor, cx| match result {
                // The annotations stay unsaved, because the image disappears
                // with the small window.
                Ok(picture) => pin::open(picture, display, cx),
                Err(error) => editor.show_error(&error, cx),
            });
        })
        .detach();
    }

    // Text recognition

    fn redact_private_text(
        &mut self,
        _: &RedactPrivateText,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(image) = self.start_recognition("Looking for private text…", cx) else {
            return;
        };
        let areas = cx.background_spawn(async move { find_private_areas(image) });
        cx.spawn(async move |editor, cx| {
            let areas = areas.await;
            let _ = editor.update(cx, |editor, cx| {
                editor.is_working = false;
                match areas {
                    Ok(areas) => editor.add_redactions(areas.into_iter().map(|(area, _)| area), cx),
                    Err(error) => editor.show_error(&error, cx),
                }
            });
        })
        .detach();
    }

    fn add_redactions(&mut self, areas: impl Iterator<Item = Rect>, cx: &mut Context<Self>) {
        // Only an opaque cover removes all information.
        let method = Method::Cover;
        let style = Style {
            color: PRIVATE_COLOR,
            ..self.new_style(cx)
        };
        self.document.begin();
        let new: Vec<AnnotationId> = areas
            .map(|area| self.document.add(Shape::Redaction { area, method }, style))
            .collect();
        self.document.commit();
        if new.is_empty() {
            self.show_notice("Found no private text", cx);
            return;
        }
        let count = count(new.len(), "item");
        self.selection = new;
        self.set_tool(Tool::Select, cx);
        self.show_notice(format!("Redacted {count}. Check the rest of the image"), cx);
    }

    fn copy_text(&mut self, _: &CopyText, _: &mut Window, cx: &mut Context<Self>) {
        let Some(image) = self.start_recognition("Reading the text…", cx) else {
            return;
        };
        let lines = cx.background_spawn(async move { recognize_text(image) });
        cx.spawn(async move |editor, cx| {
            let lines = lines.await;
            let _ = editor.update(cx, |editor, cx| {
                editor.is_working = false;
                match lines {
                    Ok(lines) => {
                        let message = toast::copy_lines(&lines, cx);
                        editor.show_notice(message, cx);
                    }
                    Err(error) => editor.show_error(&error, cx),
                }
            });
        })
        .detach();
    }

    /// Returns the visible part of the image, or `None` if a recognition is
    /// still running.
    fn start_recognition(
        &mut self,
        notice: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Arc<shots_document::Bitmap>> {
        if self.is_working {
            return None;
        }
        self.is_working = true;
        self.notice = Some(notice.into());
        self.notice_timer = Task::ready(());
        cx.notify();
        Some(Arc::new(self.picture.cropped(self.picture.area())))
    }

    /// Opens files that the user drops on the window.
    fn open_dropped(
        &mut self,
        files: &gpui::ExternalPaths,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for file in files.paths() {
            crate::open_file(file.clone(), cx);
        }
    }

    /// Asks for a file and opens it.
    pub fn open_with_dialog(cx: &mut App) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |cx| {
            if let Ok(Ok(Some(files))) = answer.await {
                cx.update(|cx| {
                    for file in files {
                        crate::open_file(file, cx);
                    }
                });
            }
        })
        .detach();
    }
}

/// Returns the handle that the pointer reaches.
fn nearest_handle(
    handles: impl IntoIterator<Item = (Handle, Point)>,
    position: gpui::Point<Pixels>,
    view: View,
) -> Option<Handle> {
    handles
        .into_iter()
        .map(|(handle, center)| {
            let offset = view.to_window(center) - position;
            (handle, offset.x.as_f32().hypot(offset.y.as_f32()))
        })
        .filter(|(_, distance)| *distance <= HANDLE_REACH)
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(handle, _)| handle)
}

fn resize_cursor(handle: Handle) -> CursorStyle {
    match handle {
        Handle::Start | Handle::End | Handle::Bend => CursorStyle::PointingHand,
        Handle::TopLeft | Handle::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        Handle::TopRight | Handle::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
        Handle::Top | Handle::Bottom => CursorStyle::ResizeUpDown,
        Handle::Left | Handle::Right => CursorStyle::ResizeLeftRight,
    }
}

/// Returns a number with a noun, for example `1 item` or `3 items`.
pub fn count(number: usize, noun: &str) -> String {
    let ending = if number == 1 { "" } else { "s" };
    format!("{number} {noun}{ending}")
}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_window_edited(self.document.is_modified());
        let context = if self.text.is_some() {
            format!("{WINDOW_CONTEXT} {EDITOR_CONTEXT} {TEXT_CONTEXT}")
        } else {
            format!("{WINDOW_CONTEXT} {EDITOR_CONTEXT}")
        };
        let theme = cx.theme().clone();
        window_root(&theme)
            .key_context(context.as_str())
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .on_action(cx.listener(Self::select_tool))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::copy_image))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::duplicate))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(|this, _: &BringToFront, _, cx| this.reorder(Order::Front, cx)))
            .on_action(cx.listener(|this, _: &SendToBack, _, cx| this.reorder(Order::Back, cx)))
            .on_action(cx.listener(Self::nudge))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::save_as))
            .on_action(cx.listener(Self::save_editable))
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::pin))
            .on_action(cx.listener(Self::redact_private_text))
            .on_action(cx.listener(Self::copy_text))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| this.zoom_in(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| this.zoom_out(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomToFit, _, cx| this.zoom_to_fit(cx)))
            .on_action(cx.listener(|this, _: &ActualSize, _, cx| this.show_actual_size(cx)))
            .map(|root| self.with_text_actions(root, cx))
            .child(self.title_bar(&theme, window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.tool_rail(&theme, cx))
                    .child(
                        div()
                            .id("canvas")
                            .role(gpui::Role::Canvas)
                            .aria_label("Screenshot")
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .bg(theme.desk)
                            .cursor(self.cursor)
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                            .on_mouse_move(cx.listener(Self::on_mouse_move))
                            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
                            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
                            .on_scroll(cx.listener(Self::on_scroll))
                            .on_pinch(cx.listener(Self::on_pinch))
                            .on_drop(cx.listener(Self::open_dropped))
                            .child(self.canvas(cx)),
                    ),
            )
            .child(self.status_bar(&theme, window, cx))
    }
}
