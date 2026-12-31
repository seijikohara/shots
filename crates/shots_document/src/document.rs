//! The annotations of a screenshot and the history of their changes.

use std::{collections::HashMap, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{
    annotation::{Annotation, AnnotationId, Shape, Style},
    backdrop::Backdrop,
    bitmap::{BYTES_PER_PIXEL, Bitmap, Pixels},
    color::Color,
    geometry::{Point, Rect, Size},
    redaction::{Method, blur, pixelate},
    scene::{self, Item},
    text::TextShaper,
};

/// The smallest square of a pixelated area in pixels. Smaller squares do not
/// hide text.
const MIN_BLOCK: f32 = 8.;
/// The side of a square with the stroke width 1.
const BLOCK_SHARE: f32 = 2.5;

/// Everything that the user can change.
///
/// A copy is cheap, because the copies share the annotations.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// The annotations. A later one covers an earlier one.
    pub annotations: Vec<Arc<Annotation>>,
    /// The visible part of the image, or `None` for the whole image.
    pub crop: Option<Rect>,
    /// The area around the image.
    pub backdrop: Option<Backdrop>,
}

/// A change of the drawing order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Above all other annotations.
    Front,
    /// Below all other annotations.
    Back,
}

/// The annotations of a screenshot with an unlimited history.
#[derive(Debug)]
pub struct Document {
    size: Size,
    state: State,
    undo: Vec<State>,
    redo: Vec<State>,
    /// The state before the current [transaction](Self::begin).
    checkpoint: Option<State>,
    /// The state in the file, or `None` if only the app has the image.
    saved: Option<State>,
    next_id: u64,
}

impl Document {
    /// Creates a document without annotations for an image with the given size
    /// in pixels.
    pub fn new(size: Size) -> Self {
        Self::with_state(size, State::default())
    }

    /// Creates a document from the content of a file. The annotations get new
    /// identifiers.
    pub fn with_state(size: Size, mut state: State) -> Self {
        for (annotation, id) in state.annotations.iter_mut().zip(1..) {
            Arc::make_mut(annotation).id = AnnotationId(id);
        }
        state.crop = state.crop.and_then(|crop| valid_crop(size, crop));
        Self {
            size,
            next_id: state.annotations.len() as u64 + 1,
            saved: Some(state.clone()),
            state,
            undo: Vec::new(),
            redo: Vec::new(),
            checkpoint: None,
        }
    }

    /// Returns the size of the image in pixels.
    pub const fn size(&self) -> Size {
        self.size
    }

    /// Returns the current annotations and settings.
    pub const fn state(&self) -> &State {
        &self.state
    }

    /// Returns the visible part of the image.
    pub fn visible_area(&self) -> Rect {
        self.state.visible_area(self.size)
    }

    /// Returns the visible part with the backdrop around it.
    pub fn canvas(&self) -> Rect {
        self.state.canvas(self.size)
    }

    /// Returns an annotation.
    pub fn annotation(&self, id: AnnotationId) -> Option<&Arc<Annotation>> {
        self.state
            .annotations
            .iter()
            .find(|annotation| annotation.id == id)
    }

