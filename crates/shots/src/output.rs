//! Creates files and clipboard contents from a document.

use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

use gpui_kit::{App, AppContext as _, ClipboardItem, Image, ImageFormat, Task};
use jiff::ZonedDateTime;
use shots_document::{Bitmap, Composer, Contents, Item, Pixels as _, State, read_file, write_file};
use shots_macos::{CoreTextShaper, Encoding, decode, encode, encode_pdf, render};

use crate::{
    picture::Picture,
    settings::{FileFormat, Resolution},
};

/// The extension of documents that stay editable.
pub const DOCUMENT_EXTENSION: &str = "shots";
/// The folder for files that the user drags to another app.
const DRAG_FOLDER: &str = "io.github.seijikohara.shots";
/// The longest time that a drag waits for its file.
const DRAG_TIMEOUT: Duration = Duration::from_secs(5);

/// Explains why an output or an input failed.
#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error(transparent)]
    Macos(#[from] shots_macos::Error),
    #[error("the file is not accessible: {0}")]
    File(#[from] io::Error),
    #[error("the document is not writable: {0}")]
    Description(#[from] serde_json::Error),
    #[error(transparent)]
    Document(#[from] shots_document::ReadError),
    #[error("the file is the open document. Choose another name")]
    OpenDocument,
    #[error("files with the extension `{0}` are not supported")]
    UnknownExtension(String),
}

/// A document that is ready for the output on another thread.
#[derive(Clone, Debug)]
pub struct Job {
    pub picture: Picture,
    pub state: State,
    pub resolution: Resolution,
}

impl Job {
    /// Returns the instructions that draw the image without the original pixels
    /// of redacted parts.
    fn items(&self) -> Vec<Item> {
        Composer::new().export(&self.state, &self.picture, &CoreTextShaper::new())
    }

    /// Combines the image and the annotations. The second value is the number of
    /// pixels for each point.
    ///
    /// The result does not contain the original pixels of redacted parts.
    pub fn render(&self) -> Result<(Bitmap, f32), OutputError> {
        let scale = self.picture.scale();
        let (reduction, scale) = match self.resolution {
            Resolution::Full => (1., scale),
            Resolution::Points => (1. / scale, 1.),
        };
        let canvas = self.state.canvas(self.picture.size());
        Ok((render(&self.items(), canvas, reduction)?, scale))
    }

    /// Returns the content of an image file.
    pub fn image_file(&self, format: FileFormat) -> Result<Vec<u8>, OutputError> {
        let Some(encoding) = format.encoding() else {
            let canvas = self.state.canvas(self.picture.size());
            return Ok(encode_pdf(&self.items(), canvas, self.picture.scale())?);
        };
        let (image, scale) = self.render()?;
        Ok(encode(image, encoding, scale)?)
    }

    /// Returns the content of a document that stays editable. It contains the
    /// original image.
    fn document_file(&self) -> Result<Vec<u8>, OutputError> {
        let original = self.picture.cropped(self.picture.area());
        let scale = self.picture.scale();
        let png = encode(original, Encoding::Png, scale)?;
        let contents = Contents {
            scale,
            state: self.state.clone(),
        };
        Ok(write_file(&contents, &png)?)
    }

    /// Returns an editable copy in which the hidden parts are missing. The
    /// redactions are a part of its image, and the image ends at the crop.
    #[must_use]
    pub fn without_hidden_content(&self) -> Self {
        let (image, state) = Composer::new().without_hidden_content(
            &self.state,
            &self.picture,
            &CoreTextShaper::new(),
        );
        Self {
            picture: Picture::new(image, self.picture.scale()),
            state,
            resolution: self.resolution,
        }
    }

    /// Returns whether an editable document would contain the hidden part of a
    /// text at the edge.
    pub fn has_cut_text(&self) -> bool {
        self.state
            .has_cut_text(self.picture.size(), &CoreTextShaper::new())
    }

    /// Writes the document to `file`. The extension selects the format.
    pub fn save(&self, file: &Path) -> Result<(), OutputError> {
        let content = if is_document(file) {
            self.document_file()?
        } else {
            let extension = file
                .extension()
                .map(|extension| extension.to_string_lossy().into_owned())
                .unwrap_or_default();
            let format = FileFormat::from_extension(&extension)
                .ok_or(OutputError::UnknownExtension(extension))?;
            self.image_file(format)?
        };
        write_atomically(file, &content)?;
        Ok(())
    }

    /// Writes an image to a new file in `folder` and returns its path. The file
    /// never replaces another one.
    pub fn save_new(
        &self,
        folder: &Path,
        name: &str,
        format: FileFormat,
    ) -> Result<PathBuf, OutputError> {
        let content = self.image_file(format)?;
        let file = create_new_file(folder, name, format.extension())?;
        write_atomically(&file, &content).inspect_err(|_| {
            // The first error is more important than the empty file.
            let _ = std::fs::remove_file(&file);
        })?;
        Ok(file)
    }
}

/// Creates an empty file with an unused name. Two screenshots in the same second
/// therefore get different names.
fn create_new_file(folder: &Path, name: &str, extension: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let mut names = numbered_names(name, extension);
    loop {
        let file = folder.join(names.next().unwrap_or_default());
        match File::create_new(&file) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            result => return result.map(|_| file),
        }
    }
}

/// Returns `name.extension`, `name 2.extension`, `name 3.extension`, and so on.
fn numbered_names(name: &str, extension: &str) -> impl Iterator<Item = String> {
    std::iter::once(format!("{name}.{extension}"))
        .chain((2..).map(move |number| format!("{name} {number}.{extension}")))
}

/// Adds `extension` to the name from a dialog unless the name already has a
/// known extension. The end of a time or of a version is not an extension.
///
/// The dialog did not ask about the longer name, so the result never exists.
pub fn with_known_extension(file: PathBuf, extension: &str) -> PathBuf {
    let has_known_extension = is_document(&file)
        || file
            .extension()
            .is_some_and(|known| FileFormat::from_extension(&known.to_string_lossy()).is_some());
    if has_known_extension {
        return file;
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    numbered_names(&name, extension)
        .map(|name| file.with_file_name(name))
        .find(|file| !file.exists())
        .unwrap_or_else(|| file.clone())
}

/// Returns whether the file is an editable document. Such a file contains the
/// original image.
pub fn is_document(file: &Path) -> bool {
    file.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(DOCUMENT_EXTENSION))
}

/// Returns whether both paths lead to the same existing file.
pub fn is_same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Replaces a file. A failure does not damage the old file.
fn write_atomically(file: &Path, content: &[u8]) -> io::Result<()> {
    /// Two threads can write the same file.
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let folder = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let mut name = file.file_name().unwrap_or_default().to_owned();
    let number = COUNTER.fetch_add(1, Ordering::Relaxed);
    name.push(format!(".{}-{number}.partial", std::process::id()));
    let partial = folder.join(name);
    std::fs::write(&partial, content)
        .and_then(|()| std::fs::rename(&partial, file))
        .inspect_err(|_| {
            // The first error is more important than the leftover file.
            let _ = std::fs::remove_file(&partial);
        })
}

/// Reads an image or a document.
pub fn load(file: &Path) -> Result<(Picture, State), OutputError> {
    let content = std::fs::read(file)?;
    if is_document(file) {
        let (contents, png) = read_file(&content)?;
        let (bitmap, _) = decode(png)?;
        return Ok((Picture::new(bitmap, contents.scale), contents.state));
    }
    let (bitmap, scale) = decode(&content)?;
    Ok((Picture::new(bitmap, scale), State::default()))
}

/// Returns a new file name with the current time, like the screenshot function
/// of macOS.
pub fn file_name(now: &ZonedDateTime) -> String {
    format!("Shots {}", now.strftime("%Y-%m-%d at %H.%M.%S"))
}

/// Copies the image to the clipboard.
pub fn copy(job: Job, cx: &App) -> Task<Result<(), OutputError>> {
    let file = cx.background_spawn(async move { job.image_file(FileFormat::Png) });
    cx.spawn(async move |cx| {
        let image = Image::from_bytes(ImageFormat::Png, file.await?);
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&image)));
        Ok(())
    })
}

