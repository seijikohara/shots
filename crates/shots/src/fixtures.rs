//! Synthetic screenshots for tests and for the images in the documentation.
//!
//! The people, the addresses, and the numbers do not exist. The domain
//! `example.com` and the card numbers are reserved for examples.

use std::sync::Arc;

use shots_document::{
    Annotation, AnnotationId, Backdrop, Bitmap, Color, Fill, Item, Method, Path, Point, Rect,
    Shape, Stamp, State, Style, TextShaper as _, point, rect,
};
use shots_macos::{Capture, CoreTextShaper, Display, Screen, WindowInfo, render};

use crate::picture::Picture;

/// The number of pixels for each point.
const SCALE: f32 = 2.;
const INK: Color = Color::rgb(0x2B_24_20);
const MUTED: Color = Color::rgb(0x8B_80_78);
const PAPER: Color = Color::rgb(0xFF_FF_FF);
const LINE: Color = Color::rgb(0xE9_E4_E0);
const BRAND: Color = Color::rgb(0x7A_45_2B);

/// The orders of a shop that does not exist.
const ORDERS: [[&str; 5]; 6] = [
    [
        "1048",
        "Mina Okafor",
        "mina@example.com",
        "4111 1111 1111 1111",
        "$ 64.00",
    ],
    [
        "1047",
        "Jonas Weber",
        "jonas@example.com",
        "5555 5555 5555 4444",
        "$ 18.50",
    ],
    [
        "1046",
        "Aiko Tanabe",
        "aiko@example.com",
        "4012 8888 8888 1881",
        "$ 126.00",
    ],
    [
        "1045",
        "Luca Moretti",
        "luca@example.com",
        "5105 1051 0510 5100",
        "$ 31.25",
    ],
    [
        "1044",
        "Sara Lind",
        "sara@example.com",
        "4222 2222 2222 2220",
        "$ 47.00",
    ],
    [
        "1043",
        "Omar Haddad",
        "omar@example.com",
        "4111 1111 1111 1111",
        "$ 22.75",
    ],
];
/// The horizontal positions of the columns.
const COLUMNS: [f32; 5] = [212., 280., 420., 600., 800.];
/// The top of the first row and the height of each row.
const FIRST_ROW: f32 = 304.;
const ROW_HEIGHT: f32 = 44.;
/// The orders for each day of a week.
const WEEK: [f32; 7] = [42., 58., 37., 71., 64., 96., 83.];

/// Collects drawing instructions with positions in points.
struct Drawing {
    items: Vec<Item>,
    shaper: CoreTextShaper,
}

impl Drawing {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            shaper: CoreTextShaper::new(),
        }
    }

    fn fill(&mut self, area: Rect, radius: f32, color: Color) {
        let path = Path::rectangle(scaled(area), radius * SCALE);
        self.items.push(Item::Fill { path, color });
    }

    fn text(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        let layout = self.shaper.shape(text, size * SCALE);
        let path = layout.outline.translated(point(x * SCALE, y * SCALE));
        self.items.push(Item::Fill { path, color });
    }

    fn finish(&self, width: f32, height: f32) -> Bitmap {
        let canvas = rect(0., 0., width * SCALE, height * SCALE);
        render(&self.items, canvas, 1.).expect("the image is small")
    }
}

fn scaled(area: Rect) -> Rect {
    rect(
        area.origin.x * SCALE,
        area.origin.y * SCALE,
        area.size.width * SCALE,
        area.size.height * SCALE,
    )
}

/// Draws a window with the orders of a coffee shop. The unit is one point.
fn draw_shop(drawing: &mut Drawing, x: f32, y: f32) {
    let area = |left, top, width, height| rect(x + left, y + top, width, height);
    drawing.fill(area(0., 0., 940., 600.), 10., PAPER);
    drawing.fill(area(0., 0., 180., 600.), 10., Color::rgb(0xF7_F2_EE));
    drawing.fill(area(170., 0., 10., 600.), 0., Color::rgb(0xF7_F2_EE));
    drawing.fill(area(180., 0., 1., 600.), 0., LINE);
    for (index, color) in [0xFF_5F_57, 0xFE_BC_2E, 0x28_C8_40].into_iter().enumerate() {
        let left = 16. + 20. * index as f32;
        drawing.fill(area(left, 16., 12., 12.), 6., Color::rgb(color));
    }
    drawing.text(x + 18., y + 52., 17., BRAND, "Tidewater Coffee");
    for (index, name) in ["Overview", "Orders", "Beans", "Customers", "Shipping"]
        .into_iter()
        .enumerate()
    {
        let top = 94. + 32. * index as f32;
        if name == "Orders" {
            drawing.fill(area(10., top - 5., 160., 28.), 6., Color::rgb(0xEA_DD_D3));
        }
        drawing.text(x + 20., y + top, 13., INK, name);
    }

    drawing.text(x + 212., y + 30., 22., INK, "Orders this week");
    drawing.fill(area(800., 30., 108., 30.), 6., BRAND);
    drawing.text(x + 820., y + 37., 13., PAPER, "New order");
    for (index, value) in WEEK.into_iter().enumerate() {
        let left = 212. + 101. * index as f32;
        drawing.fill(
            area(left, 230. - value * 1.3, 84., value * 1.3),
            3.,
            if index == 5 {
                BRAND
            } else {
                Color::rgb(0xD9_B9_A2)
            },
        );
        let day = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][index];
        drawing.text(x + left + 28., y + 238., 11., MUTED, day);
    }

    for (left, title) in COLUMNS
        .into_iter()
        .zip(["Order", "Customer", "Email", "Card", "Total"])
    {
        drawing.text(x + left, y + 282., 11., MUTED, title);
    }
    for (row, order) in ORDERS.into_iter().enumerate() {
        let top = FIRST_ROW + ROW_HEIGHT * row as f32;
        drawing.fill(area(212., top, 696., 1.), 0., LINE);
        for (left, text) in COLUMNS.into_iter().zip(order) {
            drawing.text(x + left, y + top + 13., 13., INK, text);
        }
    }
}

