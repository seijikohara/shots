//! Combines the image, the backdrop, and the annotations.

use std::sync::Arc;

use crate::{
    annotation::{Annotation, Shape},
    backdrop::{Backdrop, Layer, frame},
    bitmap::{Bitmap, Pixels},
    document::{Redactions, State},
    geometry::Rect,
    opacity::{Opacity, visible_parts},
    scene::{self, Item},
    shadow::Shadows,
    text::TextShaper,
};

/// The parts of a frame with their positions.
type Frame = Vec<(Rect, Arc<Bitmap>)>;

/// Creates the instructions for a whole document.
///
/// The composer keeps the images that are expensive to compute.
#[derive(Debug, Default)]
pub struct Composer {
    redactions: Redactions,
    shadows: Shadows,
    /// The key is the address of the pixels and the visible area.
    opacity: Option<((usize, Rect), Opacity)>,
    frame: Option<((Backdrop, Rect, Layer), Frame)>,
}

/// The instructions for a document, from the lowest to the highest layer. The
/// image itself is between [`below`](Self::below) and [`covers`](Self::covers).
#[derive(Clone, Debug, Default)]
pub struct Composition {
    /// The background that is visible through transparent corners.
    pub below: Vec<Item>,
    /// The redactions.
    pub covers: Vec<Item>,
    /// The dark parts, the background, and the annotations.
    pub above: Vec<Item>,
}

impl Composer {
    /// Creates a composer without any images.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the instructions to draw the document above the original image
    /// in a window.
    pub fn compose(
        &mut self,
        state: &State,
        image: &dyn Pixels,
        shaper: &dyn TextShaper,
    ) -> Composition {
        let covers = self.redactions.items(state, image);
        let (below, above) = self.surroundings(state, image, shaper);
        Composition {
            below,
            covers,
            above,
        }
    }

    /// Returns the instructions for an exported image. The result contains no
    /// original pixels of redacted parts, no pixels outside the crop, and no
    /// annotations outside the canvas. A PDF document would contain them although
    /// they are not visible.
    pub fn export(
        &mut self,
        state: &State,
        image: &dyn Pixels,
        shaper: &dyn TextShaper,
    ) -> Vec<Item> {
        let visible = state.visible_area(image.area().size);
        let canvas = state.canvas(image.area().size);
        let redacted = state.redacted(image, &mut self.redactions);
        let (mut items, above) = self.surroundings(state, image, shaper);
        items.push(Item::Image {
            image: Arc::new(redacted),
            area: visible,
        });
        items.extend(above);
        items.retain(|item| item.bounds().is_some_and(|area| area.intersects(canvas)));
        items
    }

    /// Returns an image and a state for a document without the hidden parts. The
    /// redactions become pixels, and the image ends at the crop.
    ///
    /// The other annotations stay editable. The state contains no annotation
    /// outside the canvas, because its text would still be readable. A visible
    /// shadow alone does not keep an annotation. See also
    /// [`State::has_cut_text`].
    pub fn without_hidden_content(
        &mut self,
        state: &State,
        image: &dyn Pixels,
        shaper: &dyn TextShaper,
    ) -> (Bitmap, State) {
        let size = image.area().size;
        let (visible, canvas) = (state.visible_area(size), state.canvas(size));
        let is_visible = |annotation: &Annotation| match annotation.shape {
            Shape::Redaction { .. } => false,
            // A bright area outside the canvas still makes the image dark.
            Shape::Spotlight { .. } => true,
            _ => scene::draw(annotation, shaper)
                .iter()
                .any(|item| item.bounds().is_some_and(|area| area.intersects(canvas))),
        };
        let annotations = state
            .annotations
            .iter()
            .filter(|annotation| is_visible(annotation))
            .map(|annotation| Arc::new(annotation.translated(-visible.origin)))
            .collect();
        let state_without_hidden_content = State {
            annotations,
            crop: None,
            backdrop: state.backdrop,
        };
        let redacted = state.redacted(image, &mut self.redactions);
        (redacted, state_without_hidden_content)
    }