/// A file for a drag to another app.
///
/// The app creates the file while the user starts to move the pointer.
#[derive(Debug)]
pub struct DragFile(mpsc::Receiver<Result<PathBuf, OutputError>>);

impl DragFile {
    /// Starts to create the file.
    pub fn create(job: Job, format: FileFormat, cx: &App) -> Self {
        let (sender, receiver) = mpsc::channel();
        cx.background_spawn(async move {
            // The receiver is gone if the user released the pointer.
            let _ = sender.send(write_drag_file(&job, format));
        })
        .detach();
        Self(receiver)
    }

    /// Waits for the file. macOS needs the path when the pointer leaves the
    /// window.
    pub fn wait(&self) -> Option<PathBuf> {
        match self.0.recv_timeout(DRAG_TIMEOUT) {
            Ok(Ok(file)) => Some(file),
            Ok(Err(error)) => {
                log::error!("The dragged file is not available: {error}");
                None
            }
            Err(error) => {
                log::error!("The dragged file is not ready: {error}");
                None
            }
        }
    }
}

fn write_drag_file(job: &Job, format: FileFormat) -> Result<PathBuf, OutputError> {
    job.save_new(&drag_folder(), &file_name(&ZonedDateTime::now()), format)
}

fn drag_folder() -> PathBuf {
    std::env::temp_dir().join(DRAG_FOLDER)
}

