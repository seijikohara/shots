//! Icons that are part of the executable.

use std::borrow::Cow;

use gpui_kit::{
    AssetSource, SharedString,
    assets::{Assets as ComponentAssets, IconNamed},
};
use shots_document::Tool;

/// Defines the icons and the files that contain them.
macro_rules! icons {
    ($($name:ident => $file:literal),+ $(,)?) => {
        /// An icon of the user interface.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum IconName {
            $($name),+
        }

        impl IconName {
            const FILES: &[(&str, &[u8])] = &[
                $(($file, include_bytes!(concat!("../assets/", $file)))),+
            ];
        }

        impl IconNamed for IconName {
            fn path(self) -> SharedString {
                match self {
                    $(Self::$name => $file.into()),+
                }
            }
        }
    };
}

icons! {
    Arrow => "icons/arrow.svg",
    Back => "icons/back.svg",
    Backdrop => "icons/backdrop.svg",
    Check => "icons/check.svg",
    Close => "icons/close.svg",
    Copy => "icons/copy.svg",
    Corners => "icons/corners.svg",
    Crop => "icons/crop.svg",
    Ellipse => "icons/ellipse.svg",
    Fill => "icons/fill.svg",
    Folder => "icons/folder.svg",
    Front => "icons/front.svg",
    Grip => "icons/grip.svg",
    Highlighter => "icons/highlighter.svg",
    Line => "icons/line.svg",
    Minus => "icons/minus.svg",
    Number => "icons/number.svg",
    Outline => "icons/outline.svg",
    Pen => "icons/pen.svg",
    Pin => "icons/pin.svg",
    Plus => "icons/plus.svg",
    Rectangle => "icons/rectangle.svg",
    Redact => "icons/redact.svg",
    Redo => "icons/redo.svg",
    Save => "icons/save.svg",
    Scan => "icons/scan.svg",
    Select => "icons/select.svg",
    Shadow => "icons/shadow.svg",
    Shield => "icons/shield.svg",
    Spotlight => "icons/spotlight.svg",
    Stamp => "icons/stamp.svg",
    Text => "icons/text.svg",
    Trash => "icons/trash.svg",
    Undo => "icons/undo.svg",
}

impl IconName {
    /// Returns the icon of a tool.
    pub const fn of_tool(tool: Tool) -> Self {
        match tool {
            Tool::Select => Self::Select,
            Tool::Crop => Self::Crop,
            Tool::Arrow => Self::Arrow,
            Tool::Line => Self::Line,
            Tool::Rectangle => Self::Rectangle,
            Tool::Ellipse => Self::Ellipse,
            Tool::Pen => Self::Pen,
            Tool::Highlighter => Self::Highlighter,
            Tool::Text => Self::Text,
            Tool::Number => Self::Number,
            Tool::Stamp => Self::Stamp,
            Tool::Spotlight => Self::Spotlight,
            Tool::Redact => Self::Redact,
            Tool::Backdrop => Self::Backdrop,
        }
    }
}

/// The icons of the app and of the components.
#[derive(Clone, Copy, Debug)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        match IconName::FILES.iter().find(|(file, _)| *file == path) {
            Some(&(_, content)) => Ok(Some(Cow::Borrowed(content))),
            None => ComponentAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let own = IconName::FILES.iter().map(|&(file, _)| file);
        let mut files: Vec<SharedString> = own
            .filter(|file| file.starts_with(path))
            .map(SharedString::from)
            .collect();
        for file in ComponentAssets.list(path)? {
            if !files.contains(&file) {
                files.push(file);
            }
        }
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_executable_contains_the_icons_of_the_app_and_of_the_components() {
        let component_icon = gpui_kit::assets::IconName::ChevronRight.path();
        assert!(
            IconName::FILES
                .iter()
                .all(|(file, _)| component_icon != *file)
        );
        for file in Assets.list("icons/").unwrap() {
            let content = Assets.load(&file).unwrap();
            let content = String::from_utf8(content.unwrap().into_owned()).unwrap();
            assert!(content.contains("<svg"), "{file}");
        }
        assert!(Assets.load(&component_icon).unwrap().is_some());
    }
}