    /// Returns the instructions below and above the image.
    fn surroundings(
        &mut self,
        state: &State,
        image: &dyn Pixels,
        shaper: &dyn TextShaper,
    ) -> (Vec<Item>, Vec<Item>) {
        let visible = state.visible_area(image.area().size);
        let mut below = Vec::new();
        let spotlights = state.spotlights();
        let mut above = Vec::new();
        if !spotlights.is_empty() {
            // The transparent corners of a window stay transparent.
            let parts = visible_parts(image, visible);
            above.extend(scene::dimming(&parts, &spotlights));
        }
        if let Some(mut backdrop) = state.backdrop {
            let layer = match self.opacity(image, visible) {
                Opacity::Opaque => Layer::Above,
                Opacity::Corners => Layer::Below,
                Opacity::Translucent => Layer::Behind,
                Opacity::Transparent => {
                    // The shadow is a rectangle, but the visible part of the
                    // image can have any form.
                    backdrop.shadow = false;
                    Layer::Behind
                }
            };
            let target = match layer {
                Layer::Below | Layer::Behind => &mut below,
                Layer::Above => &mut above,
            };
            let parts = self.frame((backdrop, visible, layer));
            target.extend(parts.iter().map(|(area, image)| Item::Image {
                image: image.clone(),
                area: *area,
            }));
        } else {
            self.frame = None;
        }
        for annotation in &state.annotations {
            above.extend(self.shadows.items(annotation, shaper));
            above.extend(scene::draw(annotation, shaper));
        }
        self.shadows.finish_frame();
        (below, above)
    }

    /// Returns the opacity of the image. The composer measures all pixels only
    /// once for each crop.
    fn opacity(&mut self, image: &dyn Pixels, visible: Rect) -> Opacity {
        let key = (image.bytes().as_ptr().addr(), visible);
        match self.opacity {
            Some((old, opacity)) if old == key => opacity,
            _ => {
                let opacity = Opacity::of(image, visible);
                self.opacity = Some((key, opacity));
                opacity
            }
        }
    }

    fn frame(&mut self, key: (Backdrop, Rect, Layer)) -> &Frame {
        if self.frame.as_ref().is_none_or(|(old, _)| *old != key) {
            self.frame = None;
        }
        let (backdrop, area, layer) = key;
        let (_, parts) = self
            .frame
            .get_or_insert_with(|| (key, frame(backdrop, area, layer)));
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Color, Document, Fill, Method, Style,
        geometry::{point, rect, size},
        text::Boxes,
    };

    const STYLE: Style = Style {
        color: Color::PALETTE[0],
        width: 4.,
        filled: false,
        outlined: false,
        shadow: false,
    };
    const BACKDROP: Backdrop = Backdrop {
        fill: Fill::PRESETS[0],
        padding: 20.,
        corner_radius: 8.,
        shadow: true,
    };

    fn document() -> Document {
        let mut document = Document::new(size(100., 80.));
        document.add(
            Shape::Line {
                start: point(0., 0.),
                end: point(50., 50.),
            },
            STYLE,
        );
        document.add(
            Shape::Redaction {
                area: rect(10., 10., 20., 20.),
                method: Method::Cover,
            },
            STYLE,
        );
        document
    }

    #[test]
    fn an_export_contains_no_annotations_outside_the_canvas() {
        let image = Bitmap::filled(100, 80, [1, 2, 3, 255]);
        let mut document = document();
        document.set_crop(Some(rect(60., 60., 20., 20.)));
        let items = Composer::new().export(document.state(), &image, &Boxes);
        assert!(matches!(items.as_slice(), [Item::Image { .. }]));
    }

    #[test]
    fn an_export_contains_only_the_visible_part_of_the_image() {
        let image = Bitmap::filled(100, 80, [1, 2, 3, 255]);
        let mut document = document();
        document.set_crop(Some(rect(5., 5., 40., 30.)));
        let items = Composer::new().export(document.state(), &image, &Boxes);
        let [Item::Image { image, area }, Item::Stroke { .. }] = items.as_slice() else {
            panic!("the export has the image and one line: {items:?}");
        };
        assert_eq!(*area, rect(5., 5., 40., 30.));
        assert_eq!((image.width(), image.height()), (40, 30));
        assert_eq!(image.pixel(10, 10), Some(STYLE.color.to_bgra()));
    }

