//! Joins the pictures of an area while the user scrolls its content.

use std::time::Duration;

use futures_channel::oneshot;
use gpui_kit::{BackgroundExecutor, FutureExt as _};
use shots_document::{Step, StitchError, Stitcher, Unclear};
use shots_macos::{Capture, Error};

use crate::picture::Picture;

/// The time between two pictures without the time for the picture. A user who
/// scrolls slowly moves the content by less than half of a small area in this
/// time.
const INTERVAL: Duration = Duration::from_millis(100);
/// The capture ends if the image does not become longer for this time.
/// Otherwise, a forgotten capture would use the processor without an end. A
/// movement is not sufficient, because an animation can move without an end.
const IDLE_LIMIT: Duration = Duration::from_secs(60);

/// Explains why a capture ended before the command of the user.
#[derive(Debug, thiserror::Error)]
pub enum Reason {
    #[error(transparent)]
    Stitch(#[from] StitchError),
    #[error("the image did not become longer for {} s", IDLE_LIMIT.as_secs())]
    Idle,
    #[error(transparent)]
    Capture(#[from] Error),
}

/// The state of a capture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The current number of rows of the image.
    pub height: usize,
    /// Explains why the image does not contain the last pictures.
    pub unclear: Option<Unclear>,
}

/// The image of the scrolled content.
#[derive(Debug)]
pub struct Recording {
    pub picture: Picture,
    /// Without a reason, the user ended the capture.
    pub reason: Option<Reason>,
    /// Explains why the image does not contain the last pictures.
    pub unclear: Option<Unclear>,
    /// Whether rows can be missing because many rows look the same.
    pub can_miss_rows: bool,
}

impl Recording {
    /// Returns a message if the user did not end the capture, or if a part of
    /// the content is missing or can be missing.
    pub fn warning(&self) -> Option<String> {
        const REPETITION: &str = "Rows can be missing, because many rows look the same. \
            Scroll slowly or select a larger area";
        let repetition = self.can_miss_rows.then_some(REPETITION);
        let messages: Vec<String> = self
            .end_message()
            .into_iter()
            .chain(repetition.map(str::to_owned))
            .collect();
        (!messages.is_empty()).then(|| messages.join(". "))
    }

