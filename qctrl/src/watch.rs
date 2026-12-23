//! Watching the backlog files for changes made outside the app (SB-028, ADR-0003).
//!
//! Three small pieces, none of which touches Slint:
//!
//! - `Filter` decides which file events matter (ticket files and the milestone file).
//! - `Debouncer` turns a burst of events into one signal after a quiet window.
//! - `Snapshot` is what the board shows. Comparing a freshly read snapshot with the
//!   one on screen is how the app's own writes are told apart from outside changes:
//!   after an own write the app reloads at once, so the watcher's later reload finds
//!   nothing new and repaints nothing.
//!
//! `start` ties them together: a `notify` watcher feeds a channel, a thread debounces
//! it and calls `on_change`. If the watcher cannot start, a poller feeds the same channel.

use crate::milestones::{self, MilestoneEntry};
use crate::ticket::{self, Ticket, UnreadableFile};
use log::{debug, info, warn};
use notify::{EventKind, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// How long the files must stay quiet before one reload is triggered.
pub const QUIET_WINDOW: Duration = Duration::from_millis(300);
/// How often the fallback poller looks at the files.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

// ---------------------------------------------------------------------------
// What the board shows
// ---------------------------------------------------------------------------

/// Everything the board is built from: the tickets, the files that could not be
/// shown as tickets, and the milestone list.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub tickets: Vec<Ticket>,
    pub unreadable: Vec<UnreadableFile>,
    pub milestones: Vec<MilestoneEntry>,
}

impl Snapshot {
    /// Read the items folder and the milestone file as they are on disk now. A file
    /// that is half-written or malformed does not fail the read: it comes back
    /// flagged or unreadable and is logged, and the next valid change replaces it.
    pub fn read(items_dir: &Path, milestones_path: &Path) -> Snapshot {
        let loaded = ticket::load_all(items_dir);
        Snapshot {
            tickets: loaded.tickets,
            unreadable: loaded.unreadable,
            milestones: milestones::read_file(milestones_path),
        }
    }
}

/// True when `loaded` differs from what is on screen, or nothing is on screen yet.
/// Equal snapshots mean there is nothing to repaint, which is what keeps the
/// app's own writes from causing a flicker or a reload loop.
pub fn needs_repaint(shown: Option<&Snapshot>, loaded: &Snapshot) -> bool {
    shown != Some(loaded)
}

// ---------------------------------------------------------------------------
// Debounce
// ---------------------------------------------------------------------------

/// Collapses a burst of events into one. Time is passed in, so tests don't sleep.
#[derive(Debug)]
pub struct Debouncer {
    quiet: Duration,
    last_event: Option<Instant>,
}

impl Debouncer {
    pub fn new(quiet: Duration) -> Self {
        Debouncer { quiet, last_event: None }
    }

    /// Record an event. Every event restarts the quiet window.
    pub fn event(&mut self, now: Instant) {
        self.last_event = Some(now);
    }

    /// True when an event is waiting and the quiet window has passed since the last one.
    pub fn due(&self, now: Instant) -> bool {
        match self.last_event {
            Some(last) => now.saturating_duration_since(last) >= self.quiet,
            None => false,
        }
    }

    /// How long to wait before the pending event is due. `None` when nothing is pending.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        self.last_event.map(|last| self.quiet.saturating_sub(now.saturating_duration_since(last)))
    }

    /// Whether an event is waiting for its quiet window.
    pub fn pending(&self) -> bool {
        self.last_event.is_some()
    }

    /// The signal was delivered. Forget the pending event.
    pub fn clear(&mut self) {
        self.last_event = None;
    }
}

