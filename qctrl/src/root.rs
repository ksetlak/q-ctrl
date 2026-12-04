//! Finding the project Q-CTRL works on. Kept apart from `main.rs` so it can be
//! tested without opening the window.

use std::fs::File;
use std::path::{Path, PathBuf};

/// The folder Q-CTRL was started from, the same way `git` or `just` work. The
/// binary itself can live anywhere: on PATH, in Downloads, or at the project
/// root. This can fail (for example if the folder was deleted), so it is a
/// `Result`; `resolve_root` handles the error by asking for a folder.
pub fn working_dir() -> std::io::Result<PathBuf> {
    std::env::current_dir()
}

/// A Scaffold project has a `backlog/items/` folder at its root.
pub fn is_project(root: &Path) -> bool {
    root.join("backlog").join("items").is_dir()
}

/// The message shown when a chosen folder is not a Scaffold project.
pub fn not_a_project_message(folder: &Path) -> String {
    format!(
        "{} is not a Q-CTRL project folder. The folder must contain backlog/items/.",
        folder.display()
    )
}

/// What the folder picker reports back.
///
/// There is no "no dialog available" case: the dialog library cannot tell a
/// failed dialog from a cancelled one (ADR-0004), so both are `Cancelled`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickOutcome {
    /// The user chose a folder.
    Chosen(PathBuf),
    /// Nothing was chosen: the dialog was cancelled or could not be shown.
    Cancelled,
}

/// What the user decides after a chosen folder turned out not to be a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadFolderChoice {
    PickAgain,
    Quit,
}

/// The two interactive steps of root resolution, injected so the logic can be
/// tested without a window.
pub trait RootPrompts {
    /// Ask the user to choose a folder.
    fn pick_folder(&mut self) -> PickOutcome;

    /// Tell the user `folder` is not a project (`message` says why) and ask
    /// whether to pick again or quit.
    fn folder_is_not_a_project(&mut self, folder: &Path, message: &str) -> BadFolderChoice;
}

/// Exit code for a deliberate, clean quit (nothing chosen, or quit from the
/// message view).
pub const EXIT_CLEAN: i32 = 0;

/// The one line printed on stderr when no folder was chosen (ADR-0004,
/// Decision 2). Informational, not an error: a cancel and a dialog that could
/// not be shown look the same.
pub const NO_FOLDER_CHOSEN_MESSAGE: &str = "qctrl: no folder chosen, exiting.";

/// The result of resolving the project root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootOutcome {
    /// The final project root. It always satisfies `is_project`.
    Project(PathBuf),
    /// Quit now with `code`. If `message` is set, print it as one line on stderr.
    Quit { code: i32, message: Option<String> },
}

/// Work out which project to open.
///
/// A working directory that is a project is used as is and `prompts` is never
/// touched. Anything else (not a project, or the working directory could not be
/// read) asks the user to pick a folder. There is no walking up to parent
/// folders and no special case for `/` or the home folder.
pub fn resolve_root(working_dir: std::io::Result<PathBuf>, prompts: &mut dyn RootPrompts) -> RootOutcome {
    if let Ok(dir) = working_dir {
        if is_project(&dir) {
            return RootOutcome::Project(dir);
        }
    }

    loop {
        match prompts.pick_folder() {
            PickOutcome::Cancelled => {
                return RootOutcome::Quit {
                    code: EXIT_CLEAN,
                    message: Some(NO_FOLDER_CHOSEN_MESSAGE.to_string()),
                };
            }
            PickOutcome::Chosen(folder) => {
                if is_project(&folder) {
                    return RootOutcome::Project(folder);
                }
                let message = not_a_project_message(&folder);
                match prompts.folder_is_not_a_project(&folder, &message) {
                    BadFolderChoice::PickAgain => continue,
                    BadFolderChoice::Quit => {
                        return RootOutcome::Quit { code: EXIT_CLEAN, message: None };
                    }
                }
            }
        }
    }
}