    /// Returns the value for the next number.
    pub fn next_number(&self) -> u32 {
        self.state
            .annotations
            .iter()
            .filter_map(|annotation| match annotation.shape {
                Shape::Number { value, .. } => Some(value),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// Returns the topmost annotation at `position`.
    pub fn hit(
        &self,
        position: Point,
        tolerance: f32,
        shaper: &dyn TextShaper,
    ) -> Option<AnnotationId> {
        let is_hit = |annotation: &Annotation| match &annotation.shape {
            Shape::Redaction { area, .. } => area.expanded(tolerance).contains(position),
            // The inside belongs to the annotations below.
            Shape::Spotlight { area } => {
                area.expanded(tolerance).contains(position)
                    && !area.expanded(-tolerance).contains(position)
            }
            Shape::Text { .. } => scene::bounds(annotation, shaper)
                .expanded(tolerance)
                .contains(position),
            _ => scene::draw(annotation, shaper)
                .iter()
                .any(|item| item.is_hit(position, tolerance)),
        };
        // Redactions and spotlights are always below the other annotations.
        self.state
            .annotations
            .iter()
            .rev()
            .filter(|annotation| is_hit(annotation))
            .min_by_key(|annotation| match annotation.shape {
                Shape::Spotlight { .. } => 1,
                Shape::Redaction { .. } => 2,
                _ => 0,
            })
            .map(|annotation| annotation.id)
    }

    /// Changes the state. The change becomes a step of the history, except in a
    /// [transaction](Self::begin).
    pub fn edit(&mut self, change: impl FnOnce(&mut State)) {
        let before = self.state.clone();
        change(&mut self.state);
        if self.checkpoint.is_none() {
            self.push_undo(before);
        }
    }

    /// Adds a step unless nothing changed. Returns whether there is a new step.
    fn push_undo(&mut self, before: State) -> bool {
        let is_changed = before != self.state;
        if is_changed {
            self.undo.push(before);
            self.redo.clear();
        }
        is_changed
    }

    /// Starts a transaction. All changes until [`commit`](Self::commit) become
    /// one step of the history. Movements with the pointer need this.
    pub fn begin(&mut self) {
        if self.checkpoint.is_none() {
            self.checkpoint = Some(self.state.clone());
        }
    }

    /// Ends a transaction. Returns whether it became a step of the history.
    pub fn commit(&mut self) -> bool {
        self.checkpoint
            .take()
            .is_some_and(|before| self.push_undo(before))
    }

    /// Ends a transaction and restores the state from its start.
    pub fn cancel(&mut self) {
        if let Some(before) = self.checkpoint.take() {
            self.state = before;
        }
    }

    /// Reverses the last step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        self.commit();
        let Some(state) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.state, state));
        true
    }

