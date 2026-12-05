//! Milestones (SB-012).
//!
//! A ticket belongs to a milestone through its `milestone` field. What the
//! tickets can't say is the order of the milestones and whether one is closed,
//! so that lives in `backlog/milestones.yaml`:
//!
//! ```yaml
//! milestones:
//!   - name: "v0.1"
//!     closed: true
//!   - name: "v1.0"
//! ```
//!
//! The order in the file is the order of the milestones. A milestone that
//! tickets mention but the file doesn't is added after the listed ones, in
//! natural order (M2 before M10). A missing or unreadable file means no
//! milestone is closed. See ADR-0005.

use crate::ticket::Ticket;
use serde::Deserialize;
use std::cmp::Ordering;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use log::warn;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MilestoneEntry {
    pub name: String,
    #[serde(default)]
    pub closed: bool,
}

#[derive(Debug, Default, Deserialize)]
struct FileShape {
    #[serde(default)]
    milestones: Vec<MilestoneEntry>,
}

/// The text of the milestone file that was last reported as unreadable, so the
/// same broken file is reported once and not on every refresh.
static LAST_REPORTED: Mutex<Option<String>> = Mutex::new(None);

fn report_once(path: &Path, text: &str, error: &str) -> bool {
    let mut last = LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_deref() == Some(text) {
        return false;
    }
    warn!("Could not parse {:?}, treating it as missing: {}", path, error);
    *last = Some(text.to_string());
    true
}

/// Read the milestone file. A missing or unparseable file gives an empty list
/// (an unparseable one is reported once in the log). Names are trimmed, and
/// entries with an empty name or a name already listed are dropped.
pub fn read_file(path: &Path) -> Vec<MilestoneEntry> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    match serde_yaml::from_str::<FileShape>(&text) {
        Ok(shape) => {
            let mut entries: Vec<MilestoneEntry> = Vec::new();
            for e in shape.milestones {
                let name = e.name.trim().to_string();
                if !name.is_empty() && !entries.iter().any(|x| x.name == name) {
                    entries.push(MilestoneEntry { name, closed: e.closed });
                }
            }
            entries
        }
        Err(e) => {
            report_once(path, &text, &e.to_string());
            Vec::new()
        }
    }
}

/// Quote a value for YAML, so names like `1.0` stay text.
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// True when the file exists but can't be read as a milestone list. A file
/// that is empty or only white space counts as missing, not as broken.
fn is_broken(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    match fs::read_to_string(path) {
        Ok(text) => !text.trim().is_empty() && serde_yaml::from_str::<FileShape>(&text).is_err(),
        Err(_) => true,
    }
}

/// Where a broken file is kept: `milestones_backup.yaml`, or if that exists,
/// `milestones_backup_1.yaml`, `milestones_backup_2.yaml` and so on.
fn backup_path(path: &Path) -> std::path::PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let candidate = |n: u32| {
        let name = if n == 0 { format!("{stem}_backup{ext}") } else { format!("{stem}_backup_{n}{ext}") };
        path.with_file_name(name)
    };
    (0..).map(candidate).find(|p| !p.exists()).expect("a free backup name")
}

/// Save the milestone list. If the file on disk is broken, it is moved to a
/// backup file first, and nothing is written when that fails, so what the
/// broken file held is never lost.
pub fn write_file(path: &Path, entries: &[MilestoneEntry]) -> Result<(), String> {
    if is_broken(path) {
        let backup = backup_path(path);
        fs::rename(path, &backup)
            .map_err(|e| format!("Cannot keep a backup of the broken {:?}: {}", path, e))?;
        warn!("Broken milestone file kept as {:?}", backup);
    }
    let mut out = String::from(
        "# Milestones in order, first to last. Managed by Q-CTRL.\nmilestones:\n",
    );
    for e in entries {
        out.push_str(&format!("  - name: {}\n", quote(&e.name)));
        if e.closed {
            out.push_str("    closed: true\n");
        }
    }
    // Write a temporary file next to the target and rename it over the target,
    // so an interrupted write never leaves half a file.
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    fs::write(&tmp, out).map_err(|e| format!("Cannot write {:?}: {}", tmp, e))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Cannot write {:?}: {}", path, e)
    })
}