    #[test]
    fn a_copy_contains_every_annotation_with_a_visible_part() {
        let image = Bitmap::filled(100, 80, [1, 2, 3, 255]);
        let mut document = document();
        let line = |start, end| Shape::Line { start, end };
        document.add(line(point(70., 20.), point(90., 20.)), STYLE);
        // The line ends above the crop. Only its shadow would be visible.
        let shadow = Style {
            shadow: true,
            ..STYLE
        };
        document.add(line(point(45., 47.), point(55., 47.)), shadow);
        document.add(line(point(45., 47.), point(55., 47.)), STYLE);
        let area = rect(0., 0., 5., 5.);
        document.add(Shape::Spotlight { area }, STYLE);
        document.set_crop(Some(rect(40., 50., 30., 20.)));
        let (copy, state) =
            Composer::new().without_hidden_content(document.state(), &image, &Boxes);
        assert_eq!((copy.width(), copy.height()), (30, 20));
        let shapes: Vec<&Shape> = state.annotations.iter().map(|item| &item.shape).collect();
        assert_eq!(
            shapes,
            [
                &line(point(-40., -50.), point(10., 0.)),
                &Shape::Spotlight {
                    area: rect(-40., -50., 5., 5.)
                },
            ]
        );
    }

    #[test]
    fn a_copy_contains_no_text_outside_the_canvas() {
        let image = Bitmap::filled(100, 80, [1, 2, 3, 255]);
        let style = Style {
            shadow: true,
            ..STYLE
        };
        // The letters are 24 pixels high.
        for (top, is_visible) in [(25., false), (26., false), (27., true)] {
            let mut document = Document::new(size(100., 80.));
            let text = Shape::Text {
                origin: point(10., top),
                text: "ab".into(),
            };
            document.add(text, style);
            document.set_crop(Some(rect(0., 50., 100., 30.)));
            let (_, copy) =
                Composer::new().without_hidden_content(document.state(), &image, &Boxes);
            assert_eq!(copy.annotations.len(), usize::from(is_visible), "{top}");
        }
    }

    #[test]
    fn the_shadow_is_below_its_annotation() {
        let image = Bitmap::filled(100, 80, [1, 2, 3, 255]);
        let mut document = Document::new(size(100., 80.));
        document.add(
            Shape::Line {
                start: point(10., 10.),
                end: point(50., 50.),
            },
            Style {
                shadow: true,
                ..STYLE
            },
        );
        let items = Composer::new()
            .compose(document.state(), &image, &Boxes)
            .above;
        let colors = items.iter().map(|item| match item {
            Item::Stroke { color, .. } => color.with_opacity(1.),
            other => panic!("a line and its shadow are strokes: {other:?}"),
        });
        let mut colors: Vec<Color> = colors.collect();
        assert_eq!(colors.pop(), Some(STYLE.color));
        assert!(!colors.is_empty() && colors.iter().all(|color| *color == Color::BLACK));
    }

    #[test]
    fn the_backdrop_is_below_an_image_with_transparent_corners() {
        let mut document = document();
        document.edit(|state| state.backdrop = Some(BACKDROP));
        let opaque = Bitmap::filled(100, 80, [1, 2, 3, 255]);
        let mut transparent = opaque.clone();
        transparent.bytes_mut()[..4].fill(0);

        let mut composer = Composer::new();
        let parts = |composer: &mut Composer, image: &Bitmap| {
            let composition = composer.compose(document.state(), image, &Boxes);
            assert_eq!(composition.covers.len(), 1);
            (composition.below.len(), composition.above.len())
        };
        assert_eq!(parts(&mut composer, &opaque), (0, 5));
        // The corners of a window are larger than this image.
        let (below, above) = parts(&mut composer, &transparent);
        assert!(below > 0);
        assert_eq!(above, 1);
    }

