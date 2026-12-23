//! The app icon the user picked. Dusk is the one the app is built with.
use std::path::PathBuf;

use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSImage, NSWorkspace, NSWorkspaceIconCreationOptions};
use objc2_foundation::{NSData, NSString};

pub const NAMES: [&str; 2] = ["dusk", "night"];

/// Shows the icon in the Dock now, and puts it on the app's file so it stays after quitting.
/// Says whether the file could be changed. Has to run on the main thread.
pub fn show(name: &str, bundle: Option<PathBuf>) -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let night = name == "night";
    let image = night
        .then(|| {
            let data = NSData::with_bytes(include_bytes!("../icons/night.png"));
            NSImage::initWithData(NSImage::alloc(), &data)
        })
        .flatten();
    // Without an image the Dock goes back to the built-in icon.
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(image.as_deref()) };
    // An update brings a fresh file, so this is looked at on every start.
    match bundle.filter(|b| b.join("Icon\r").exists() != night) {
        Some(bundle) => NSWorkspace::sharedWorkspace().setIcon_forFile_options(
            image.as_deref(),
            &NSString::from_str(&bundle.to_string_lossy()),
            NSWorkspaceIconCreationOptions(0),
        ),
        None => true,
    }
}
