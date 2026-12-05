//! The real dialogs behind `root::RootPrompts`: a native folder dialog and a
//! small Slint message window. Nothing here can be unit tested (it opens
//! windows); the logic around it lives in `root.rs` and is tested there.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use slint::ComponentHandle;

use crate::root::{BadFolderChoice, PickOutcome, RootPrompts};
use crate::FolderMessageWindow;

/// Title of the native folder dialog.
const PICKER_TITLE: &str = "Choose a Q-CTRL project folder";

/// Native folder dialog through `rfd`, and a message window for a folder that
/// is not a project. Both run before the board window exists.
pub struct DialogPrompts;

impl RootPrompts for DialogPrompts {
    fn pick_folder(&mut self) -> PickOutcome {
        activate_app_for_dialog();
        // `rfd` returns None for a cancel and for a dialog that could not be
        // shown, and cannot tell them apart (ADR-0004), so both are Cancelled.
        match rfd::FileDialog::new().set_title(PICKER_TITLE).pick_folder() {
            Some(folder) => PickOutcome::Chosen(folder),
            None => PickOutcome::Cancelled,
        }
    }

    fn folder_is_not_a_project(&mut self, _folder: &Path, message: &str) -> BadFolderChoice {
        match ask_pick_again_or_quit(message) {
            Ok(choice) => choice,
            Err(reason) => {
                // The message window could not be shown: tell the terminal and quit.
                eprintln!("{} (could not show the message window: {})", message, reason);
                BadFolderChoice::Quit
            }
        }
    }
}

/// macOS: make Q-CTRL the active app before the first native dialog.
///
/// A bare binary (no .app bundle) starts with the Prohibited activation
/// policy and is never the active app, and `rfd` only switches the policy to
/// Accessory; it never activates the app. Without this the dialog opens but
/// ignores clicks until its title bar is clicked. A Prohibited policy is set
/// to Accessory (no Dock icon) first, then the app is activated. Because the
/// policy is no longer Prohibited, `rfd`'s own policy switch leaves it alone.
/// Must run on the main thread; does nothing on any other thread.
#[cfg(target_os = "macos")]
fn activate_app_for_dialog() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    // Only a Prohibited app is switched, like `rfd` does. On the second dialog
    // (after the message window) the policy is already Regular, set by Slint's
    // window system, and must not be lowered to Accessory.
    if app.activationPolicy() == NSApplicationActivationPolicy::Prohibited {
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
    // `activate()` only exists on macOS 14 and later, and the binary is built
    // for older macOS versions too (the Rust default target), so it would
    // fail with an unrecognised selector there. `activateIgnoringOtherApps`
    // exists everywhere and behaves like `activate()` on macOS 14+.
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
}

/// Other platforms: nothing to do.
#[cfg(not(target_os = "macos"))]
fn activate_app_for_dialog() {}

/// Show the message window and run its own event loop until the user picks
/// "Choose another folder" or "Quit". Closing the window counts as Quit.
/// The window is hidden again before this returns, so the board window can
/// start its own event loop afterwards.
fn ask_pick_again_or_quit(message: &str) -> Result<BadFolderChoice, String> {
    let window = FolderMessageWindow::new().map_err(|e| e.to_string())?;
    window.set_message(message.into());

    let choice = Rc::new(Cell::new(BadFolderChoice::Quit));

    {
        let choice = choice.clone();
        let weak = window.as_weak();
        window.on_choose_another(move || {
            choice.set(BadFolderChoice::PickAgain);
            if let Some(window) = weak.upgrade() {
                let _ = window.hide();
            }
        });
    }
    {
        let choice = choice.clone();
        let weak = window.as_weak();
        window.on_quit(move || {
            choice.set(BadFolderChoice::Quit);
            if let Some(window) = weak.upgrade() {
                let _ = window.hide();
            }
        });
    }

    window.run().map_err(|e| e.to_string())?;
    Ok(choice.get())
}