/// Returns a screenshot of a window with a white background.
pub fn screenshot() -> Picture {
    let mut drawing = Drawing::new();
    drawing.fill(rect(0., 0., 940., 600.), 0., PAPER);
    draw_shop(&mut drawing, 0., 0.);
    Picture::new(drawing.finish(940., 600.), SCALE)
}

/// Returns annotations that explain [`screenshot`].
pub fn annotations() -> State {
    let style = Style {
        color: Color::PALETTE[0],
        width: 4. * SCALE,
        filled: false,
        outlined: true,
        shadow: true,
    };
    let at = |x: f32, y: f32| -> Point { point(x * SCALE, y * SCALE) };
    // Each cover hides one card number.
    let covers = (0..ORDERS.len()).map(|row| {
        let top = FIRST_ROW + ROW_HEIGHT * row as f32;
        (
            Shape::Redaction {
                area: scaled(rect(596., top + 11., 156., 22.)),
                method: Method::Cover,
            },
            Style {
                color: INK,
                ..style
            },
        )
    });
    let shapes = [
        (
            Shape::Highlighter {
                points: vec![at(282., 414.), at(360., 414.)],
            },
            Style {
                color: Color::PALETTE[2],
                ..style
            },
        ),
        (
            Shape::Rectangle {
                area: scaled(rect(708., 88., 108., 172.)),
                rounded: true,
            },
            style,
        ),
        (
            Shape::Text {
                origin: at(388., 62.),
                text: "Saturday is the best day".to_owned(),
            },
            style,
        ),
        (
            Shape::Arrow {
                start: at(610., 96.),
                end: at(698., 140.),
                bend: -0.18,
            },
            style,
        ),
        (
            Shape::Number {
                center: at(794., 45.),
                value: 1,
            },
            style,
        ),
        (
            Shape::Number {
                center: at(196., 414.),
                value: 2,
            },
            style,
        ),
        (
            Shape::Stamp {
                center: at(882., 414.),
                stamp: Stamp::Check,
            },
            style,
        ),
    ];
    State {
        annotations: covers
            .chain(shapes)
            .zip(1..)
            .map(|((shape, style), id)| {
                Arc::new(Annotation {
                    id: AnnotationId(id),
                    shape,
                    style,
                })
            })
            .collect(),
        ..State::default()
    }
}

/// Returns a backdrop for [`screenshot`].
pub fn backdrop() -> Backdrop {
    Backdrop {
        fill: Fill::PRESETS[2],
        padding: 64. * SCALE,
        corner_radius: 10. * SCALE,
        shadow: true,
    }
}

/// Returns a display with two windows.
pub fn screen() -> Screen {
    const WIDTH: f32 = 1_280.;
    const HEIGHT: f32 = 800.;
    let mut drawing = Drawing::new();
    drawing.fill(rect(0., 0., WIDTH, HEIGHT), 0., Color::rgb(0x4F_6D_7A));
    drawing.fill(rect(0., 520., WIDTH, 280.), 0., Color::rgb(0x3C_54_5F));
    drawing.fill(rect(0., 0., WIDTH, 28.), 0., Color::rgb(0xDD_E3_E6));
    drawing.text(20., 6., 13., INK, "Notes    File    Edit    View");
    let notes = rect(40., 80., 300., 260.);
    drawing.fill(notes, 10., Color::rgb(0xFF_F6_D6));
    for (index, line) in [
        "Before the weekend",
        "Order more beans",
        "Call the printer",
        "Update the menu",
    ]
    .into_iter()
    .enumerate()
    {
        let size = if index == 0 { 17. } else { 13. };
        drawing.text(64., 104. + 32. * index as f32, size, INK, line);
    }
    let shop = rect(280., 130., 940., 600.);
    draw_shop(&mut drawing, shop.origin.x, shop.origin.y);
    let window = |id, frame, app: &str| WindowInfo {
        id,
        frame,
        title: String::new(),
        app: app.to_owned(),
    };
    Screen {
        display: Display {
            id: 1,
            frame: rect(0., 0., WIDTH, HEIGHT),
        },
        capture: Capture {
            image: drawing.finish(WIDTH, HEIGHT),
            scale: SCALE,
        },
        windows: vec![window(2, shop, "Tidewater"), window(1, notes, "Notes")],
    }
}