    /// Returns a message if the user did not end the capture, or if the image
    /// does not contain the last pictures.
    fn end_message(&self) -> Option<String> {
        const INCOMPLETE: &str = "The image ends at the last clear position";
        match (&self.reason, self.unclear) {
            (None, None) => None,
            (Some(reason), None) => Some(format!("Shots stopped: {reason}")),
            (None | Some(Reason::Idle), Some(unclear)) => Some(format!("{INCOMPLETE}: {unclear}")),
            (Some(reason), Some(_)) => Some(format!("{INCOMPLETE}: {reason}")),
        }
    }
}

/// Takes pictures until `end` receives a value or the image cannot become
/// longer. `on_status` receives each new state.
///
/// An error of the first picture is an error of the function. After a later
/// error, the result contains the image up to this error.
pub async fn record(
    capture: impl AsyncFn() -> Result<Capture, Error>,
    mut end: oneshot::Receiver<()>,
    mut on_status: impl FnMut(Status),
    executor: &BackgroundExecutor,
) -> Result<Recording, Error> {
    let first = capture().await?;
    let scale = first.scale;
    let mut stitcher = Stitcher::new(first.image);
    let mut status = Status {
        height: stitcher.height(),
        unclear: None,
    };
    on_status(status);
    let mut last_growth = executor.now();
    let mut pause = INTERVAL;
    let reason = loop {
        // Also without a pause, the command of the user ends the loop.
        if (&mut end).with_timeout(pause, executor).await.is_ok() {
            break None;
        }
        let image = match capture().await {
            Ok(capture) => capture.image,
            Err(error) => break Some(error.into()),
        };
        let start = executor.now();
        let result;
        // The comparison of large pictures can take more than 100 ms.
        (stitcher, result) = executor
            .spawn(async move {
                let result = stitcher.add(image);
                (stitcher, result)
            })
            .await;
        let unclear = match result {
            Ok(Step::Still | Step::Moved) => None,
            Ok(Step::Unclear(unclear)) => Some(unclear),
            Err(error) => break Some(error.into()),
        };
        let current = Status {
            height: stitcher.height(),
            unclear,
        };
        if current.height > status.height {
            last_growth = executor.now();
        }
        if current != status {
            status = current;
            on_status(status);
        }
        if executor.now() - last_growth >= IDLE_LIMIT {
            break Some(Reason::Idle);
        }
        pause = INTERVAL.saturating_sub(executor.now() - start);
    };
    let can_miss_rows = stitcher.can_miss_rows();
    let image = executor.spawn(async move { stitcher.finish() }).await;
    Ok(Recording {
        picture: Picture::new(image, scale),
        reason,
        unclear: status.unclear,
        can_miss_rows,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    use gpui_kit::TestAppContext;
    use shots_document::{Bitmap, Pixels as _, rect};

    use super::*;
    use crate::fixtures;

    const WIDTH: usize = 600;
    const HEIGHT: usize = 300;

    /// Returns the pictures of a page at the given positions. The last position
    /// remains.
    fn pictures(tops: Vec<usize>) -> impl AsyncFn() -> Result<Capture, Error> {
        let page = fixtures::screenshot();
        let index = Cell::new(0);
        async move || {
            let top = tops[index.replace(index.get() + 1).min(tops.len() - 1)];
            let area = rect(0., top as f32, WIDTH as f32, HEIGHT as f32);
            Ok(Capture {
                image: page.cropped(area),
                scale: page.scale(),
            })
        }
    }

    type Output = Rc<RefCell<Option<Result<Recording, Error>>>>;

    /// Starts a capture in the background of the test.
    fn start(
        capture: impl AsyncFn() -> Result<Capture, Error> + 'static,
        cx: &TestAppContext,
    ) -> (oneshot::Sender<()>, Rc<Cell<Status>>, Output) {
        let (end, receiver) = oneshot::channel();
        let (status, output) = (Rc::<Cell<Status>>::default(), Output::default());
        let (current, result) = (status.clone(), output.clone());
        let executor = cx.background_executor.clone();
        cx.foreground_executor()
            .spawn(async move {
                let on_status = |status| current.set(status);
                let recording = record(capture, receiver, on_status, &executor).await;
                *result.borrow_mut() = Some(recording);
            })
            .detach();
        cx.run_until_parked();
        (end, status, output)
    }

    fn wait(count: u32, cx: &TestAppContext) {
        for _ in 0..count {
            cx.background_executor.advance_clock(INTERVAL);
            cx.run_until_parked();
        }
    }

    fn take(output: &Output) -> Recording {
        output.take().expect("the capture ended").unwrap()
    }

    #[gpui_kit::test]
    fn the_user_ends_the_capture(cx: &mut TestAppContext) {
        let (end, status, output) = start(pictures(vec![0, 40, 130, 200]), cx);
        assert_eq!(status.get().height, HEIGHT);
        wait(5, cx);
        assert_eq!(status.get().height, 200 + HEIGHT);
        assert!(output.borrow().is_none());
        end.send(()).unwrap();
        cx.run_until_parked();
        let recording = take(&output);
        assert_eq!(recording.warning(), None);
        let page = fixtures::screenshot();
        assert_eq!(recording.picture.scale(), page.scale());
        let expected = page.cropped(rect(0., 0., WIDTH as f32, (200 + HEIGHT) as f32));
        assert!(recording.picture.bytes() == expected.bytes());
    }

    /// Captures a page whose content moves by 40 rows for each picture. Each
    /// comparison needs the time `comparison`. The user ends the capture after
    /// `count` movements. Returns the time from the first to the last picture.
    fn time_of_movements(count: usize, comparison: Duration, cx: &TestAppContext) -> Duration {
        let (end, receiver) = oneshot::channel();
        let capture = pictures((0..20).map(|index| 40 * index).collect());
        let executor = cx.background_executor.clone();
        let time = Rc::<Cell<Option<Duration>>>::default();
        let (result, start) = (time.clone(), executor.now());
        let mut end = Some(end);
        cx.foreground_executor()
            .spawn(async move {
                let on_status = |status: Status| {
                    // The function measures the time of the comparison up to the next
                    // pause, so a slow receiver has the same effect.
                    if status.height > HEIGHT {
                        executor.advance_clock(comparison);
                    }
                    if status.height == 40 * count + HEIGHT {
                        end.take().unwrap().send(()).unwrap();
                    }
                };
                let recording = record(capture, receiver, on_status, &executor).await;
                assert_eq!(recording.unwrap().picture.height(), 40 * count + HEIGHT);
                result.set(Some(executor.now() - start - comparison));
            })
            .detach();
        cx.run_until_parked();
        while time.get().is_none() {
            cx.background_executor
                .advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
        time.get().unwrap()
    }

    #[gpui_kit::test]
    fn the_time_of_the_comparison_shortens_the_pause(cx: &mut TestAppContext) {
        assert_eq!(time_of_movements(5, Duration::ZERO, cx), 5 * INTERVAL);
        let short = Duration::from_millis(60);
        assert_eq!(time_of_movements(5, short, cx), 5 * INTERVAL);
        // Without a pause, the capture also ends after the command of the user.
        let long = Duration::from_millis(150);
        assert_eq!(time_of_movements(5, long, cx), INTERVAL + 4 * long);
    }

    #[gpui_kit::test]
    fn a_missing_part_causes_a_warning(cx: &mut TestAppContext) {
        const WARNING: &str = "The image ends at the last clear position: \
            the content moved too far. Scroll more slowly";
        // The user ends the capture immediately after the fast movement or later.
        for count in [2, 9] {
            let (end, _, output) = start(pictures(vec![0, 40, 700]), cx);
            wait(count, cx);
            assert!(output.borrow().is_none());
            end.send(()).unwrap();
            cx.run_until_parked();
            let recording = take(&output);
            assert!(recording.reason.is_none());
            assert_eq!(recording.warning().as_deref(), Some(WARNING));
            assert_eq!(recording.picture.height(), 40 + HEIGHT);
        }

        let (_end, _, output) = start(pictures(vec![0, 40, 700]), cx);
        wait(2, cx);
        cx.background_executor.advance_clock(IDLE_LIMIT);
        cx.run_until_parked();
        let recording = take(&output);
        assert!(matches!(recording.reason, Some(Reason::Idle)));
        assert_eq!(recording.warning().as_deref(), Some(WARNING));
    }

    #[gpui_kit::test]
    fn rows_that_look_the_same_cause_a_warning(cx: &mut TestAppContext) {
        const REPETITION: &str = "Rows can be missing, because many rows look the same. \
            Scroll slowly or select a larger area";
        // The page contains the same content three times.
        let content = fixtures::screenshot().cropped(rect(0., 0., WIDTH as f32, HEIGHT as f32));
        let page = Bitmap::new(WIDTH, 3 * HEIGHT, content.bytes().repeat(3)).unwrap();
        let tops = Cell::new(0);
        let capture = async move || {
            let top = tops.replace(tops.get() + 100).min(300);
            Ok(Capture {
                image: page.cropped(rect(0., top as f32, WIDTH as f32, HEIGHT as f32)),
                scale: 2.,
            })
        };
        let (end, status, output) = start(capture, cx);
        wait(5, cx);
        assert_eq!(status.get().unclear, None);
        end.send(()).unwrap();
        cx.run_until_parked();
        let recording = take(&output);
        assert_eq!(recording.picture.height(), 2 * HEIGHT);
        assert_eq!(recording.warning().as_deref(), Some(REPETITION));

        let recording = Recording {
            unclear: Some(Unclear::NoOverlap),
            ..recording
        };
        let expected = format!(
            "The image ends at the last clear position: \
             the content moved too far. Scroll more slowly. {REPETITION}"
        );
        assert_eq!(recording.warning(), Some(expected));
    }

    #[gpui_kit::test]
    fn a_return_after_a_fast_movement_completes_the_image(cx: &mut TestAppContext) {
        let tops = vec![0, 40, 700, 600, 500, 400, 300, 100, 200, 300];
        let (end, status, output) = start(pictures(tops), cx);
        let state = |height, unclear| Status { height, unclear };
        wait(1, cx);
        assert_eq!(status.get(), state(40 + HEIGHT, None));
        for _ in 0..5 {
            wait(1, cx);
            let unclear = Some(Unclear::NoOverlap);
            assert_eq!(status.get(), state(40 + HEIGHT, unclear));
        }
        wait(1, cx);
        assert_eq!(status.get(), state(100 + HEIGHT, None));
        wait(3, cx);
        end.send(()).unwrap();
        cx.run_until_parked();
        let recording = take(&output);
        assert_eq!(recording.warning(), None);
        assert_eq!(recording.picture.height(), 300 + HEIGHT);
    }

    #[gpui_kit::test]
    fn the_status_explains_an_unclear_position(cx: &mut TestAppContext) {
        // Every line has the same content.
        let line = [
            [20; WIDTH * 4 * 10].as_slice(),
            [240; WIDTH * 4 * 10].as_slice(),
        ];
        let page = Bitmap::new(WIDTH, 2 * HEIGHT, line.concat().repeat(HEIGHT / 10)).unwrap();
        let tops = Cell::new(0);
        let capture = async move || {
            let top = tops.replace(3);
            Ok(Capture {
                image: page.cropped(rect(0., top as f32, WIDTH as f32, HEIGHT as f32)),
                scale: 2.,
            })
        };
        let (_end, status, _) = start(capture, cx);
        assert_eq!(status.get().unclear, None);
        wait(1, cx);
        assert_eq!(status.get().unclear, Some(Unclear::Repetition));
    }

    #[gpui_kit::test]
    fn a_forgotten_capture_ends(cx: &mut TestAppContext) {
        let (_end, _, output) = start(pictures(vec![0, 40]), cx);
        wait(599, cx);
        assert!(output.borrow().is_none());
        wait(3, cx);
        let recording = take(&output);
        assert!(matches!(recording.reason, Some(Reason::Idle)));
        assert!(recording.unclear.is_none());
        assert_eq!(recording.picture.height(), 40 + HEIGHT);
    }

    #[gpui_kit::test]
    fn a_movement_without_new_content_does_not_extend_the_time(cx: &mut TestAppContext) {
        const STEP: Duration = Duration::from_secs(6);
        let tops = [0, 40].into_iter().cycle().take(100).collect();
        let (_end, status, output) = start(pictures(tops), cx);
        wait(1, cx);
        assert_eq!(status.get().height, 40 + HEIGHT);
        for _ in 0..9 {
            cx.background_executor.advance_clock(STEP);
            cx.run_until_parked();
            assert!(output.borrow().is_none());
        }
        cx.background_executor.advance_clock(STEP);
        cx.run_until_parked();
        let recording = take(&output);
        assert!(matches!(recording.reason, Some(Reason::Idle)));
        assert!(recording.unclear.is_none());
        assert_eq!(recording.picture.height(), 40 + HEIGHT);
    }

    #[gpui_kit::test]
    fn a_later_error_keeps_the_image(cx: &mut TestAppContext) {
        let (pictures, count) = (pictures(vec![0, 40, 90]), Cell::new(0));
        let capture = async move || match count.replace(count.get() + 1) {
            0..=2 => pictures().await,
            _ => Err(Error::NoScreenAccess),
        };
        let (_end, _, output) = start(capture, cx);
        wait(4, cx);
        let recording = take(&output);
        assert!(matches!(recording.reason, Some(Reason::Capture(_))));
        assert_eq!(recording.picture.height(), 90 + HEIGHT);

        let (_end, _, output) = start(async || Err(Error::NoScreenAccess), cx);
        assert!(matches!(output.take(), Some(Err(Error::NoScreenAccess))));
    }
}