/// Open the debug log (`qctrl-debug.log` in the project root), but only inside
/// a Scaffold project, so Q-CTRL never leaves a log in a random folder.
/// Returns `None` outside a project, or if the file can't be opened.
pub fn open_debug_log(root: &Path) -> Option<File> {
    if !is_project(root) {
        return None;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("qctrl-debug.log"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("qctrl-root-test-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_folder_with_backlog_items_is_a_project() {
        let dir = temp_dir("project");
        fs::create_dir_all(dir.join("backlog").join("items")).unwrap();
        assert!(is_project(&dir));
    }

    #[test]
    fn an_empty_folder_is_not_a_project() {
        let dir = temp_dir("empty");
        assert!(!is_project(&dir));
    }

    #[test]
    fn a_backlog_folder_without_items_is_not_a_project() {
        let dir = temp_dir("no-items");
        fs::create_dir_all(dir.join("backlog")).unwrap();
        assert!(!is_project(&dir));
    }

    #[test]
    fn a_file_named_items_does_not_count() {
        let dir = temp_dir("file-items");
        fs::create_dir_all(dir.join("backlog")).unwrap();
        fs::write(dir.join("backlog").join("items"), "not a folder").unwrap();
        assert!(!is_project(&dir));
    }

    #[test]
    fn a_subfolder_of_a_project_is_not_the_project() {
        // Like running from docs/ instead of the root: no walking up.
        let dir = temp_dir("subfolder");
        fs::create_dir_all(dir.join("backlog").join("items")).unwrap();
        fs::create_dir_all(dir.join("docs")).unwrap();
        assert!(!is_project(&dir.join("docs")));
    }

    #[test]
    fn a_missing_folder_is_not_a_project() {
        let dir = temp_dir("missing");
        assert!(!is_project(&dir.join("does-not-exist")));
    }

    #[test]
    fn the_working_directory_is_read_as_a_result() {
        assert_eq!(working_dir().unwrap(), std::env::current_dir().unwrap());
    }

    #[test]
    fn no_log_is_written_outside_a_project() {
        let dir = temp_dir("no-log");
        assert!(open_debug_log(&dir).is_none());
        assert!(!dir.join("qctrl-debug.log").exists());
    }

    #[test]
    fn the_log_is_written_in_the_project_root() {
        let dir = temp_dir("log");
        fs::create_dir_all(dir.join("backlog").join("items")).unwrap();
        assert!(open_debug_log(&dir).is_some());
        assert!(dir.join("qctrl-debug.log").is_file());
    }

    #[test]
    fn the_message_names_the_folder_and_the_fix() {
        let dir = temp_dir("message");
        let msg = not_a_project_message(&dir);
        assert!(msg.contains(&dir.display().to_string()));
        assert!(msg.contains("must contain backlog/items/"));
    }

    /// A scripted stand-in for the dialogs. Records every call.
    struct FakePrompts {
        picks: Vec<PickOutcome>,
        bad_folder_answers: Vec<BadFolderChoice>,
        pick_calls: usize,
        bad_folder_calls: Vec<(PathBuf, String)>,
    }

    impl FakePrompts {
        fn new(picks: Vec<PickOutcome>, bad_folder_answers: Vec<BadFolderChoice>) -> Self {
            FakePrompts { picks, bad_folder_answers, pick_calls: 0, bad_folder_calls: Vec::new() }
        }
    }

    impl RootPrompts for FakePrompts {
        fn pick_folder(&mut self) -> PickOutcome {
            self.pick_calls += 1;
            assert!(!self.picks.is_empty(), "the picker was asked more often than the test scripted");
            self.picks.remove(0)
        }

        fn folder_is_not_a_project(&mut self, folder: &Path, message: &str) -> BadFolderChoice {
            self.bad_folder_calls.push((folder.to_path_buf(), message.to_string()));
            assert!(!self.bad_folder_answers.is_empty(), "the bad-folder step was reached more often than scripted");
            self.bad_folder_answers.remove(0)
        }
    }

    /// The outcome when the picker ends with nothing chosen.
    fn nothing_chosen_quit() -> RootOutcome {
        RootOutcome::Quit { code: EXIT_CLEAN, message: Some(NO_FOLDER_CHOSEN_MESSAGE.to_string()) }
    }

    fn make_project(name: &str) -> PathBuf {
        let dir = temp_dir(name);
        fs::create_dir_all(dir.join("backlog").join("items")).unwrap();
        dir
    }

    #[test]
    fn a_project_working_directory_is_used_without_asking() {
        let cwd = make_project("resolve-cwd-project");
        let mut prompts = FakePrompts::new(vec![], vec![]);
        let outcome = resolve_root(Ok(cwd.clone()), &mut prompts);
        assert_eq!(outcome, RootOutcome::Project(cwd));
        assert_eq!(prompts.pick_calls, 0);
        assert!(prompts.bad_folder_calls.is_empty());
    }

    #[test]
    fn a_working_directory_that_is_not_a_project_asks_for_a_folder() {
        let cwd = temp_dir("resolve-cwd-plain");
        let chosen = make_project("resolve-chosen-after-plain");
        let mut prompts = FakePrompts::new(vec![PickOutcome::Chosen(chosen.clone())], vec![]);
        let outcome = resolve_root(Ok(cwd), &mut prompts);
        assert_eq!(outcome, RootOutcome::Project(chosen));
        assert_eq!(prompts.pick_calls, 1);
    }

    #[test]
    fn a_subfolder_of_a_project_as_working_directory_still_asks() {
        // No walking up to the parent project.
        let project = make_project("resolve-subfolder");
        let sub = project.join("docs");
        fs::create_dir_all(&sub).unwrap();
        let mut prompts = FakePrompts::new(vec![PickOutcome::Cancelled], vec![]);
        let outcome = resolve_root(Ok(sub), &mut prompts);
        assert_eq!(outcome, nothing_chosen_quit());
        assert_eq!(prompts.pick_calls, 1);
    }

    #[test]
    fn an_unreadable_working_directory_asks_for_a_folder() {
        let chosen = make_project("resolve-chosen-after-error");
        let err = std::io::Error::new(std::io::ErrorKind::NotFound, "gone");
        let mut prompts = FakePrompts::new(vec![PickOutcome::Chosen(chosen.clone())], vec![]);
        let outcome = resolve_root(Err(err), &mut prompts);
        assert_eq!(outcome, RootOutcome::Project(chosen));
        assert_eq!(prompts.pick_calls, 1);
    }

    #[test]
    fn cancelling_the_picker_exits_zero_with_the_one_line_message() {
        let cwd = temp_dir("resolve-cancel");
        let mut prompts = FakePrompts::new(vec![PickOutcome::Cancelled], vec![]);
        let outcome = resolve_root(Ok(cwd), &mut prompts);
        match outcome {
            RootOutcome::Quit { code, message } => {
                assert_eq!(code, 0);
                assert_eq!(message.as_deref(), Some(NO_FOLDER_CHOSEN_MESSAGE));
            }
            other => panic!("expected a quit, got {:?}", other),
        }
    }

    #[test]
    fn the_no_folder_message_is_exactly_one_informational_line() {
        let msg = NO_FOLDER_CHOSEN_MESSAGE;
        assert!(!msg.is_empty());
        assert!(!msg.contains('\n') && !msg.contains('\r'));
        assert_eq!(msg, msg.trim());
        assert_eq!(msg, "qctrl: no folder chosen, exiting.");
        // Not worded as an error.
        assert!(!msg.to_lowercase().contains("error"));
        assert!(!msg.to_lowercase().contains("fail"));
    }

    #[test]
    fn quitting_from_the_bad_folder_step_exits_zero_without_the_message() {
        let cwd = temp_dir("resolve-bad-quit-silent-cwd");
        let bad = temp_dir("resolve-bad-quit-silent-folder");
        let mut prompts = FakePrompts::new(
            vec![PickOutcome::Chosen(bad)],
            vec![BadFolderChoice::Quit],
        );
        let outcome = resolve_root(Ok(cwd), &mut prompts);
        assert_eq!(outcome, RootOutcome::Quit { code: 0, message: None });
    }

    #[test]
    fn an_unreadable_working_directory_then_cancel_exits_zero_with_the_message() {
        let err = std::io::Error::new(std::io::ErrorKind::NotFound, "gone");
        let mut prompts = FakePrompts::new(vec![PickOutcome::Cancelled], vec![]);
        let outcome = resolve_root(Err(err), &mut prompts);
        assert_eq!(outcome, nothing_chosen_quit());
    }

    #[test]
    fn a_chosen_folder_that_is_a_project_is_used() {
        let cwd = temp_dir("resolve-good-cwd");
        let chosen = make_project("resolve-good-chosen");
        let mut prompts = FakePrompts::new(vec![PickOutcome::Chosen(chosen.clone())], vec![]);
        let outcome = resolve_root(Ok(cwd), &mut prompts);
        assert_eq!(outcome, RootOutcome::Project(chosen));
        assert!(prompts.bad_folder_calls.is_empty());
    }

    #[test]
    fn a_bad_folder_is_reported_with_the_reason_then_quit_ends_cleanly() {
        let cwd = temp_dir("resolve-bad-quit-cwd");
        let bad = temp_dir("resolve-bad-quit-folder");
        let mut prompts = FakePrompts::new(
            vec![PickOutcome::Chosen(bad.clone())],
            vec![BadFolderChoice::Quit],
        );
        let outcome = resolve_root(Ok(cwd), &mut prompts);
        assert_eq!(outcome, RootOutcome::Quit { code: EXIT_CLEAN, message: None });
        assert_eq!(prompts.bad_folder_calls.len(), 1);
        let (folder, message) = &prompts.bad_folder_calls[0];
        assert_eq!(folder, &bad);
        assert!(message.contains(&bad.display().to_string()));
        assert!(message.contains("backlog/items/"));
    }

    #[test]
    fn a_bad_folder_then_pick_again_can_end_in_a_project() {
        let cwd = temp_dir("resolve-again-cwd");
        let bad = temp_dir("resolve-again-bad");
        let good = make_project("resolve-again-good");
        let mut prompts = FakePrompts::new(
            vec![PickOutcome::Chosen(bad), PickOutcome::Chosen(good.clone())],
            vec![BadFolderChoice::PickAgain],
        );
        let outcome = resolve_root(Ok(cwd), &mut prompts);
        assert_eq!(outcome, RootOutcome::Project(good));
        assert_eq!(prompts.pick_calls, 2);
        assert_eq!(prompts.bad_folder_calls.len(), 1);
    }

    #[test]
    fn picking_again_can_end_in_a_cancel() {
        let cwd = temp_dir("resolve-again-cancel-cwd");
        let bad = temp_dir("resolve-again-cancel-bad");
        let mut prompts = FakePrompts::new(
            vec![PickOutcome::Chosen(bad), PickOutcome::Cancelled],
            vec![BadFolderChoice::PickAgain],
        );
        let outcome = resolve_root(Ok(cwd), &mut prompts);
        assert_eq!(outcome, nothing_chosen_quit());
        assert_eq!(prompts.pick_calls, 2);
    }

    #[test]
    fn a_parent_of_a_project_is_not_accepted_when_chosen() {
        // The folder must hold backlog/items/ itself. No walking up or down.
        let project = make_project("resolve-parent");
        let parent = project.parent().unwrap().to_path_buf();
        assert!(!is_project(&parent));
        let cwd = temp_dir("resolve-parent-cwd");
        let mut prompts = FakePrompts::new(
            vec![PickOutcome::Chosen(parent.clone())],
            vec![BadFolderChoice::Quit],
        );
        let outcome = resolve_root(Ok(cwd), &mut prompts);
        assert_eq!(outcome, RootOutcome::Quit { code: EXIT_CLEAN, message: None });
        assert_eq!(prompts.bad_folder_calls[0].0, parent);
    }
}