    /// Repeats the last reversed step. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        self.commit();
        let Some(state) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.state, state));
        true
    }

    /// Returns whether [`undo`](Self::undo) has an effect.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Returns whether [`redo`](Self::redo) has an effect.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Returns whether the state is different from the last saved state.
    pub fn is_modified(&self) -> bool {
        self.saved.as_ref() != Some(&self.state)
    }

    /// Returns whether another place than the app has the image.
    pub const fn is_saved(&self) -> bool {
        self.saved.is_some()
    }

    /// Remembers that the file contains the given state.
    pub fn mark_saved(&mut self, state: State) {
        self.saved = Some(state);
    }

    /// Remembers that only the app has the image. The document is then modified
    /// even without an annotation.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    /// Adds an annotation above the others and returns its identifier.
    pub fn add(&mut self, shape: Shape, style: Style) -> AnnotationId {
        let id = self.new_id();
        let annotation = Arc::new(Annotation { id, shape, style });
        self.edit(|state| state.annotations.push(annotation));
        id
    }

    const fn new_id(&mut self) -> AnnotationId {
        let id = AnnotationId(self.next_id);
        self.next_id += 1;
        id
    }

    /// Replaces the annotation with the same identifier.
    pub fn replace(&mut self, annotation: Annotation) {
        self.edit(|state| {
            let id = annotation.id;
            if let Some(slot) = state.annotations.iter_mut().find(|slot| slot.id == id) {
                *slot = Arc::new(annotation);
            }
        });
    }

    /// Changes several annotations in one step.
    pub fn update(&mut self, ids: &[AnnotationId], mut change: impl FnMut(&mut Annotation)) {
        self.edit(|state| {
            for annotation in &mut state.annotations {
                if ids.contains(&annotation.id) {
                    change(Arc::make_mut(annotation));
                }
            }
        });
    }

    /// Removes annotations.
    pub fn remove(&mut self, ids: &[AnnotationId]) {
        self.edit(|state| {
            state
                .annotations
                .retain(|annotation| !ids.contains(&annotation.id));
        });
    }

    /// Adds copies of annotations at a distance to the originals. Returns the
    /// identifiers of the copies.
    pub fn duplicate(&mut self, ids: &[AnnotationId], offset: Point) -> Vec<AnnotationId> {
        let copies: Vec<Annotation> = self
            .state
            .annotations
            .iter()
            .filter(|annotation| ids.contains(&annotation.id))
            .map(|annotation| annotation.translated(offset))
            .collect();
        self.insert(copies)
    }

    /// Adds annotations with new identifiers and returns the identifiers.
    pub fn insert(&mut self, mut annotations: Vec<Annotation>) -> Vec<AnnotationId> {
        for annotation in &mut annotations {
            annotation.id = self.new_id();
        }
        let ids = annotations.iter().map(|annotation| annotation.id).collect();
        self.edit(|state| {
            state
                .annotations
                .extend(annotations.into_iter().map(Arc::new));
        });
        ids
    }

    /// Adds annotations as their own step of the history. A transaction
    /// continues, and its end or its reversal does not affect the annotations.
    pub fn add_separately(&mut self, shapes: Vec<Shape>, style: Style) {
        let new: Vec<Arc<Annotation>> = shapes
            .into_iter()
            .map(|shape| {
                let id = self.new_id();
                Arc::new(Annotation { id, shape, style })
            })
            .collect();
        let Some(mut checkpoint) = self.checkpoint.take() else {
            self.edit(|state| state.annotations.extend(new));
            return;
        };
        if !new.is_empty() {
            self.undo.push(checkpoint.clone());
            self.redo.clear();
        }
        // The new step comes before the transaction.
        checkpoint.annotations.extend(new.iter().cloned());
        self.state.annotations.extend(new);
        self.checkpoint = Some(checkpoint);
    }

    /// Changes the drawing order. The selected annotations keep their order
    /// among each other.
    pub fn reorder(&mut self, ids: &[AnnotationId], order: Order) {
        self.edit(|state| {
            let (mut selected, mut others): (Vec<_>, Vec<_>) = state
                .annotations
                .drain(..)
                .partition(|annotation| ids.contains(&annotation.id));
            state.annotations = match order {
                Order::Front => {
                    others.append(&mut selected);
                    others
                }
                Order::Back => {
                    selected.append(&mut others);
                    selected
                }
            };
        });
    }

    /// Shows only `area`. An area without a pixel shows the whole image.
    pub fn set_crop(&mut self, area: Option<Rect>) {
        let crop = area.and_then(|area| valid_crop(self.size, area));
        self.edit(|state| state.crop = crop);
    }
}

/// Returns the crop in whole pixels, or `None` if the whole image is visible.
fn valid_crop(size: Size, crop: Rect) -> Option<Rect> {
    let image = Rect {
        origin: Point::ZERO,
        size,
    };
    let crop = crop.rounded().intersection(image);
    (!crop.is_empty() && crop != image).then_some(crop)
}

impl State {
    /// Returns the visible part of an image with the given size.
    pub fn visible_area(&self, size: Size) -> Rect {
        self.crop.unwrap_or(Rect {
            origin: Point::ZERO,
            size,
        })
    }

    /// Returns the visible part with the backdrop around it.
    pub fn canvas(&self, size: Size) -> Rect {
        let padding = self.backdrop.map_or(0., |backdrop| backdrop.padding);
        self.visible_area(size).expanded(padding)
    }

    /// Returns whether a part of a text is outside the canvas of an image with
    /// the given size. The document still contains the whole text.
    pub fn has_cut_text(&self, size: Size, shaper: &dyn TextShaper) -> bool {
        let canvas = self.canvas(size);
        let is_inside = |area: Rect| canvas.contains(area.origin) && canvas.contains(area.corner());
        self.annotations
            .iter()
            .filter(|annotation| matches!(annotation.shape, Shape::Text { .. }))
            .any(|annotation| {
                let mut letters = Annotation::clone(annotation);
                // The background and the border contain no information.
                letters.style.filled = false;
                letters.style.outlined = false;
                scene::draw(&letters, shaper)
                    .iter()
                    .filter_map(Item::bounds)
                    .any(|area| !is_inside(area))
            })
    }