/// Compare two names so that runs of digits compare as numbers.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    fn chunks(s: &str) -> Vec<(bool, String)> {
        let mut out: Vec<(bool, String)> = Vec::new();
        for c in s.chars() {
            let digit = c.is_ascii_digit();
            match out.last_mut() {
                Some((d, text)) if *d == digit => text.push(c),
                _ => out.push((digit, c.to_string())),
            }
        }
        out
    }
    let (ca, cb) = (chunks(a), chunks(b));
    for (x, y) in ca.iter().zip(cb.iter()) {
        let ord = if x.0 && y.0 {
            let nx = x.1.trim_start_matches('0');
            let ny = y.1.trim_start_matches('0');
            nx.len().cmp(&ny.len()).then(nx.cmp(ny))
        } else {
            x.1.cmp(&y.1)
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    ca.len().cmp(&cb.len())
}

pub fn is_done(t: &Ticket) -> bool {
    t.frontmatter.status.eq_ignore_ascii_case("DONE")
}

pub fn is_canceled(t: &Ticket) -> bool {
    t.frontmatter.status.eq_ignore_ascii_case("CANCELED")
}

/// One milestone as the milestones view shows it.
#[derive(Debug, Clone)]
pub struct MilestoneView {
    /// The value of the `milestone` field. Empty for the "no milestone" group.
    pub name: String,
    pub closed: bool,
    pub unassigned: bool,
    pub done: Vec<Ticket>,
    /// Everything that is neither done nor canceled.
    pub not_done: Vec<Ticket>,
}

impl MilestoneView {
    /// Canceled tickets are not counted.
    pub fn total(&self) -> usize {
        self.done.len() + self.not_done.len()
    }

    pub fn can_close(&self) -> bool {
        !self.unassigned && !self.closed && self.not_done.is_empty()
    }

    /// Tickets can be dropped here: not on a closed milestone, and not on the
    /// "no milestone" group.
    pub fn droppable(&self) -> bool {
        !self.unassigned && !self.closed
    }
}

fn milestone_of(t: &Ticket) -> &str {
    t.frontmatter.milestone.as_deref().unwrap_or("").trim()
}

/// The milestone names in order: the file's first, then any the tickets add.
pub fn ordered_entries(tickets: &[Ticket], file: &[MilestoneEntry]) -> Vec<MilestoneEntry> {
    let mut entries: Vec<MilestoneEntry> = Vec::new();
    for e in file {
        if !entries.iter().any(|x| x.name == e.name) {
            entries.push(e.clone());
        }
    }
    let mut extra: Vec<String> = Vec::new();
    for t in tickets {
        let m = milestone_of(t);
        if !m.is_empty() && !entries.iter().any(|x| x.name == m) && !extra.iter().any(|x| x == m) {
            extra.push(m.to_string());
        }
    }
    extra.sort_by(|a, b| natural_cmp(a, b));
    entries.extend(extra.into_iter().map(|name| MilestoneEntry { name, closed: false }));
    entries
}

/// Build the view: one entry per milestone in order, then the tickets that
/// have no milestone (only when there are any).
pub fn build(tickets: &[Ticket], file: &[MilestoneEntry]) -> Vec<MilestoneView> {
    let split = |name: &str| {
        let mut done = Vec::new();
        let mut not_done = Vec::new();
        for t in tickets.iter().filter(|t| milestone_of(t) == name) {
            if is_canceled(t) {
                continue;
            }
            if is_done(t) {
                done.push(t.clone());
            } else {
                not_done.push(t.clone());
            }
        }
        (done, not_done)
    };

    let mut views: Vec<MilestoneView> = ordered_entries(tickets, file)
        .into_iter()
        .map(|e| {
            let (done, not_done) = split(&e.name);
            MilestoneView { name: e.name, closed: e.closed, unassigned: false, done, not_done }
        })
        .collect();

    let (done, not_done) = split("");
    if !done.is_empty() || !not_done.is_empty() {
        views.push(MilestoneView { name: String::new(), closed: false, unassigned: true, done, not_done });
    }
    views
}

/// The milestone the board reports on: the first one, in order, that isn't closed.
pub fn current(views: &[MilestoneView]) -> Option<&MilestoneView> {
    views.iter().find(|v| !v.unassigned && !v.closed)
}

/// The tickets the board shows. With `Some(name)`, only the tickets of that
/// milestone (tickets without a milestone are left out). With `None`, all of them.
pub fn board_tickets(tickets: &[Ticket], focus: Option<&str>) -> Vec<Ticket> {
    match focus {
        Some(name) => tickets.iter().filter(|t| milestone_of(t) == name).cloned().collect(),
        None => tickets.to_vec(),
    }
}

/// The entries to save: every named milestone, in order, with its closed flag.
pub fn entries_of(views: &[MilestoneView]) -> Vec<MilestoneEntry> {
    views
        .iter()
        .filter(|v| !v.unassigned)
        .map(|v| MilestoneEntry { name: v.name.clone(), closed: v.closed })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticket::{Ticket, TicketFrontmatter, TicketReferences};

    fn ticket(id: &str, status: &str, milestone: Option<&str>) -> Ticket {
        Ticket {
            frontmatter: TicketFrontmatter {
                id: id.to_string(),
                title: id.to_string(),
                status: status.to_string(),
                priority: "must".to_string(),
                ticket_type: "feature".to_string(),
                order: None,
                milestone: milestone.map(String::from),
                dependencies: Vec::new(),
                references: TicketReferences::default(),
            },
            body: String::new(),
            path: std::path::PathBuf::new(),
            parse_error: None,
        }
    }

    fn entry(name: &str, closed: bool) -> MilestoneEntry {
        MilestoneEntry { name: name.to_string(), closed }
    }

    #[test]
    fn natural_order_puts_m2_before_m10() {
        let mut v = vec!["M10", "M2", "M1", "v1.0", "v0.1"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["M1", "M2", "M10", "v0.1", "v1.0"]);
    }

    #[test]
    fn done_and_not_done_are_the_only_groups_and_canceled_is_left_out() {
        let tickets = vec![
            ticket("A-1", "DONE", Some("M1")),
            ticket("A-2", "CANCELED", Some("M1")),
            ticket("A-3", "OPEN", Some("M1")),
            ticket("A-4", "IN_PROGRESS", Some("M1")),
            ticket("A-5", "AWAITING_OPERATOR", Some("M1")),
            ticket("A-6", "ON-HOLD", Some("M1")),
            ticket("A-7", "READY", Some("M1")),
        ];
        let views = build(&tickets, &[]);
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].done.len(), 1);
        assert_eq!(views[0].not_done.len(), 5);
        assert_eq!(views[0].total(), 6);
        assert!(!views[0].can_close());
    }

    #[test]
    fn a_milestone_with_only_done_and_canceled_tickets_can_be_closed() {
        let tickets = vec![
            ticket("A-1", "DONE", Some("M1")),
            ticket("A-2", "CANCELED", Some("M1")),
        ];
        let views = build(&tickets, &[]);
        assert!(views[0].can_close());
    }

    #[test]
    fn a_closed_milestone_cannot_be_closed_again_or_dropped_on() {
        let tickets = vec![ticket("A-1", "DONE", Some("M1"))];
        let views = build(&tickets, &[entry("M1", true)]);
        assert!(views[0].closed);
        assert!(!views[0].can_close());
        assert!(!views[0].droppable());
    }

    #[test]
    fn file_order_wins_and_unlisted_milestones_follow_in_natural_order() {
        let tickets = vec![
            ticket("A-1", "OPEN", Some("M10")),
            ticket("A-2", "OPEN", Some("M2")),
            ticket("A-3", "OPEN", Some("later")),
        ];
        let views = build(&tickets, &[entry("later", false), entry("empty", false)]);
        let names: Vec<&str> = views.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, vec!["later", "empty", "M2", "M10"]);
    }

    #[test]
    fn tickets_without_a_milestone_get_their_own_group_at_the_end() {
        let tickets = vec![
            ticket("A-1", "OPEN", None),
            ticket("A-2", "OPEN", Some("")),
            ticket("A-3", "OPEN", Some("M1")),
        ];
        let views = build(&tickets, &[]);
        assert_eq!(views.len(), 2);
        assert!(views[1].unassigned);
        assert_eq!(views[1].not_done.len(), 2);
        assert!(!views[1].droppable());
    }

    #[test]
    fn current_is_the_first_milestone_that_is_not_closed() {
        let tickets = vec![
            ticket("A-1", "DONE", Some("M1")),
            ticket("A-2", "OPEN", Some("M2")),
            ticket("A-3", "OPEN", Some("M3")),
        ];
        let views = build(&tickets, &[entry("M1", true)]);
        assert_eq!(current(&views).unwrap().name, "M2");
        let views = build(&tickets, &[entry("M1", true), entry("M2", true), entry("M3", true)]);
        assert!(current(&views).is_none());
    }

    #[test]
    fn the_file_round_trips_and_keeps_numeric_names_as_text() {
        let path = std::env::temp_dir().join(format!("qctrl-ms-{}.yaml", std::process::id()));
        let entries = vec![entry("1.0", true), entry("v\"2\"", false), entry("M3", false)];
        write_file(&path, &entries).unwrap();
        assert_eq!(read_file(&path), entries);
        let _ = fs::remove_file(&path);
    }

    fn temp_file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("qctrl-ms-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("milestones.yaml")
    }

    #[test]
    fn names_are_trimmed_and_empty_or_repeated_names_are_ignored() {
        let path = temp_file("names");
        fs::write(
            &path,
            "milestones:\n  - name: \"  M1  \"\n    closed: true\n  - name: \"\"\n  - name: \"   \"\n  - name: M1\n  - name: M2\n",
        )
        .unwrap();
        assert_eq!(read_file(&path), vec![entry("M1", true), entry("M2", false)]);
    }

    #[test]
    fn an_unparseable_file_counts_as_missing_and_is_reported_once() {
        let path = temp_file("broken");
        let text = format!("milestones: [unclosed {}", std::process::id());
        fs::write(&path, &text).unwrap();
        assert!(read_file(&path).is_empty());
        assert!(read_file(&path).is_empty());
        // Already reported by the two reads above: a third report is refused.
        assert!(!report_once(&path, &text, "again"));
        // A different broken text is a new report.
        assert!(report_once(&path, "milestones: [other", "other"));
    }

    #[test]
    fn an_unparseable_file_is_kept_as_a_backup_when_something_is_closed() {
        let path = temp_file("replace");
        fs::write(&path, "not: [valid").unwrap();
        write_file(&path, &[entry("M1", true)]).unwrap();
        assert_eq!(read_file(&path), vec![entry("M1", true)]);
        let backup = path.with_file_name("milestones_backup.yaml");
        assert_eq!(fs::read_to_string(backup).unwrap(), "not: [valid");
    }

    #[test]
    fn further_broken_files_get_numbered_backups_and_none_is_overwritten() {
        let path = temp_file("numbered");
        fs::write(&path, "first: [broken").unwrap();
        write_file(&path, &[entry("M1", false)]).unwrap();
        fs::write(&path, "second: [broken").unwrap();
        write_file(&path, &[entry("M1", false)]).unwrap();
        fs::write(&path, "third: [broken").unwrap();
        write_file(&path, &[entry("M1", false)]).unwrap();
        let read = |name: &str| fs::read_to_string(path.with_file_name(name)).unwrap();
        assert_eq!(read("milestones_backup.yaml"), "first: [broken");
        assert_eq!(read("milestones_backup_1.yaml"), "second: [broken");
        assert_eq!(read("milestones_backup_2.yaml"), "third: [broken");
    }

    #[test]
    fn a_good_missing_or_empty_file_makes_no_backup() {
        let path = temp_file("nobackup");
        write_file(&path, &[entry("M1", false)]).unwrap(); // missing before
        write_file(&path, &[entry("M1", true)]).unwrap(); // good before
        fs::write(&path, "  \n").unwrap();
        write_file(&path, &[entry("M2", false)]).unwrap(); // empty before
        let names: Vec<String> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["milestones.yaml".to_string()]);
    }

    #[test]
    fn a_backup_name_that_is_taken_by_anything_is_skipped() {
        let path = temp_file("takenname");
        fs::write(&path, "not: [valid").unwrap();
        fs::create_dir(path.with_file_name("milestones_backup.yaml")).unwrap();
        fs::create_dir(path.with_file_name("milestones_backup_1.yaml")).unwrap();
        write_file(&path, &[entry("M1", false)]).unwrap();
        assert_eq!(
            fs::read_to_string(path.with_file_name("milestones_backup_2.yaml")).unwrap(),
            "not: [valid"
        );
    }

    #[test]
    fn the_board_shows_only_the_focus_milestone_or_everything() {
        let tickets = vec![
            ticket("A-1", "OPEN", Some("M1")),
            ticket("A-2", "DONE", Some("M1")),
            ticket("A-3", "OPEN", Some("M2")),
            ticket("A-4", "OPEN", None),
            ticket("A-5", "CANCELED", Some(" M1 ")),
        ];
        let ids = |v: Vec<Ticket>| v.iter().map(|t| t.frontmatter.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(board_tickets(&tickets, Some("M1"))), vec!["A-1", "A-2", "A-5"]);
        assert_eq!(ids(board_tickets(&tickets, Some("M2"))), vec!["A-3"]);
        assert_eq!(ids(board_tickets(&tickets, None)), vec!["A-1", "A-2", "A-3", "A-4", "A-5"]);
    }

    #[test]
    fn writing_leaves_no_temporary_file_and_replaces_the_old_content() {
        let path = temp_file("atomic");
        write_file(&path, &[entry("M1", false), entry("M2", false)]).unwrap();
        write_file(&path, &[entry("M2", true)]).unwrap();
        assert_eq!(read_file(&path), vec![entry("M2", true)]);
        let names: Vec<String> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["milestones.yaml".to_string()]);
    }

    #[test]
    fn a_failed_write_reports_an_error_and_keeps_the_old_file() {
        let path = temp_file("failed");
        write_file(&path, &[entry("M1", false)]).unwrap();
        // A directory with the temporary file's name makes the write fail.
        let tmp = path.with_file_name("milestones.yaml.tmp");
        fs::create_dir(&tmp).unwrap();
        assert!(write_file(&path, &[entry("M9", true)]).is_err());
        assert_eq!(read_file(&path), vec![entry("M1", false)]);
    }

    #[test]
    fn the_saved_file_lists_every_named_milestone_in_order_but_not_the_unassigned_group() {
        let tickets = vec![
            ticket("A-1", "OPEN", Some("M2")),
            ticket("A-2", "DONE", Some("M1")),
            ticket("A-3", "OPEN", None),
        ];
        let views = build(&tickets, &[entry("M1", true)]);
        assert_eq!(entries_of(&views), vec![entry("M1", true), entry("M2", false)]);
    }

    #[test]
    fn a_milestone_with_no_tickets_can_be_closed() {
        let views = build(&[], &[entry("empty", false)]);
        assert_eq!(views.len(), 1);
        assert!(views[0].can_close());
    }

    #[test]
    fn a_missing_file_means_nothing_is_closed() {
        let path = std::env::temp_dir().join("qctrl-ms-does-not-exist.yaml");
        let _ = fs::remove_file(&path);
        assert!(read_file(&path).is_empty());
    }
}