    #[test]
    fn the_backdrop_is_behind_a_transparent_image() {
        let mut document = Document::new(size(100., 400.));
        document.edit(|state| state.backdrop = Some(BACKDROP));
        let mut image = Bitmap::filled(100, 400, [1, 2, 3, 255]);
        // One transparent pixel in the middle row.
        image.bytes_mut()[(200 * 100 + 50) * 4 + 3] = 0;
        let composition = Composer::new().compose(document.state(), &image, &Boxes);
        let [Item::Image { image, area }] = composition.below.as_slice() else {
            panic!("the backdrop is one image: {:?}", composition.below);
        };
        assert_eq!(*area, rect(-20., -20., 140., 440.));
        let is_opaque = |pixel: &[u8]| pixel[3] == u8::MAX;
        assert!(image.bytes().chunks(4).all(is_opaque));
    }

    #[test]
    fn a_small_image_without_corners_has_no_rectangular_shadow() {
        const SIDE: usize = 128;
        let mut document = Document::new(size(SIDE as f32, SIDE as f32));
        document.edit(|state| state.backdrop = Some(BACKDROP));
        let mut circle = Bitmap::filled(SIDE, SIDE, [1, 2, 3, 255]);
        let center = SIDE as f32 / 2.;
        for (index, pixel) in circle.bytes_mut().chunks_mut(4).enumerate() {
            let (x, y) = ((index % SIDE) as f32, (index / SIDE) as f32);
            if (x + 0.5 - center).hypot(y + 0.5 - center) > center {
                pixel.fill(0);
            }
        }
        let mut below = |shadow: bool| {
            let backdrop = Backdrop { shadow, ..BACKDROP };
            document.edit(|state| state.backdrop = Some(backdrop));
            let composition = Composer::new().compose(document.state(), &circle, &Boxes);
            composition.below
        };
        assert_eq!(below(true), below(false));
    }

    #[test]
    fn a_crop_keeps_the_backdrop_behind_the_other_corners() {
        let mut document = Document::new(size(100., 80.));
        document.edit(|state| state.backdrop = Some(BACKDROP));
        document.set_crop(Some(rect(10., 0., 90., 80.)));
        let mut image = Bitmap::filled(100, 80, [1, 2, 3, 255]);
        // The upper right corner.
        image.bytes_mut()[99 * 4 + 3] = 0;
        let composition = Composer::new().compose(document.state(), &image, &Boxes);
        assert!(!composition.below.is_empty() && composition.above.is_empty());
    }

    #[test]
    fn a_spotlight_does_not_change_transparent_corners() {
        let mut document = Document::new(size(100., 80.));
        let area = rect(20., 20., 10., 10.);
        document.add(Shape::Spotlight { area }, STYLE);
        let mut image = Bitmap::filled(100, 80, [1, 2, 3, 255]);
        image.bytes_mut()[3] = 0;
        let composition = Composer::new().compose(document.state(), &image, &Boxes);
        let [Item::Fill { path, .. }] = composition.above.as_slice() else {
            panic!("the dark part is one path: {:?}", composition.above);
        };
        assert!(!path.encloses(point(0.5, 0.5)));
        assert!(path.encloses(point(1.5, 0.5)) && path.encloses(point(0.5, 1.5)));
        assert!(!path.encloses(point(25., 25.)));
    }

    #[test]
    fn the_frame_is_computed_only_once() {
        let image = Bitmap::filled(100, 80, [1, 2, 3, 255]);
        let mut document = document();
        document.edit(|state| state.backdrop = Some(BACKDROP));
        let mut composer = Composer::new();
        let mut first_image = |document: &Document| {
            let composition = composer.compose(document.state(), &image, &Boxes);
            match composition.above.first() {
                Some(Item::Image { image, .. }) => image.clone(),
                other => panic!("the backdrop is an image: {other:?}"),
            }
        };
        let first = first_image(&document);
        assert!(Arc::ptr_eq(&first, &first_image(&document)));
        document.edit(|state| {
            state.backdrop = Some(Backdrop {
                padding: 30.,
                ..BACKDROP
            })
        });
        assert!(!Arc::ptr_eq(&first, &first_image(&document)));
    }
}
