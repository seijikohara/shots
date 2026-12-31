//! The errors of this crate.

/// Explains why a function of macOS failed.
#[derive(Clone, Debug, thiserror::Error)]
pub enum Error {
    /// The user did not allow the app to record the screen.
    #[error("Shots needs the permission to record the screen")]
    NoScreenAccess,
    /// ScreenCaptureKit returned an error.
    #[error("the capture failed: {0}")]
    Capture(String),
    /// The list of apps does not contain this app, so the app cannot exclude its
    /// own windows from a picture.
    #[error("macOS did not list Shots, so the image could contain its windows. Try again")]
    NotListed,
    /// The window does not exist any more.
    #[error("the window is not available any more")]
    NoWindow,
    /// The image has too many pixels.
    #[error("the image is too large")]
    TooLarge,
    /// The image has no pixels.
    #[error("the image is empty")]
    Empty,
    /// The data has a format that macOS cannot read.
    #[error("the file is not a readable image")]
    UnreadableImage,
    /// The image is not convertible to the file format.
    #[error("the image is not convertible to the file format {0}")]
    Encoding(&'static str),
    /// Vision returned an error.
    #[error("the text recognition failed: {0}")]
    Recognition(String),
    /// The change of the login item failed.
    #[error("the login item did not change: {0}")]
    LoginItem(String),
}
