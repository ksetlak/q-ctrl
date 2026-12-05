//! The real dialogs behind `root::RootPrompts`: a native folder dialog and a
//! small Slint message window. Nothing here can be unit tested (it opens
//! windows); the logic around it lives in `root.rs` and is tested there.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "macos")]
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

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
        // Held until the dialog has returned; dropping it marks the dialog closed.
        let _dialog_open = activate_app_for_dialog();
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
/// policy and is never the active app, and `rfd` never activates the app.
/// Without this the dialog opens but ignores clicks until its title bar is
/// clicked. A Prohibited or Accessory policy is set to Regular first (the
/// same policy Slint sets for the board window later, so a Dock icon shows
/// during the dialog), and a Regular policy is never lowered. Because the
/// policy is no longer Prohibited, `rfd`'s own policy switch leaves it alone.
/// Then the app is activated.
///
/// When the program is double-clicked in Finder, Terminal is launched and
/// brought to the front at the same moment, and it can take the activation
/// back after this call. `rfd` blocks the main thread inside the dialog, so
/// a short-lived helper thread asks the main queue, about 300 ms, 800 ms and
/// 1500 ms after the dialog is requested, to activate the app again and make
/// the dialog the key window, if it is still open and not already. The
/// helper never calls AppKit itself.
///
/// Call this on the main thread, then keep the returned value alive until
/// the dialog has returned. Dropping it marks the dialog closed and stops
/// the helper thread within one short sleep. Off the main thread this does
/// nothing.
#[cfg(target_os = "macos")]
fn activate_app_for_dialog() -> DialogOpenGuard {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    let open = Arc::new(AtomicBool::new(false));
    let guard = DialogOpenGuard(Arc::clone(&open));

    let Some(mtm) = MainThreadMarker::new() else {
        return guard;
    };
    let app = NSApplication::sharedApplication(mtm);
    // Never lower a Regular policy: on the second dialog (after the message
    // window) Slint's window system has already made the app Regular.
    if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    }
    // `activate()` only exists on macOS 14 and later, and the binary is built
    // for older macOS versions too (the Rust default target), so it would
    // fail with an unrecognised selector there. `activateIgnoringOtherApps`
    // exists everywhere and behaves like `activate()` on macOS 14+.
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);

    // The flag is set here, on the main thread, before the dialog is shown;
    // the guard clears it on the main thread when the dialog has returned.
    open.store(true, Ordering::SeqCst);
    // Best effort: if the thread cannot be started, only the re-activation is lost.
    let _ = std::thread::Builder::new()
        .name("qctrl-dialog-focus".into())
        .spawn(move || run_focus_helper(&open));
    guard
}

/// Marks the native dialog as open for as long as it is alive.
#[cfg(target_os = "macos")]
struct DialogOpenGuard(Arc<AtomicBool>);

#[cfg(target_os = "macos")]
impl Drop for DialogOpenGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Helper thread body: waits, and at about 300 ms, 800 ms and 1500 ms asks
/// the main queue to re-activate the dialog. Sleeps in 50 ms steps and ends
/// as soon as the dialog is closed.
#[cfg(target_os = "macos")]
fn run_focus_helper(open: &Arc<AtomicBool>) {
    use dispatch2::DispatchQueue;

    const STEP: Duration = Duration::from_millis(50);
    let start = Instant::now();
    for delay_ms in [300, 800, 1500] {
        let due = Duration::from_millis(delay_ms);
        while start.elapsed() < due {
            if !open.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(STEP.min(due.saturating_sub(start.elapsed())));
        }
        if !open.load(Ordering::SeqCst) {
            return;
        }
        let open = Arc::clone(open);
        // AppKit only runs on the main thread, so the work goes to the main queue.
        DispatchQueue::main().exec_async(move || reactivate_open_dialog(&open));
    }
}

/// Runs on the main thread, from the main queue. Checks the flag again
/// there: it is cleared on the main thread too, so a block that runs after
/// the dialog has closed does nothing.
#[cfg(target_os = "macos")]
fn reactivate_open_dialog(open: &AtomicBool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    if !open.load(Ordering::SeqCst) {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    if !app.isActive() {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
    if let Some(panel) = app.modalWindow() {
        if !panel.isKeyWindow() {
            panel.makeKeyAndOrderFront(None);
        }
    }
}

/// Other platforms: nothing to do.
#[cfg(not(target_os = "macos"))]
struct DialogOpenGuard;

#[cfg(not(target_os = "macos"))]
fn activate_app_for_dialog() -> DialogOpenGuard {
    DialogOpenGuard
}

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