/// Removes the dragged files of the last start.
pub fn remove_drag_files() {
    match std::fs::remove_dir_all(drag_folder()) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            log::warn!("The dragged files stay on the disk: {error}");
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use shots_document::{Annotation, AnnotationId, Color, Method, Shape, Style, point, rect};

    use super::*;

    /// A secret color that must not be in an exported file.
    const SECRET: [u8; 4] = [11, 222, 33, 255];

    fn job(resolution: Resolution) -> Job {
        let redaction = Annotation {
            id: AnnotationId(1),
            shape: Shape::Redaction {
                area: rect(0., 0., 40., 20.),
                method: Method::Cover,
            },
            style: Style {
                color: Color::BLACK,
                width: 4.,
                filled: false,
                outlined: false,
                shadow: false,
            },
        };
        Job {
            picture: Picture::new(Bitmap::filled(40, 20, SECRET), 2.),
            state: State {
                annotations: vec![Arc::new(redaction)],
                ..State::default()
            },
            resolution,
        }
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("shots-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn an_image_file_does_not_contain_redacted_pixels() {
        let file = job(Resolution::Full).image_file(FileFormat::Png).unwrap();
        let (image, scale) = decode(&file).unwrap();
        assert_eq!((image.width(), image.height(), scale), (40, 20, 2.));
        assert!(image.bytes().chunks(4).all(|pixel| pixel == [0, 0, 0, 255]));
    }

    #[test]
    fn the_smaller_resolution_has_one_pixel_for_each_point() {
        let file = job(Resolution::Points).image_file(FileFormat::Png).unwrap();
        let (image, scale) = decode(&file).unwrap();
        assert_eq!((image.width(), image.height(), scale), (20, 10, 1.));
    }

    #[test]
    fn a_document_stays_editable() {
        let folder = folder("document");
        let file = folder.join("test.SHOTS");
        let job = job(Resolution::Points);
        job.save(&file).unwrap();
        let (picture, state) = load(&file).unwrap();
        assert_eq!(state, job.state);
        assert_eq!(picture.scale(), 2.);
        assert_eq!(picture.pixel(5, 5), Some(SECRET));
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn annotation(id: u64, shape: Shape) -> Arc<Annotation> {
        let style = Style {
            color: Color::WHITE,
            ..job(Resolution::Full).state.annotations[0].style
        };
        Arc::new(Annotation {
            id: AnnotationId(id),
            shape,
            style,
        })
    }

    fn text(id: u64, x: f32, content: &str) -> Arc<Annotation> {
        annotation(
            id,
            Shape::Text {
                origin: point(x, 32.),
                text: content.into(),
            },
        )
    }

    #[test]
    fn a_copy_without_the_hidden_content_has_no_original_pixels() {
        let folder = folder("clean");
        let file = folder.join("clean.shots");
        // Every row has the secret color outside the crop and in the redaction.
        let mut bitmap = Bitmap::filled(200, 100, SECRET);
        for (index, pixel) in bitmap.bytes_mut().chunks_mut(4).enumerate() {
            let (x, y) = (index % 200, index / 200);
            let is_public = (50..150).contains(&x) && (20..80).contains(&y);
            let is_redacted = (60..90).contains(&x) && (30..50).contains(&y);
            if is_public && !is_redacted {
                pixel.copy_from_slice(&[200, x as u8, y as u8, 255]);
            }
        }
        let redaction = Shape::Redaction {
            area: rect(60., 30., 30., 20.),
            method: Method::Cover,
        };
        let job = Job {
            picture: Picture::new(bitmap, 2.),
            state: State {
                annotations: vec![
                    annotation(1, redaction),
                    text(2, 100., "public"),
                    text(3, 170., "confidential"),
                ],
                crop: Some(rect(50., 20., 100., 60.)),
                ..State::default()
            },
            resolution: Resolution::Full,
        };
        let copy = job.without_hidden_content();
        copy.save(&file).unwrap();

        let content = std::fs::read(&file).unwrap();
        let has = |text: &str| {
            content
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        };
        assert!(has("public") && !has("confidential") && !has("Redaction"));
        let (picture, state) = load(&file).unwrap();
        assert_eq!((picture.width(), picture.height()), (100, 60));
        assert_eq!(picture.scale(), 2.);
        assert!(picture.bytes().chunks(4).all(|pixel| pixel != SECRET));
        assert_eq!(picture.pixel(15, 15), Some(Color::WHITE.to_bgra()));
        // The other annotations are still objects at the same place.
        let [annotation] = state.annotations.as_slice() else {
            panic!("the copy has one annotation: {state:?}");
        };
        let moved =
            matches!(annotation.shape, Shape::Text { origin, .. } if origin == point(50., 12.));
        assert!(moved, "{annotation:?}");
        assert_eq!(state.crop, None);
        // Both documents create the same image.
        let copy = Job {
            picture,
            state,
            ..job.clone()
        };
        assert_eq!(
            copy.render().unwrap().0.bytes(),
            job.render().unwrap().0.bytes()
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_extension_selects_the_file_format() {
        let folder = folder("formats");
        for (name, start) in [
            ("a.png", &b"\x89PNG"[..]),
            ("a.JPG", b"\xFF\xD8"),
            ("a.pdf", b"%PDF"),
        ] {
            let file = folder.join(name);
            job(Resolution::Full).save(&file).unwrap();
            assert!(std::fs::read(&file).unwrap().starts_with(start), "{name}");
        }
        let result = job(Resolution::Full).save(&folder.join("a.txt"));
        assert!(matches!(result, Err(OutputError::UnknownExtension(_))));
        let names = std::fs::read_dir(&folder).unwrap().count();
        assert_eq!(names, 3, "a failure leaves no file");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_new_file_never_replaces_another_one() {
        let folder = folder("names");
        let job = job(Resolution::Full);
        let mut files: Vec<PathBuf> = std::thread::scope(|scope| {
            let save = || job.save_new(&folder, "a", FileFormat::Png).unwrap();
            let threads: Vec<_> = (0..3).map(|_| scope.spawn(save)).collect();
            let results = threads.into_iter().map(|thread| thread.join().unwrap());
            results.collect()
        });
        files.sort();
        let names = ["a 2.png", "a 3.png", "a.png"];
        assert_eq!(files, names.map(|name| folder.join(name)));
        for file in files {
            assert!(load(&file).is_ok(), "{}", file.display());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_a_known_extension_selects_the_format() {
        let folder = folder("extension");
        std::fs::write(folder.join("Used 1.0.png"), "").unwrap();
        for (name, expected) in [
            ("a.jpg", "a.jpg"),
            ("a.SHOTS", "a.SHOTS"),
            ("a", "a.png"),
            (
                "Shots 2026-12-28 at 19.04.05",
                "Shots 2026-12-28 at 19.04.05.png",
            ),
            ("Release 1.2", "Release 1.2.png"),
            ("Used 1.0", "Used 1.0 2.png"),
        ] {
            let file = with_known_extension(folder.join(name), "png");
            assert_eq!(file, folder.join(expected));
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn several_threads_can_replace_the_same_file() {
        let folder = folder("replace");
        let file = folder.join("a.png");
        let job = job(Resolution::Full);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| (0..10).for_each(|_| job.save(&file).unwrap()));
            }
        });
        assert!(load(&file).is_ok());
        let names = std::fs::read_dir(&folder).unwrap().count();
        assert_eq!(names, 1, "no temporary file stays");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_file_name_contains_the_time() {
        let time: ZonedDateTime = "2026-12-28T19:04:05[Asia/Tokyo]".parse().unwrap();
        assert_eq!(file_name(&time), "Shots 2026-12-28 at 19.04.05");
    }
}
