//! The menu of the app in the menu bar of macOS.

use std::fmt;

use objc2::{
    DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject},
    sel,
};
use objc2_app_kit::{
    NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::NSString;

use crate::Shortcut;

/// A line of the menu.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuEntry {
    /// A command.
    Command {
        /// The text.
        title: String,
        /// The shortcut on the right side.
        shortcut: Option<Shortcut>,
        /// The value for the handler.
        tag: isize,
    },
    /// A line between two groups of commands.
    Separator,
}

struct Handler {
    on_select: Box<dyn Fn(isize)>,
}

define_class!(
    // SAFETY: `NSObject` has no requirements for subclasses, and the class does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShotsMenuTarget"]
    #[ivars = Handler]
    struct MenuTarget;

    impl MenuTarget {
        // SAFETY: AppKit calls an action with the sender as the only argument.
        #[unsafe(method(selectItem:))]
        fn select_item(&self, item: &NSMenuItem) {
            (self.ivars().on_select)(item.tag());
        }
    }
);

impl MenuTarget {
    fn new(main_thread: MainThreadMarker, on_select: Box<dyn Fn(isize)>) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(Handler { on_select });
        // SAFETY: `NSObject` has the initializer `init`.
        unsafe { msg_send![super(this), init] }
    }
}

/// An icon in the menu bar with a menu. The icon disappears when this value is
/// dropped.
pub struct StatusItem {
    item: Retained<NSStatusItem>,
    /// The menu items do not own their target.
    target: Retained<MenuTarget>,
    main_thread: MainThreadMarker,
}

impl StatusItem {
    /// Adds an icon to the menu bar. AppKit calls `on_select` with the tag of
    /// the selected command.
    ///
    /// Returns `None` if the current thread is not the main thread.
    pub fn new(
        symbol: &str,
        description: &str,
        on_select: impl Fn(isize) + 'static,
    ) -> Option<Self> {
        let main_thread = MainThreadMarker::new()?;
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&NSString::from_str(description)),
        );
        if let (Some(button), Some(image)) = (item.button(main_thread), image) {
            // macOS selects the color of a template for the menu bar.
            image.setTemplate(true);
            button.setImage(Some(&image));
        }
        Some(Self {
            item,
            target: MenuTarget::new(main_thread, Box::new(on_select)),
            main_thread,
        })
    }

    /// Replaces the menu.
    pub fn set_menu(&self, entries: &[MenuEntry]) {
        let menu = NSMenu::new(self.main_thread);
        for entry in entries {
            menu.addItem(&self.menu_item(entry));
        }
        self.item.setMenu(Some(&menu));
    }

    /// Shows a text next to the icon. An empty text removes it.
    pub fn set_title(&self, title: &str) {
        if let Some(button) = self.item.button(self.main_thread) {
            button.setTitle(&NSString::from_str(title));
        }
    }

    fn menu_item(&self, entry: &MenuEntry) -> Retained<NSMenuItem> {
        let MenuEntry::Command {
            title,
            shortcut,
            tag,
        } = entry
        else {
            return NSMenuItem::separatorItem(self.main_thread);
        };
        let key = shortcut.map_or_else(String::new, |shortcut| {
            match shortcut.key_label().as_str() {
                "Space" => " ".to_owned(),
                // A menu item cannot show a function key as text.
                label if label.chars().count() > 1 => String::new(),
                label => label.to_lowercase(),
            }
        });
        let target: &AnyObject = &self.target;
        // SAFETY: The target has a method with the selector `selectItem:`, and
        // it lives as long as the menu.
        let item = unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.main_thread),
                &NSString::from_str(title),
                Some(sel!(selectItem:)),
                &NSString::from_str(&key),
            );
            item.setTarget(Some(target));
            item
        };
        if let Some(shortcut) = shortcut {
            item.setKeyEquivalentModifierMask(shortcut.flags());
        }
        item.setTag(*tag);
        item
    }
}

impl Drop for StatusItem {
    fn drop(&mut self) {
        self.item.setMenu(None);
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

impl fmt::Debug for StatusItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("StatusItem").finish_non_exhaustive()
    }
}