    /// Returns the areas that stay bright.
    pub fn spotlights(&self) -> Vec<Rect> {
        self.annotations
            .iter()
            .filter_map(|annotation| match annotation.shape {
                Shape::Spotlight { area } => Some(area),
                _ => None,
            })
            .collect()
    }

    /// Returns the areas that an opaque rectangle hides.
    pub fn covers(&self) -> impl Iterator<Item = Rect> {
        self.annotations
            .iter()
            .filter_map(|annotation| match annotation.shape {
                Shape::Redaction {
                    area,
                    method: Method::Cover,
                } => Some(area),
                _ => None,
            })
    }

    /// Returns the visible part of the image without the original pixels in the
    /// redactions.
    ///
    /// An exported image must come from this function. An instruction that only
    /// covers the original pixels is not safe, because the cover can be
    /// translucent at its edge.
    pub fn redacted(&self, image: &dyn Pixels, redactions: &mut Redactions) -> Bitmap {
        let visible = self
            .visible_area(image.area().size)
            .intersection(image.area());
        let mut result = image.cropped(visible);
        for (area, cover) in redactions.covers(self, image) {
            overwrite(&mut result, visible.origin, area, &cover);
        }
        result
    }
}

/// Copies `cover` into `target`. `origin` is the position of `target`.
fn overwrite(target: &mut Bitmap, origin: Point, area: Rect, cover: &Bitmap) {
    let common = area.intersection(target.area().translated(origin));
    if common.is_empty() {
        return;
    }
    let part = cover.cropped(common.translated(-area.origin));
    let (left, top) = (
        (common.left() - origin.x) as usize,
        (common.top() - origin.y) as usize,
    );
    let (stride, length) = (
        target.width() * BYTES_PER_PIXEL,
        part.width() * BYTES_PER_PIXEL,
    );
    let rows = target.bytes_mut().chunks_exact_mut(stride).skip(top);
    for (row, source) in rows.zip(part.bytes().chunks_exact(length)) {
        let start = left * BYTES_PER_PIXEL;
        row[start..start + length].copy_from_slice(source);
    }
}

/// Keeps the images of the redactions until an area or a style changes.
#[derive(Debug, Default)]
pub struct Redactions {
    entries: HashMap<AnnotationId, (Key, Arc<Bitmap>)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    area: Rect,
    method: Method,
    strength: usize,
    color: Color,
}

impl Redactions {
    /// Creates an empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the instructions that hide the parts of `image`.
    pub fn items(&mut self, state: &State, image: &dyn Pixels) -> Vec<Item> {
        self.covers(state, image)
            .into_iter()
            .map(|(area, image)| Item::Image { image, area })
            .collect()
    }

    fn covers(&mut self, state: &State, image: &dyn Pixels) -> Vec<(Rect, Arc<Bitmap>)> {
        let mut entries = HashMap::new();
        let mut covers = Vec::new();
        let mut redactions: Vec<_> = state
            .annotations
            .iter()
            .filter_map(|annotation| match annotation.shape {
                Shape::Redaction { area, method } => Some((annotation, area, method)),
                _ => None,
            })
            .collect();
        // Each method starts from the original pixels. A pixelated area must not
        // bring back what a cover below it hides.
        redactions.sort_by_key(|(.., method)| method.protection());
        for (annotation, area, method) in redactions {
            let key = Key {
                area: outward(area).intersection(image.area()),
                method,
                strength: (annotation.style.width * BLOCK_SHARE).max(MIN_BLOCK) as usize,
                color: annotation.style.color,
            };
            if key.area.is_empty() {
                continue;
            }
            let cover = match self.entries.remove(&annotation.id) {
                Some((old, cover)) if old == key => cover,
                _ => Arc::new(key.render(image)),
            };
            covers.push((key.area, cover.clone()));
            entries.insert(annotation.id, (key, cover));
        }
        self.entries = entries;
        covers
    }
}