/// Receive signals, debounce them, and call `on_change` once per burst.
/// Returns when every sender is gone.
fn debounce_loop(rx: mpsc::Receiver<()>, quiet: Duration, on_change: impl Fn()) {
    let mut debouncer = Debouncer::new(quiet);
    loop {
        let received = match debouncer.wait(Instant::now()) {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(wait) => rx.recv_timeout(wait),
        };
        match received {
            Ok(()) => debouncer.event(Instant::now()),
            Err(RecvTimeoutError::Timeout) => {
                if debouncer.due(Instant::now()) {
                    debouncer.clear();
                    on_change();
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                if debouncer.pending() {
                    on_change();
                }
                return;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Which events matter
// ---------------------------------------------------------------------------

/// Picks out the events about ticket files and the milestone file. Everything else
/// that happens in the watched folders (editor swap files, run artifacts, the
/// app's own temporary files) is ignored.
#[derive(Debug, Clone)]
pub struct Filter {
    /// The items folder, as given and with symlinks resolved (FSEvents reports
    /// resolved paths).
    items_dirs: Vec<PathBuf>,
    milestone_files: Vec<PathBuf>,
}

fn with_resolved(path: &Path) -> Vec<PathBuf> {
    let mut paths = vec![path.to_path_buf()];
    if let Ok(resolved) = path.canonicalize() {
        if resolved != path {
            paths.push(resolved);
        }
    } else if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        // The file itself may not exist yet; resolve its folder instead.
        if let Ok(resolved) = parent.canonicalize() {
            let joined = resolved.join(name);
            if joined != path {
                paths.push(joined);
            }
        }
    }
    paths
}

impl Filter {
    pub fn new(items_dir: &Path, milestones_path: &Path) -> Self {
        Filter { items_dirs: with_resolved(items_dir), milestone_files: with_resolved(milestones_path) }
    }

    /// True when a change at `path` can change what the board shows.
    pub fn path_matters(&self, path: &Path) -> bool {
        if self.milestone_files.iter().any(|m| m == path) || self.items_dirs.iter().any(|d| d == path) {
            return true;
        }
        let in_items = path.parent().map_or(false, |p| self.items_dirs.iter().any(|d| d == p));
        in_items && path.extension().and_then(|e| e.to_str()) == Some("md")
    }

    /// True when the event is a change (not a mere read) of a file that matters.
    /// Reads are dropped because the app's own reload would otherwise cause
    /// events on Linux and start a loop. A rename event can carry two paths.
    pub fn event_matters(&self, event: &notify::Event) -> bool {
        if matches!(event.kind, EventKind::Access(_)) {
            return false;
        }
        event.paths.iter().any(|p| self.path_matters(p))
    }
}

// ---------------------------------------------------------------------------
// Polling fallback
// ---------------------------------------------------------------------------

/// Name, size and modified time of every file the board is built from.
pub type Fingerprint = Vec<(PathBuf, u64, Option<SystemTime>)>;

pub fn fingerprint(items_dir: &Path, milestones_path: &Path) -> Fingerprint {
    let mut files: Vec<PathBuf> = std::fs::read_dir(items_dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
                .collect()
        })
        .unwrap_or_default();
    files.push(milestones_path.to_path_buf());
    files.sort();
    files
        .into_iter()
        .filter_map(|p| {
            let meta = std::fs::metadata(&p).ok()?;
            if !meta.is_file() {
                return None;
            }
            Some((p, meta.len(), meta.modified().ok()))
        })
        .collect()
}

/// Look at the files every `interval` and signal when the fingerprint changes.
/// Stops when the receiving end is gone.
fn poll_loop(tx: Sender<()>, items_dir: PathBuf, milestones_path: PathBuf, interval: Duration) {
    let mut last = fingerprint(&items_dir, &milestones_path);
    loop {
        thread::sleep(interval);
        let now = fingerprint(&items_dir, &milestones_path);
        if now != last {
            last = now;
            if tx.send(()).is_err() {
                return;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Starting it
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub quiet: Duration,
    pub poll: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { quiet: QUIET_WINDOW, poll: POLL_INTERVAL }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mechanism {
    /// File system events from the operating system.
    Events,
    /// The watcher could not start; the files are looked at every few seconds.
    Polling,
}

/// Keeps the watcher alive. Drop it to stop watching.
pub struct Watching {
    pub mechanism: Mechanism,
    _watcher: Option<notify::RecommendedWatcher>,
}

/// Start the `notify` watcher: the items folder, and the folder that holds the
/// milestone file (a non-recursive watch, filtered to that one file).
fn start_events(
    tx: Sender<()>,
    items_dir: &Path,
    milestones_path: &Path,
) -> Result<notify::RecommendedWatcher, notify::Error> {
    let filter = Filter::new(items_dir, milestones_path);
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| match result {
        Ok(event) => {
            if filter.event_matters(&event) {
                debug!("File event {:?} on {:?}", event.kind, event.paths);
                let _ = tx.send(());
            }
        }
        Err(e) => warn!("File watcher error: {}", e),
    })?;
    watcher.watch(items_dir, RecursiveMode::NonRecursive)?;
    // The milestone file lives next to the items folder, not in it. Watch its
    // folder, not the file: a save that replaces the file would orphan a file watch.
    let milestones_dir = milestones_path.parent().unwrap_or_else(|| Path::new("."));
    watcher.watch(milestones_dir, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

/// Watch the items folder and the milestone file, and call `on_change` (on a
/// background thread) once after each burst of changes. If the watcher cannot
/// start, the reason is logged and the files are polled instead.
pub fn start(
    items_dir: &Path,
    milestones_path: &Path,
    timing: Timing,
    on_change: impl Fn() + Send + 'static,
) -> Watching {
    let (tx, rx) = mpsc::channel::<()>();
    let quiet = timing.quiet;
    thread::spawn(move || debounce_loop(rx, quiet, on_change));

    match start_events(tx.clone(), items_dir, milestones_path) {
        Ok(watcher) => {
            info!("Watching {:?} and {:?} for changes", items_dir, milestones_path);
            Watching { mechanism: Mechanism::Events, _watcher: Some(watcher) }
        }
        Err(e) => {
            warn!("Cannot watch for file changes ({}); checking every {:?} instead", e, timing.poll);
            let (items, ms, interval) = (items_dir.to_path_buf(), milestones_path.to_path_buf(), timing.poll);
            thread::spawn(move || poll_loop(tx, items, ms, interval));
            Watching { mechanism: Mechanism::Polling, _watcher: None }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("qctrl-watch-test-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const TICKET: &str = "---\nid: T-1\ntitle: One\nstatus: READY\ntype: feature\npriority: must\nmilestone: M1\ndependencies: []\n---\n## Description\n\nBody\n";

    fn project(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = temp_dir(name);
        let items = root.join("backlog").join("items");
        std::fs::create_dir_all(&items).unwrap();
        std::fs::write(items.join("T-1.md"), TICKET).unwrap();
        let milestones = root.join("backlog").join("milestones.yaml");
        (root, items, milestones)
    }

    // --- Debouncer -------------------------------------------------------

    #[test]
    fn nothing_is_due_without_an_event() {
        let d = Debouncer::new(Duration::from_millis(300));
        let t0 = Instant::now();
        assert!(!d.due(t0));
        assert!(!d.pending());
        assert_eq!(d.wait(t0), None);
    }

    #[test]
    fn an_event_is_due_only_after_the_quiet_window() {
        let mut d = Debouncer::new(Duration::from_millis(300));
        let t0 = Instant::now();
        d.event(t0);
        assert!(d.pending());
        assert!(!d.due(t0 + Duration::from_millis(299)));
        assert!(d.due(t0 + Duration::from_millis(300)));
        assert_eq!(d.wait(t0 + Duration::from_millis(100)), Some(Duration::from_millis(200)));
        assert_eq!(d.wait(t0 + Duration::from_millis(500)), Some(Duration::ZERO));
    }

    #[test]
    fn every_event_restarts_the_quiet_window() {
        let mut d = Debouncer::new(Duration::from_millis(300));
        let t0 = Instant::now();
        d.event(t0);
        d.event(t0 + Duration::from_millis(200));
        d.event(t0 + Duration::from_millis(400));
        // 500 ms after the first event, but only 100 ms after the last one.
        assert!(!d.due(t0 + Duration::from_millis(500)));
        assert!(d.due(t0 + Duration::from_millis(700)));
    }

    #[test]
    fn clearing_forgets_the_pending_event() {
        let mut d = Debouncer::new(Duration::from_millis(300));
        let t0 = Instant::now();
        d.event(t0);
        d.clear();
        assert!(!d.pending());
        assert!(!d.due(t0 + Duration::from_secs(10)));
    }

    #[test]
    fn a_burst_of_signals_gives_one_call() {
        let (tx, rx) = mpsc::channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let handle = thread::spawn(move || {
            debounce_loop(rx, Duration::from_millis(100), move || {
                counted.fetch_add(1, Ordering::SeqCst);
            })
        });
        for _ in 0..10 {
            tx.send(()).unwrap();
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(400));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // A later, separate change is a second call.
        tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(400));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        drop(tx);
        handle.join().unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    // --- Filter ----------------------------------------------------------

    fn filter() -> Filter {
        Filter::new(Path::new("/proj/backlog/items"), Path::new("/proj/backlog/milestones.yaml"))
    }

    fn event(kind: EventKind, paths: &[&str]) -> notify::Event {
        let mut e = notify::Event::new(kind);
        for p in paths {
            e = e.add_path(PathBuf::from(p));
        }
        e
    }

    #[test]
    fn ticket_files_and_the_milestone_file_matter() {
        let f = filter();
        assert!(f.path_matters(Path::new("/proj/backlog/items/APP-001.md")));
        assert!(f.path_matters(Path::new("/proj/backlog/milestones.yaml")));
        assert!(f.path_matters(Path::new("/proj/backlog/items")));
    }

    #[test]
    fn other_files_do_not_matter() {
        let f = filter();
        // Editor swap and backup files, the app's own temporary file, other folders.
        assert!(!f.path_matters(Path::new("/proj/backlog/items/.APP-001.md.swp")));
        assert!(!f.path_matters(Path::new("/proj/backlog/items/APP-001.md~")));
        assert!(!f.path_matters(Path::new("/proj/backlog/items/4913")));
        assert!(!f.path_matters(Path::new("/proj/backlog/milestones.yaml.tmp")));
        assert!(!f.path_matters(Path::new("/proj/backlog/_runs/APP-001/run.json")));
        assert!(!f.path_matters(Path::new("/proj/backlog/archive/APP-002.md")));
        assert!(!f.path_matters(Path::new("/proj/backlog/items/sub/APP-003.md")));
        assert!(!f.path_matters(Path::new("/proj/scaffold.yaml")));
    }

    #[test]
    fn reads_are_not_changes() {
        let f = filter();
        let path = "/proj/backlog/items/APP-001.md";
        assert!(!f.event_matters(&event(EventKind::Access(notify::event::AccessKind::Any), &[path])));
        assert!(f.event_matters(&event(EventKind::Modify(notify::event::ModifyKind::Any), &[path])));
        assert!(f.event_matters(&event(EventKind::Create(notify::event::CreateKind::File), &[path])));
        assert!(f.event_matters(&event(EventKind::Remove(notify::event::RemoveKind::File), &[path])));
    }

    #[test]
    fn a_rename_matters_if_either_path_does() {
        let f = filter();
        let rename = EventKind::Modify(notify::event::ModifyKind::Name(notify::event::RenameMode::Both));
        // An editor saving through a temporary file.
        assert!(f.event_matters(&event(
            rename,
            &["/proj/backlog/items/.APP-001.md.tmp", "/proj/backlog/items/APP-001.md"]
        )));
        // A ticket moved out of items/.
        assert!(f.event_matters(&event(rename, &["/proj/backlog/items/APP-001.md", "/proj/backlog/archive/APP-001.md"])));
        assert!(!f.event_matters(&event(rename, &["/proj/backlog/items/a.tmp", "/proj/backlog/items/b.tmp"])));
    }

    #[test]
    fn the_resolved_path_of_a_symlinked_folder_matters_too() {
        let (root, items, milestones) = project("filter-resolved");
        let f = Filter::new(&items, &milestones);
        let Ok(resolved) = items.canonicalize() else {
            // Some sandboxes refuse to resolve paths. Nothing to check there.
            let _ = std::fs::remove_dir_all(root);
            return;
        };
        assert!(f.path_matters(&resolved.join("T-1.md")));
        assert!(f.path_matters(&resolved.parent().unwrap().join("milestones.yaml")));
        let _ = std::fs::remove_dir_all(root);
    }

    // --- Snapshot: the app's own writes ------------------------------------

    #[test]
    fn nothing_on_screen_means_repaint() {
        let (root, items, milestones) = project("snapshot-first");
        let loaded = Snapshot::read(&items, &milestones);
        assert!(needs_repaint(None, &loaded));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reading_twice_without_a_change_needs_no_repaint() {
        let (root, items, milestones) = project("snapshot-same");
        let shown = Snapshot::read(&items, &milestones);
        let again = Snapshot::read(&items, &milestones);
        assert!(!needs_repaint(Some(&shown), &again));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_apps_own_write_causes_no_second_repaint() {
        let (root, items, milestones) = project("snapshot-own-write");
        let mut shown = Snapshot::read(&items, &milestones);

        // The app writes, then reloads at once and keeps what it loaded as "shown".
        ticket::write_status(&items.join("T-1.md"), "IN_PROGRESS").unwrap();
        let after_own_write = Snapshot::read(&items, &milestones);
        assert!(needs_repaint(Some(&shown), &after_own_write), "the write itself is a change");
        shown = after_own_write;

        // The watcher's reload, 300 ms later, finds nothing new.
        let from_watcher = Snapshot::read(&items, &milestones);
        assert!(!needs_repaint(Some(&shown), &from_watcher));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_outside_change_is_a_repaint() {
        let (root, items, milestones) = project("snapshot-outside");
        let shown = Snapshot::read(&items, &milestones);

        // A changed title, a new ticket, and a removed ticket each differ.
        std::fs::write(items.join("T-1.md"), TICKET.replace("title: One", "title: Uno")).unwrap();
        let retitled = Snapshot::read(&items, &milestones);
        assert!(needs_repaint(Some(&shown), &retitled));

        std::fs::write(items.join("T-2.md"), TICKET.replace("T-1", "T-2")).unwrap();
        let added = Snapshot::read(&items, &milestones);
        assert!(needs_repaint(Some(&retitled), &added));

        std::fs::remove_file(items.join("T-2.md")).unwrap();
        let removed = Snapshot::read(&items, &milestones);
        assert!(needs_repaint(Some(&added), &removed));
        assert!(!needs_repaint(Some(&retitled), &removed));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_milestone_file_change_is_a_repaint() {
        let (root, items, milestones) = project("snapshot-milestones");
        let shown = Snapshot::read(&items, &milestones);
        assert!(shown.milestones.is_empty(), "a missing file counts as no milestones");

        std::fs::write(&milestones, "milestones:\n  - name: \"M1\"\n").unwrap();
        let created = Snapshot::read(&items, &milestones);
        assert!(needs_repaint(Some(&shown), &created));

        std::fs::write(&milestones, "milestones:\n  - name: \"M1\"\n    closed: true\n").unwrap();
        let closed = Snapshot::read(&items, &milestones);
        assert!(needs_repaint(Some(&created), &closed));

        std::fs::remove_file(&milestones).unwrap();
        let deleted = Snapshot::read(&items, &milestones);
        assert!(needs_repaint(Some(&closed), &deleted));
        assert_eq!(deleted, shown);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_malformed_file_is_read_without_failing_and_recovers() {
        let (root, items, milestones) = project("snapshot-malformed");
        let good = Snapshot::read(&items, &milestones);

        // Half-written ticket: the closing delimiter has not been written yet.
        std::fs::write(items.join("T-1.md"), "---\nid: T-1\ntitle: On").unwrap();
        // Malformed milestone file: logged, treated as missing.
        std::fs::write(&milestones, "milestones: [unclosed").unwrap();
        let bad = Snapshot::read(&items, &milestones);
        assert_eq!(bad.unreadable.len(), 1);
        assert!(bad.milestones.is_empty());
        assert!(needs_repaint(Some(&good), &bad));

        // The next valid write recovers the board.
        std::fs::write(items.join("T-1.md"), TICKET).unwrap();
        std::fs::remove_file(&milestones).unwrap();
        let recovered = Snapshot::read(&items, &milestones);
        assert_eq!(recovered, good);
        let _ = std::fs::remove_dir_all(root);
    }

    // --- Fingerprint (polling fallback) ----------------------------------

    #[test]
    fn the_fingerprint_changes_with_the_files() {
        let (root, items, milestones) = project("fingerprint");
        let first = fingerprint(&items, &milestones);
        assert_eq!(first.len(), 1);
        assert_eq!(first, fingerprint(&items, &milestones));

        std::fs::write(items.join("T-1.md"), format!("{}more\n", TICKET)).unwrap();
        let edited = fingerprint(&items, &milestones);
        assert_ne!(first, edited);

        std::fs::write(items.join("T-2.md"), TICKET).unwrap();
        let added = fingerprint(&items, &milestones);
        assert_eq!(added.len(), 2);
        assert_ne!(edited, added);

        std::fs::write(&milestones, "milestones: []\n").unwrap();
        let with_milestones = fingerprint(&items, &milestones);
        assert_eq!(with_milestones.len(), 3);
        assert_ne!(added, with_milestones);

        // Files that are not tickets are not part of it.
        std::fs::write(items.join("notes.txt"), "x").unwrap();
        assert_eq!(with_milestones, fingerprint(&items, &milestones));
        let _ = std::fs::remove_dir_all(root);
    }

    // --- The real thing ----------------------------------------------------

    fn wait_for(calls: &AtomicUsize, at_least: usize, up_to: Duration) -> bool {
        let deadline = Instant::now() + up_to;
        while Instant::now() < deadline {
            if calls.load(Ordering::SeqCst) >= at_least {
                return true;
            }
            thread::sleep(Duration::from_millis(25));
        }
        false
    }

    #[test]
    fn the_poller_notices_a_change() {
        let (root, items, milestones) = project("poller");
        let (tx, rx) = mpsc::channel();
        let (i, m) = (items.clone(), milestones.clone());
        thread::spawn(move || poll_loop(tx, i, m, Duration::from_millis(50)));
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        thread::spawn(move || {
            debounce_loop(rx, Duration::from_millis(50), move || {
                counted.fetch_add(1, Ordering::SeqCst);
            })
        });

        thread::sleep(Duration::from_millis(200));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "no change, no signal");
        std::fs::write(items.join("T-2.md"), TICKET.replace("T-1", "T-2")).unwrap();
        assert!(wait_for(&calls, 1, Duration::from_secs(5)));
        std::fs::write(&milestones, "milestones: []\n").unwrap();
        assert!(wait_for(&calls, 2, Duration::from_secs(5)));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_watcher_notices_changes_to_tickets_and_the_milestone_file() {
        let (root, items, milestones) = project("watcher");
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let timing = Timing { quiet: Duration::from_millis(100), poll: Duration::from_millis(100) };
        let watching = start(&items, &milestones, timing, move || {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        // Normally file system events. In an environment that refuses them (some
        // sandboxes do) this runs the same checks through the polling fallback.
        eprintln!("watcher test uses {:?}", watching.mechanism);

        // Give the watcher a moment to settle, then check that a read-only look is quiet.
        thread::sleep(Duration::from_millis(500));
        let before = calls.load(Ordering::SeqCst);
        let _ = Snapshot::read(&items, &milestones);
        thread::sleep(Duration::from_millis(500));
        assert_eq!(calls.load(Ordering::SeqCst), before, "reading the files is not a change");

        // A ticket edited in place.
        std::fs::write(items.join("T-1.md"), TICKET.replace("READY", "IN_PROGRESS")).unwrap();
        assert!(wait_for(&calls, before + 1, Duration::from_secs(5)), "ticket edit");
        thread::sleep(Duration::from_millis(500));
        let after_edit = calls.load(Ordering::SeqCst);

        // An editor saving through a temporary file and a rename.
        std::fs::write(items.join(".T-1.md.tmp"), TICKET).unwrap();
        std::fs::rename(items.join(".T-1.md.tmp"), items.join("T-1.md")).unwrap();
        assert!(wait_for(&calls, after_edit + 1, Duration::from_secs(5)), "rename save");
        thread::sleep(Duration::from_millis(500));
        let after_rename = calls.load(Ordering::SeqCst);

        // The milestone file, created through the app's own temporary file and rename.
        std::fs::write(milestones.with_extension("yaml.tmp"), "milestones: []\n").unwrap();
        std::fs::rename(milestones.with_extension("yaml.tmp"), &milestones).unwrap();
        assert!(wait_for(&calls, after_rename + 1, Duration::from_secs(5)), "milestone file");
        thread::sleep(Duration::from_millis(500));
        let after_milestones = calls.load(Ordering::SeqCst);

        // A file that is not a ticket changes nothing.
        std::fs::write(items.join("notes.txt"), "x").unwrap();
        thread::sleep(Duration::from_millis(600));
        assert_eq!(calls.load(Ordering::SeqCst), after_milestones);

        drop(watching);
        let _ = std::fs::remove_dir_all(root);
    }
}
