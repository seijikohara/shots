//! Measures how long a picture of all displays takes.
//!
//! The terminal needs the permission to record the screen.

use std::time::Instant;

use futures_executor::block_on;
use shots_document::Pixels as _;
use shots_macos::capture_screens;

const REPETITIONS: usize = 10;

fn main() {
    for _ in 0..REPETITIONS {
        let start = Instant::now();
        let screens = match block_on(capture_screens()) {
            Ok(screens) => screens,
            Err(error) => return eprintln!("{error}"),
        };
        let milliseconds = start.elapsed().as_millis();
        let sizes: Vec<String> = screens
            .iter()
            .map(|screen| {
                let image = &screen.capture.image;
                let windows = screen.windows.len();
                format!("{}x{}, {windows} windows", image.width(), image.height())
            })
            .collect();
        println!("{milliseconds} ms: {}", sizes.join("; "));
    }
}