/// Moves every edge out to a whole pixel, so no pixel stays partly visible.
fn outward(area: Rect) -> Rect {
    Rect::from_corners(
        crate::geometry::point(area.left().floor(), area.top().floor()),
        crate::geometry::point(area.right().ceil(), area.bottom().ceil()),
    )
}

impl Key {
    fn render(self, image: &dyn Pixels) -> Bitmap {
        match self.method {
            Method::Pixelate => pixelate(image, self.area, self.strength),
            Method::Blur => blur(image, self.area, self.strength),
            Method::Cover => Bitmap::filled(
                self.area.size.width as usize,
                self.area.size.height as usize,
                self.color.with_opacity(1.).to_bgra(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geometry::{point, rect, size},
        text::Boxes,
    };

    const STYLE: Style = Style {
        color: Color::PALETTE[0],
        width: 4.,
        filled: false,
        outlined: true,
        shadow: true,
    };

    fn document() -> Document {
        Document::new(size(200., 100.))
    }

    #[test]
    fn a_text_at_the_edge_is_cut() {
        let image = size(200., 100.);
        let style = Style {
            filled: true,
            ..STYLE
        };
        // The text is 24 pixels wide and 24 pixels high.
        for (x, y, is_cut) in [
            (0., 0., false),
            (176., 76., false),
            (177., 50., true),
            (50., 77., true),
            (-1., 50., true),
        ] {
            let mut document = document();
            let text = Shape::Text {
                origin: point(x, y),
                text: "ab".into(),
            };
            document.add(text, style);
            let mut state = document.state().clone();
            assert_eq!(state.has_cut_text(image, &Boxes), is_cut, "{x}, {y}");
            state.backdrop = Some(Backdrop {
                fill: crate::Fill::PRESETS[0],
                padding: 1.,
                corner_radius: 0.,
                shadow: false,
            });
            assert!(!state.has_cut_text(image, &Boxes), "{x}, {y}");
        }
        let mut document = document();
        let (start, end) = (point(-10., 0.), point(10., 0.));
        document.add(Shape::Line { start, end }, STYLE);
        assert!(!document.state().has_cut_text(image, &Boxes));
    }

    fn line(y: f32) -> Shape {
        Shape::Line {
            start: point(0., y),
            end: point(100., y),
        }
    }

    fn ids(document: &Document) -> Vec<AnnotationId> {
        let annotations = &document.state().annotations;
        annotations.iter().map(|annotation| annotation.id).collect()
    }

    #[test]
    fn undo_and_redo_restore_every_step() {
        let mut document = document();
        let first = document.add(line(10.), STYLE);
        let second = document.add(line(20.), STYLE);
        document.remove(&[first]);
        assert_eq!(ids(&document), [second]);

        assert!(document.undo());
        assert_eq!(ids(&document), [first, second]);
        assert!(document.undo() && document.undo());
        assert!(!document.undo());
        assert!(ids(&document).is_empty());

        assert!(document.redo() && document.redo() && document.redo());
        assert!(!document.redo());
        assert_eq!(ids(&document), [second]);
    }

    #[test]
    fn a_new_change_removes_the_reversed_steps() {
        let mut document = document();
        document.add(line(10.), STYLE);
        document.undo();
        let id = document.add(line(20.), STYLE);
        assert!(!document.can_redo());
        assert_eq!(ids(&document), [id]);
    }

    #[test]
    fn a_transaction_is_one_step() {
        let mut document = document();
        let id = document.add(line(10.), STYLE);
        document.begin();
        for _ in 0..5 {
            document.update(&[id], |line| *line = line.translated(point(1., 0.)));
        }
        document.commit();
        assert!(document.undo());
        assert_eq!(document.annotation(id).unwrap().shape, line(10.));

        document.begin();
        document.remove(&[id]);
        document.cancel();
        assert_eq!(ids(&document), [id]);
    }

    #[test]
    fn a_separate_step_comes_before_the_transaction() {
        let mut document = document();
        document.begin();
        let id = document.add(line(10.), STYLE);
        document.add_separately(vec![line(20.), line(30.)], STYLE);
        document.update(&[id], |line| *line = line.translated(point(1., 0.)));
        assert_eq!(document.state().annotations.len(), 3);
        document.commit();
        assert!(document.undo());
        let separate = ids(&document);
        assert!(separate.len() == 2 && !separate.contains(&id));
        assert!(document.undo());
        assert!(ids(&document).is_empty() && !document.can_undo());

        document.begin();
        document.add(line(10.), STYLE);
        document.add_separately(vec![line(20.)], STYLE);
        document.cancel();
        assert_eq!(document.state().annotations.len(), 1);
    }

    #[test]
    fn a_change_without_an_effect_is_no_step() {
        let mut document = document();
        let id = document.add(line(10.), STYLE);
        document.undo();
        document.redo();
        document.update(&[id], |_| {});
        document.begin();
        document.commit();
        document.undo();
        assert!(!document.can_undo());
    }

    #[test]
    fn knows_whether_the_file_is_current() {
        let mut document = document();
        assert!(!document.is_modified());
        document.add(line(10.), STYLE);
        assert!(document.is_modified());
        document.mark_saved(document.state().clone());
        assert!(!document.is_modified());
        document.undo();
        assert!(document.is_modified());
        document.redo();
        assert!(!document.is_modified());
    }

    #[test]
    fn the_topmost_annotation_gets_the_click() {
        let mut document = document();
        let lower = document.add(line(10.), STYLE);
        let upper = document.add(line(12.), STYLE);
        let area = rect(0., 0., 100., 50.);
        let method = Method::Pixelate;
        let redaction = document.add(Shape::Redaction { area, method }, STYLE);
        let spotlight = document.add(Shape::Spotlight { area }, STYLE);

        let hit = |document: &Document, y| document.hit(point(50., y), 1., &Boxes);
        assert_eq!(hit(&document, 11.), Some(upper));
        assert_eq!(hit(&document, 30.), Some(redaction));
        assert_eq!(hit(&document, 50.), Some(spotlight));
        assert_eq!(hit(&document, 80.), None);

        document.reorder(&[lower], Order::Front);
        assert_eq!(hit(&document, 11.), Some(lower));
        document.reorder(&[lower], Order::Back);
        assert_eq!(hit(&document, 11.), Some(upper));
    }

    #[test]
    fn copies_have_new_identifiers() {
        let mut document = document();
        let id = document.add(line(10.), STYLE);
        let copies = document.duplicate(&[id], point(0., 5.));
        assert_eq!(copies.len(), 1);
        assert_ne!(copies[0], id);
        assert_eq!(document.annotation(copies[0]).unwrap().shape, line(15.));
    }

    #[test]
    fn numbers_continue_after_the_highest_one() {
        let mut document = document();
        assert_eq!(document.next_number(), 1);
        let center = point(0., 0.);
        document.add(Shape::Number { center, value: 7 }, STYLE);
        document.add(Shape::Number { center, value: 2 }, STYLE);
        assert_eq!(document.next_number(), 8);
    }

    #[test]
    fn a_crop_contains_whole_pixels_of_the_image() {
        let mut document = document();
        document.set_crop(Some(rect(10.4, 10.4, 500., 20.)));
        assert_eq!(document.visible_area(), rect(10., 10., 190., 20.));
        document.set_crop(Some(rect(500., 500., 10., 10.)));
        assert_eq!(document.state().crop, None);
        document.set_crop(Some(rect(0., 0., 200., 100.)));
        assert_eq!(document.state().crop, None);
    }

    #[test]
    fn the_canvas_includes_the_backdrop() {
        let mut document = document();
        document.edit(|state| {
            state.backdrop = Some(Backdrop {
                fill: crate::Fill::PRESETS[0],
                padding: 30.,
                corner_radius: 5.,
                shadow: true,
            });
        });
        assert_eq!(document.canvas(), rect(-30., -30., 260., 160.));
    }

    /// An image in which every pixel is unique.
    fn unique_pixels(width: usize, height: usize) -> Bitmap {
        let bytes = (0..width * height)
            .flat_map(|index| {
                let index = index as u32;
                [index as u8, (index >> 8) as u8, 77, 255]
            })
            .collect();
        Bitmap::new(width, height, bytes).unwrap()
    }

    #[test]
    fn a_redacted_image_contains_no_original_pixels() {
        let image = unique_pixels(200, 100);
        for method in Method::ALL {
            let mut document = document();
            // The edges are between pixels.
            let area = rect(20.6, 30.6, 50.2, 40.2);
            document.add(Shape::Redaction { area, method }, STYLE);
            document.set_crop(Some(rect(10., 20., 100., 70.)));
            let result = document.state().redacted(&image, &mut Redactions::new());
            assert_eq!((result.width(), result.height()), (100, 70));

            let (mut hidden, mut same) = (0, 0);
            for y in 0..70 {
                for x in 0..100 {
                    let (original_x, original_y) = (x + 10, y + 20);
                    let original = image.pixel(original_x, original_y);
                    let is_hidden =
                        (20..71).contains(&original_x) && (30..71).contains(&original_y);
                    if is_hidden {
                        hidden += 1;
                        same += usize::from(result.pixel(x, y) == original);
                    } else {
                        assert_eq!(result.pixel(x, y), original, "{method:?} ({x}, {y})");
                    }
                }
            }
            assert_eq!(hidden, 51 * 41);
            // An average can be equal to one of its pixels by accident.
            assert!(same * 50 < hidden, "{method:?}: {same} original pixels");
        }
    }

    #[test]
    fn a_later_redaction_does_not_reveal_a_covered_area() {
        let image = unique_pixels(200, 100);
        let area = rect(0., 0., 60., 60.);
        for method in [Method::Pixelate, Method::Blur] {
            let mut document = document();
            let cover = Method::Cover;
            document.add(
                Shape::Redaction {
                    area,
                    method: cover,
                },
                STYLE,
            );
            document.add(Shape::Redaction { area, method }, STYLE);
            let result = document.state().redacted(&image, &mut Redactions::new());
            assert_eq!(
                result.pixel(30, 30),
                Some(STYLE.color.to_bgra()),
                "{method:?}"
            );
        }
    }

    #[test]
    fn a_redaction_hides_translucent_pixels() {
        let image = Bitmap::filled(20, 20, [9, 9, 9, 100]);
        let mut document = Document::new(size(20., 20.));
        let area = rect(0., 0., 20., 20.);
        let method = Method::Cover;
        document.add(Shape::Redaction { area, method }, STYLE);
        let result = document.state().redacted(&image, &mut Redactions::new());
        assert_eq!(result.pixel(5, 5), Some(STYLE.color.to_bgra()));
    }

    #[test]
    fn redactions_are_computed_only_after_a_change() {
        let image = unique_pixels(200, 100);
        let mut document = document();
        let area = rect(10., 10., 40., 40.);
        let method = Method::Pixelate;
        let id = document.add(Shape::Redaction { area, method }, STYLE);
        let mut redactions = Redactions::new();
        let mut cover = |document: &Document| {
            let items = redactions.items(document.state(), &image);
            let [Item::Image { image, .. }] = items.as_slice() else {
                panic!("one redaction creates one image");
            };
            image.clone()
        };
        let first = cover(&document);
        assert!(Arc::ptr_eq(&first, &cover(&document)));
        document.update(&[id], |redaction| redaction.style.width = 20.);
        assert!(!Arc::ptr_eq(&first, &cover(&document)));
    }

    #[test]
    fn a_file_can_contain_equal_identifiers() {
        let annotation = Arc::new(Annotation {
            id: AnnotationId(5),
            shape: line(1.),
            style: STYLE,
        });
        let state = State {
            annotations: vec![annotation.clone(), annotation],
            ..State::default()
        };
        let mut document = Document::with_state(size(10., 10.), state);
        assert_eq!(ids(&document), [AnnotationId(1), AnnotationId(2)]);
        assert_eq!(document.add(line(2.), STYLE), AnnotationId(3));
        assert!(!Document::with_state(size(10., 10.), State::default()).is_modified());
    }
}
