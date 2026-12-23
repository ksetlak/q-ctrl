use log::warn;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct TicketReferences {
    #[serde(default)]
    pub adrs: Vec<String>,
    #[serde(default)]
    pub prds: Vec<String>,
    #[serde(default)]
    pub docs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TicketFrontmatter {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    #[serde(rename = "type", default)]
    pub ticket_type: String,
    #[serde(default)]
    pub order: Option<f64>,
    #[serde(default)]
    pub milestone: Option<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub references: TicketReferences,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ticket {
    pub frontmatter: TicketFrontmatter,
    pub body: String,
    /// Path this ticket was loaded from.
    pub path: PathBuf,
    /// Set when the frontmatter is not valid YAML (or does not fit the ticket
    /// shape) and the fields were read by the fallback reader instead. The
    /// text is the parser's error. The file is not touched until it is repaired.
    pub parse_error: Option<String>,
}

impl Ticket {
    /// True when the ticket was read by the fallback reader.
    pub fn is_broken(&self) -> bool {
        self.parse_error.is_some()
    }

    /// The file's name, for display.
    pub fn file_name(&self) -> String {
        file_name_of(&self.path)
    }
}

/// A `.md` file in the items folder that could not be shown as a ticket at all:
/// no frontmatter, or an `id` or `status` that cannot be read.
#[derive(Debug, Clone, PartialEq)]
pub struct UnreadableFile {
    pub path: PathBuf,
    pub name: String,
    pub error: String,
}

/// Everything one load of the items folder found.
#[derive(Debug, Default)]
pub struct LoadResult {
    pub tickets: Vec<Ticket>,
    pub unreadable: Vec<UnreadableFile>,
}

impl LoadResult {
    /// One line per file that is not fully readable, in the order they are
    /// reported. Each such file appears exactly once.
    pub fn warnings(&self) -> Vec<String> {
        let broken = self.tickets.iter().filter_map(|t| {
            t.parse_error.as_ref().map(|e| {
                format!("{} has invalid frontmatter, shown with a warning mark: {}", t.path.display(), e)
            })
        });
        let unreadable = self
            .unreadable
            .iter()
            .map(|u| format!("{} cannot be read, listed as unreadable: {}", u.path.display(), u.error));
        broken.chain(unreadable).collect()
    }
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Statuses that have a column on the board. A file whose status is not one of
/// these cannot be placed when its YAML is broken, so it goes in the list of
/// unreadable files.
const KNOWN_STATUSES: &[&str] = &[
    "OPEN",
    "READY",
    "ON-HOLD",
    "IN_PROGRESS",
    "AWAITING_OPERATOR",
    "CANCELED",
    "DONE",
];

/// Where the frontmatter sits in a file: the text between the two delimiter
/// lines (starting right after the opening `---`, so its first line is empty)
/// and the text after the closing `---`.
struct FrontmatterRange {
    yaml_start: usize,
    yaml_end: usize,
    body_start: usize,
}

/// Find the frontmatter. A delimiter is a line that holds only `---`
/// (trailing whitespace allowed). A `---` inside a title or elsewhere in a
/// line is not a delimiter. Only blank lines may come before the opening one.
fn locate_frontmatter(content: &str) -> Option<FrontmatterRange> {
    let start = if content.starts_with('\u{feff}') { '\u{feff}'.len_utf8() } else { 0 };
    let mut offset = start;
    let mut yaml_start: Option<usize> = None;
    for line in content[start..].split_inclusive('\n') {
        let is_delimiter = line.trim_end() == "---";
        match yaml_start {
            None => {
                if is_delimiter {
                    yaml_start = Some(offset + 3);
                } else if !line.trim().is_empty() {
                    return None;
                }
            }
            Some(ys) => {
                if is_delimiter {
                    return Some(FrontmatterRange { yaml_start: ys, yaml_end: offset, body_start: offset + 3 });
                }
            }
        }
        offset += line.len();
    }
    None
}

/// Split a ticket file into its YAML text and the text after the closing delimiter.
fn split_frontmatter(content: &str) -> Option<(&str, &str)> {
    let r = locate_frontmatter(content)?;
    Some((&content[r.yaml_start..r.yaml_end], &content[r.body_start..]))
}

/// The raw text after `key:` on the first top-level line that has that key,
/// trimmed. Used by the fallback reader, which cannot trust the YAML.
fn raw_value(yaml: &str, key: &str) -> Option<String> {
    let prefix = format!("{}:", key);
    yaml.lines()
        .find_map(|l| l.strip_prefix(prefix.as_str()))
        .map(|v| v.trim().to_string())
}

/// A raw value as plain text: a quoted or plain scalar that reads back as text
/// is decoded, anything else is kept as written.
fn plain_text(raw: &str) -> String {
    match serde_yaml::from_str::<serde_yaml::Value>(raw) {
        Ok(serde_yaml::Value::String(s)) => s,
        Ok(serde_yaml::Value::Null) => String::new(),
        _ => raw.to_string(),
    }
}

/// Read what can be read from frontmatter that is not valid YAML: the `id`,
/// `status`, `title` and `priority` lines as plain text (the title is
/// everything after `title:`, trimmed, so a leading quotation mark shows up),
/// plus `type`, `milestone`, `order`, and list fields when they can be read.
/// Returns None when `id` or `status` cannot be read, or the status has no column.
fn fallback_frontmatter(yaml: &str) -> Option<TicketFrontmatter> {
    let id = plain_text(&raw_value(yaml, "id")?).trim().to_string();
    let status = plain_text(&raw_value(yaml, "status")?).trim().to_string();
    if id.is_empty() || !KNOWN_STATUSES.iter().any(|s| s.eq_ignore_ascii_case(&status)) {
        return None;
    }
    let title = raw_value(yaml, "title").unwrap_or_default();
    let priority = raw_value(yaml, "priority").map(|v| plain_text(&v).trim().to_string()).unwrap_or_default();
    let ticket_type = raw_value(yaml, "type").map(|v| plain_text(&v).trim().to_string()).unwrap_or_default();
    let milestone = raw_value(yaml, "milestone")
        .map(|v| plain_text(&v).trim().to_string())
        .filter(|m| !m.is_empty());
    let order = raw_value(yaml, "order").and_then(|v| plain_text(&v).trim().parse::<f64>().ok());
    let lines: Vec<String> = yaml.lines().map(|l| l.to_string()).collect();
    let dependencies = current_top_level_list(&lines, "dependencies")
        .map(|(_, _, _, list)| list)
        .unwrap_or_default();
    let mut references = TicketReferences::default();
    if let Some((_, _, _, adrs)) = current_nested_list(&lines, "adrs") {
        references.adrs = adrs;
    }
    if let Some((_, _, _, prds)) = current_nested_list(&lines, "prds") {
        references.prds = prds;
    }
    if let Some((_, _, _, docs)) = current_nested_list(&lines, "docs") {
        references.docs = docs;
    }
    Some(TicketFrontmatter {
        id,
        title,
        status,
        priority,
        ticket_type,
        order,
        milestone,
        dependencies,
        references,
    })
}

/// Read one ticket file without logging anything. A file whose YAML cannot be
/// parsed still gives a ticket (flagged with the parse error) when its `id` and
/// `status` can be read. Otherwise it is returned as unreadable.
pub fn read_ticket(path: &Path) -> Result<Ticket, UnreadableFile> {
    let unreadable = |error: String| UnreadableFile {
        path: path.to_path_buf(),
        name: file_name_of(path),
        error,
    };
    let content = fs::read_to_string(path).map_err(|e| unreadable(format!("cannot read the file: {}", e)))?;
    let (yaml, body) = split_frontmatter(&content).ok_or_else(|| {
        unreadable("no frontmatter: the file must start with a `---` line and have a closing `---` line".to_string())
    })?;
    let body = body.trim().to_string();

    match serde_yaml::from_str::<TicketFrontmatter>(yaml) {
        Ok(frontmatter) => Ok(Ticket { frontmatter, body, path: path.to_path_buf(), parse_error: None }),
        Err(e) => match fallback_frontmatter(yaml) {
            Some(frontmatter) => Ok(Ticket {
                frontmatter,
                body,
                path: path.to_path_buf(),
                parse_error: Some(e.to_string()),
            }),
            None => Err(unreadable(format!("{} (and its `id` or `status` line cannot be read)", e))),
        },
    }
}

/// Parse a single ticket file. Silent: reporting is done once per load by
/// `load_all`. Returns None for a file that is unreadable.
pub fn parse_ticket(path: &Path) -> Option<Ticket> {
    read_ticket(path).ok()
}

/// Every `.md` file directly in `dir`, sorted by name.
fn markdown_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(dir)
        .max_depth(1)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("md") && e.file_type().is_file())
        .map(|e| e.into_path())
        .collect();
    files.sort();
    files
}

/// Load every ticket file in a directory: the tickets (sorted by order, then
/// id) and the files that cannot be shown as tickets. No `.md` file is skipped
/// silently. Each file that is not fully readable is reported once in the log.
pub fn load_all(dir: &Path) -> LoadResult {
    let mut result = LoadResult::default();
    for path in markdown_files(dir) {
        match read_ticket(&path) {
            Ok(t) => result.tickets.push(t),
            Err(u) => result.unreadable.push(u),
        }
    }

    result.tickets.sort_by(|a, b| {
        compare_order(a.frontmatter.order, b.frontmatter.order)
            .then(a.frontmatter.id.cmp(&b.frontmatter.id))
    });

    for line in result.warnings() {
        warn!("{}", line);
    }
    result
}

/// Load all tickets from a directory, sorted by order then id. Files that
/// cannot be shown as tickets are left out; use `load_all` to get them.
#[cfg_attr(not(test), allow(dead_code))]
pub fn load_tickets(dir: &Path) -> Vec<Ticket> {
    load_all(dir).tickets
}

/// Compare two optional order values: ordered tickets come first (lowest value
/// first), unordered ones (no value) come after them. `0.0` is a normal value.
pub fn compare_order(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Id of the ticket that shows last in a column, or "" for an empty column.
/// Pass it as `after_id` to put a ticket at the bottom.
pub fn last_in_column(column_tickets: &[Ticket]) -> String {
    let mut sorted: Vec<&Ticket> = column_tickets.iter().collect();
    sorted.sort_by(|a, b| {
        compare_order(a.frontmatter.order, b.frontmatter.order)
            .then(a.frontmatter.id.cmp(&b.frontmatter.id))
    });
    sorted
        .last()
        .map(|t| t.frontmatter.id.clone())
        .unwrap_or_default()
}

/// Extract the number from a ticket ID, but only if it belongs to `project_key`.
/// ("SB-007", "SB") → Some(7); ("APP-003", "SB") → None.
/// Each key has its own numbering continuity.
fn id_number(id: &str, project_key: &str) -> Option<u32> {
    id.strip_prefix(project_key)?.strip_prefix('-')?.parse().ok()
}

/// Read `project_key` from Scaffold's `.copier-answers.yml`.
/// Returns None if the file is missing, unparsable, or has no usable key.
pub fn read_project_key(answers_path: &Path) -> Option<String> {
    let content = fs::read_to_string(answers_path).ok()?;
    let value: serde_yaml::Value = serde_yaml::from_str(&content).ok()?;
    let key = value.get("project_key")?.as_str()?.trim();
    if key.is_empty() { None } else { Some(key.to_string()) }
}

/// Default number of digits in a ticket ID number (`APP-001`), as in Scaffold.
pub const DEFAULT_TICKET_ID_DIGITS: usize = 3;

/// Read `ticket_id_digits` from Scaffold's `.copier-answers.yml`.
/// Falls back to 3 if the file is missing or unparsable, or the key is missing
/// or not a positive whole number.
pub fn read_ticket_id_digits(answers_path: &Path) -> usize {
    let digits = fs::read_to_string(answers_path)
        .ok()
        .and_then(|content| serde_yaml::from_str::<serde_yaml::Value>(&content).ok())
        .and_then(|value| value.get("ticket_id_digits").and_then(|v| v.as_u64()));
    match digits {
        Some(n) if n >= 1 => n as usize,
        _ => DEFAULT_TICKET_ID_DIGITS,
    }
}

/// Scan items/, archive/, and private/ for tickets with this project key and
/// return the next ID in that key's own sequence, zero-padded to `digits`.
/// Tickets with other keys are ignored, so a new key starts at 1. IDs written
/// with a different width still count, because only the number is compared.
///
/// A number counts when either the ticket's `id` or its file name (`SB-034.md`)
/// carries it, so a file that cannot be parsed still keeps its number taken.
/// Nothing is logged here.
pub fn next_ticket_id(project_key: &str, digits: usize, items_dir: &Path, archive_dir: &Path) -> String {
    let max_in = |dir: &Path| -> u32 {
        markdown_files(dir)
            .iter()
            .flat_map(|path| {
                let from_name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|stem| id_number(stem, project_key));
                let from_id = parse_ticket(path).and_then(|t| id_number(&t.frontmatter.id, project_key));
                [from_name, from_id]
            })
            .flatten()
            .max()
            .unwrap_or(0)
    };

    let mut max = max_in(items_dir).max(max_in(archive_dir));
    if let Some(private_dir) = items_dir.parent().map(|p| p.join("private")) {
        if private_dir.is_dir() {
            max = max.max(max_in(&private_dir));
        }
    }
    format!("{}-{:0width$}", project_key, max + 1, width = digits)
}

/// True when `id` is a single path segment safe to join under `items/` or `private/`.
pub fn ticket_id_is_safe(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains('\0')
}

/// Neutral title written into a tracked security stub.
pub const SECURITY_STUB_TITLE: &str = "Confidential security ticket";

/// Fixed stub body for a tracked security ticket (points at the private file).
pub fn security_stub_body(id: &str) -> String {
    format!(
        "Details are in `backlog/private/{}.md`, which is not tracked by git.\nIf that file is missing in your copy of the repository, skip this ticket.\n",
        id
    )
}

/// Text a person typed for a new ticket. Scalars go through `yaml_scalar`;
/// lists go through the same list writer edit uses.
pub struct NewTicketText<'a> {
    pub title: &'a str,
    pub status: &'a str,
    pub priority: &'a str,
    pub ticket_type: &'a str,
    pub milestone: &'a str,
    pub dependencies: &'a [String],
    pub ref_adrs: &'a [String],
    pub ref_prds: &'a [String],
    pub ref_docs: &'a [String],
    pub body: &'a str,
}

/// Values taken from `_template.md` to seed the create dialog.
#[derive(Debug, Clone)]
pub struct TemplateSeed {
    pub title: String,
    pub status: String,
    pub priority: String,
    pub ticket_type: String,
    pub milestone: String,
    pub dependencies: Vec<String>,
    pub ref_adrs: Vec<String>,
    pub ref_prds: Vec<String>,
    pub ref_docs: Vec<String>,
    pub body: String,
}

/// Read `_template.md` into dialog seed values.
pub fn load_template_seed(template_path: &Path) -> Result<TemplateSeed, String> {
    let ticket = read_ticket(template_path).map_err(|u| format!("Cannot read template: {}", u.error))?;
    Ok(TemplateSeed {
        title: ticket.frontmatter.title,
        status: ticket.frontmatter.status,
        priority: ticket.frontmatter.priority,
        ticket_type: ticket.frontmatter.ticket_type,
        milestone: ticket.frontmatter.milestone.unwrap_or_default(),
        dependencies: ticket.frontmatter.dependencies,
        ref_adrs: ticket.frontmatter.references.adrs,
        ref_prds: ticket.frontmatter.references.prds,
        ref_docs: ticket.frontmatter.references.docs,
        body: ticket.body,
    })
}

/// Split a comma-separated dialog field into list items (trimmed, empty dropped).
pub fn parse_comma_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// Join list items the way the dialog shows them.
pub fn format_comma_list(items: &[String]) -> String {
    items.join(", ")
}

/// True when `backlog/private/{id}.md` exists next to the items folder.
pub fn private_ticket_exists(items_dir: &Path, id: &str) -> bool {
    if !ticket_id_is_safe(id) {
        return false;
    }
    items_dir
        .parent()
        .map(|backlog| backlog.join("private").join(format!("{}.md", id)).is_file())
        .unwrap_or(false)
}

/// Dependency IDs from `deps` that are not among `known_ids`.
pub fn unknown_dependency_ids(deps: &[String], known_ids: &[String]) -> Vec<String> {
    deps.iter()
        .filter(|id| !known_ids.iter().any(|k| k == *id))
        .cloned()
        .collect()
}

/// Create a new ticket file from the template, with id and status pre-filled.
#[cfg_attr(not(test), allow(dead_code))]
pub fn create_ticket(
    id: &str,
    items_dir: &Path,
    template_path: &Path,
) -> Result<std::path::PathBuf, String> {
    create_ticket_with(id, items_dir, template_path, None)
}

/// Like `create_ticket`, and also writes every dialog field in the same write
/// when given. Scalars go through `yaml_scalar`; lists through the list writer.
pub fn create_ticket_with(
    id: &str,
    items_dir: &Path,
    template_path: &Path,
    text: Option<NewTicketText>,
) -> Result<std::path::PathBuf, String> {
    if !ticket_id_is_safe(id) {
        return Err(format!("Invalid ticket ID: {}", id));
    }
    let template = fs::read_to_string(template_path)
        .map_err(|e| format!("Cannot read template: {}", e))?;

    let template_id = split_frontmatter(&template)
        .and_then(|(yaml, _)| serde_yaml::from_str::<serde_yaml::Value>(yaml).ok())
        .and_then(|v| v["id"].as_str().map(String::from))
        .unwrap_or_else(|| "APP-000".to_string());
    let mut content = template.replacen(&template_id, id, 1);

    if let Some(text) = text {
        let (lines, _body) = split_ticket(&content, template_path)?;
        let security = text.ticket_type == "security";
        let stub_body = security.then(|| security_stub_body(id));
        let fields = EditFields {
            title: if security {
                SECURITY_STUB_TITLE.to_string()
            } else {
                text.title.to_string()
            },
            priority: text.priority.to_string(),
            ticket_type: text.ticket_type.to_string(),
            milestone: text.milestone.to_string(),
            dependencies: text.dependencies.to_vec(),
            ref_adrs: text.ref_adrs.to_vec(),
            ref_prds: text.ref_prds.to_vec(),
            ref_docs: text.ref_docs.to_vec(),
            body: if security {
                stub_body.clone().unwrap_or_default()
            } else {
                text.body.to_string()
            },
        };
        let mut lines = apply_edit_fields(lines, &fields)?;
        // Status is not an edit-dialog field write; create sets it explicitly.
        lines = set_or_insert_scalar(lines, "status", text.status, InsertAnchor::AfterKey("title"));
        content = assemble(&lines, &body_for_write(&fields.body));
    }

    let filename = format!("{}.md", id);
    let dest = items_dir.join(&filename);

    if dest.exists() {
        return Err(format!("File already exists: {:?}", dest));
    }

    fs::write(&dest, content).map_err(|e| format!("Cannot write {:?}: {}", dest, e))?;
    Ok(dest)
}

/// Create a ticket from the template and place it at the bottom of its column
/// (the OPEN column, where new tickets start). A ticket made on the board
/// always appears somewhere, so it always gets an order that matches. The
/// template itself carries no `order`, which keeps tickets created by hand or
/// by an agent unordered.
#[cfg_attr(not(test), allow(dead_code))]
pub fn create_ticket_in_column(
    id: &str,
    items_dir: &Path,
    template_path: &Path,
    column_tickets: &[Ticket],
) -> Result<std::path::PathBuf, String> {
    create_ticket_in_column_with(id, items_dir, template_path, column_tickets, None)
}

/// Like `create_ticket_in_column`, with every dialog field written into the
/// new file in its first write. `column_tickets` must be the tickets already
/// in the status column chosen in the dialog (SB-025 order rules).
pub fn create_ticket_in_column_with(
    id: &str,
    items_dir: &Path,
    template_path: &Path,
    column_tickets: &[Ticket],
    text: Option<NewTicketText>,
) -> Result<std::path::PathBuf, String> {
    let path = create_ticket_with(id, items_dir, template_path, text)?;
    let after_id = last_in_column(column_tickets);
    let writes = place_in_column(&after_id, id, column_tickets);
    write_orders(items_dir, &writes, id, column_tickets)?;
    Ok(path)
}

/// Write the orders `place_in_column` computed. Files that cannot be parsed
/// are never written (they have to be repaired first), so they are skipped.
/// The ticket being placed (`placed_id`) is always written.
fn write_orders(
    items_dir: &Path,
    writes: &[(String, f64)],
    placed_id: &str,
    column_tickets: &[Ticket],
) -> Result<(), String> {
    for (ticket_id, order) in writes {
        let broken = ticket_id != placed_id
            && column_tickets
                .iter()
                .any(|t| t.frontmatter.id == *ticket_id && t.is_broken());
        if broken {
            continue;
        }
        let target = items_dir.join(format!("{}.md", ticket_id));
        write_order(&target, *order)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Drag-and-drop placement, status changes, and ticket file writers
// ---------------------------------------------------------------------------

/// Gap below which two neighbouring order values are considered too close.
const REBALANCE_THRESHOLD: f64 = 0.001;

/// Rebuild a ticket file from its frontmatter lines and body. `yaml_lines`
/// come from splitting the text between the two `---` delimiters, so the first
/// line is empty. The closing delimiter always goes on its own line.
fn assemble(yaml_lines: &[String], body: &str) -> String {
    format!("---{}\n---{}", yaml_lines.join("\n"), body)
}

/// Split a ticket file into its frontmatter lines and body. Only delimiter
/// lines split the file. A file whose frontmatter is not valid YAML is refused:
/// nothing may be written into it until it is repaired (see `repair_title`).
fn split_ticket(content: &str, path: &Path) -> Result<(Vec<String>, String), String> {
    let (yaml, body) = split_frontmatter(content)
        .ok_or_else(|| format!("No frontmatter in {:?}", path))?;
    if let Err(e) = serde_yaml::from_str::<serde_yaml::Value>(yaml) {
        return Err(format!(
            "{:?} has invalid YAML and was not changed. Repair its title line first: {}",
            path, e
        ));
    }
    Ok((yaml.lines().map(String::from).collect(), body.to_string()))
}

/// Turn a value into the text that goes after `key: ` in the frontmatter.
///
/// The value is written plain only when reading the line back with
/// `serde_yaml` gives exactly the same text, as text (so `1.0`, `true`, `null`,
/// an empty value, leading or trailing spaces, `: ` and ` #` all get quoted).
/// Otherwise it is wrapped in single quotes with every single quote doubled.
/// No list of special characters is involved. A line break in the value
/// becomes a space, because a title is one line.
pub fn yaml_scalar(value: &str) -> String {
    let value = single_line(value);
    if reads_back_as(&value, &value) {
        return value;
    }
    let quoted = format!("'{}'", value.replace('\'', "''"));
    if reads_back_as(&quoted, &value) {
        return quoted;
    }
    // Control characters cannot sit in a single-quoted scalar. Let the YAML
    // library escape the value in double quotes.
    serde_yaml::to_string(&value)
        .map(|s| s.trim_end().to_string())
        .unwrap_or(quoted)
}

/// Replace line breaks with spaces.
fn single_line(value: &str) -> String {
    value.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

/// Does `key: {scalar}` read back as the text `expected`?
fn reads_back_as(scalar: &str, expected: &str) -> bool {
    match serde_yaml::from_str::<serde_yaml::Value>(&format!("k: {}", scalar)) {
        Ok(serde_yaml::Value::Mapping(m)) => {
            m.len() == 1 && matches!(m.get("k"), Some(serde_yaml::Value::String(s)) if s == expected)
        }
        _ => false,
    }
}

/// The text a frontmatter line holds for `key`, as a reader sees it. None when
/// the line cannot be parsed or holds something that is not a scalar.
fn decoded_scalar(line: &str, key: &str) -> Option<String> {
    match serde_yaml::from_str::<serde_yaml::Value>(line) {
        Ok(serde_yaml::Value::Mapping(m)) => match m.get(key)? {
            serde_yaml::Value::String(s) => Some(s.clone()),
            serde_yaml::Value::Null => Some(String::new()),
            serde_yaml::Value::Number(n) => Some(n.to_string()),
            serde_yaml::Value::Bool(b) => Some(b.to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// The frontmatter line for `key` with the value `new`. When the old line
/// already holds that value, it is returned untouched, byte for byte.
fn scalar_line(old_line: &str, key: &str, new: &str) -> String {
    if decoded_scalar(old_line, key).as_deref() == Some(single_line(new).as_str()) {
        old_line.to_string()
    } else {
        format!("{}: {}", key, yaml_scalar(new))
    }
}

/// Repair a ticket whose frontmatter is not valid YAML because of its title
/// line. Only the `title:` line is rewritten, with the text after `title:`
/// (trimmed) put through `yaml_scalar`; every other byte of the file stays as
/// it was. Nothing is written unless the repaired frontmatter parses as a
/// ticket, so a file broken somewhere else is left alone and an error is returned.
pub fn repair_title(path: &Path) -> Result<(), String> {
    let content = fs::read_to_string(path).map_err(|e| format!("Cannot read {:?}: {}", path, e))?;
    let range = locate_frontmatter(&content).ok_or_else(|| format!("No frontmatter in {:?}", path))?;

    // Find the title line inside the frontmatter, as byte offsets.
    let mut offset = range.yaml_start;
    let mut found: Option<(usize, usize)> = None;
    for line in content[range.yaml_start..range.yaml_end].split_inclusive('\n') {
        if line.starts_with("title:") {
            let end = offset + line.trim_end_matches(['\n', '\r']).len();
            found = Some((offset, end));
            break;
        }
        offset += line.len();
    }
    let (start, end) = found.ok_or_else(|| format!("{:?} has no title line to repair", path))?;

    let old_line = &content[start..end];
    let raw = old_line["title:".len()..].trim();
    let new_line = format!("title: {}", yaml_scalar(raw));
    let repaired = format!("{}{}{}", &content[..start], new_line, &content[end..]);

    let (yaml, _) = split_frontmatter(&repaired).ok_or_else(|| format!("No frontmatter in {:?}", path))?;
    serde_yaml::from_str::<TicketFrontmatter>(yaml).map_err(|e| {
        format!("Repairing the title line would not fix {:?}; it is left unchanged: {}", path, e)
    })?;
    if repaired == content {
        return Ok(());
    }
    fs::write(path, repaired).map_err(|e| format!("Cannot write {:?}: {}", path, e))
}

/// Write a new `status` value into a ticket's frontmatter on disk.
/// Rewrites only the `status:` line; all other content is preserved verbatim.
pub fn write_status(path: &Path, new_status: &str) -> Result<(), String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Cannot read {:?}: {}", path, e))?;
    let (lines, body) = split_ticket(&content, path)?;

    let new_lines: Vec<String> = lines
        .into_iter()
        .map(|line| {
            if line.starts_with("status:") {
                format!("status: {}", new_status)
            } else {
                line
            }
        })
        .collect();

    fs::write(path, assemble(&new_lines, &body))
        .map_err(|e| format!("Cannot write {:?}: {}", path, e))
}

/// Set `order` in a list of frontmatter lines: replace the line if the ticket
/// has one, otherwise add it at the end.
fn set_order_line(lines: Vec<String>, new_order: f64) -> Vec<String> {
    let mut written = false;
    let mut out: Vec<String> = lines
        .into_iter()
        .map(|line| {
            if line.starts_with("order:") {
                written = true;
                format!("order: {:.6}", new_order)
            } else {
                line
            }
        })
        .collect();
    if !written {
        while out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
            out.pop();
        }
        out.push(format!("order: {:.6}", new_order));
    }
    out
}

/// Write both `status` and `order` in a single pass to avoid two reads/writes.
pub fn write_status_and_order(path: &Path, new_status: &str, new_order: f64) -> Result<(), String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Cannot read {:?}: {}", path, e))?;
    let (lines, body) = split_ticket(&content, path)?;

    let with_status: Vec<String> = lines
        .into_iter()
        .map(|line| {
            if line.starts_with("status:") {
                format!("status: {}", new_status)
            } else {
                line
            }
        })
        .collect();

    let new_lines = set_order_line(with_status, new_order);
    fs::write(path, assemble(&new_lines, &body))
        .map_err(|e| format!("Cannot write {:?}: {}", path, e))
}

/// Write a new `order` value into a ticket's frontmatter on disk.
/// Replaces the `order:` line, or adds one when the ticket has none. All other
/// content is preserved verbatim.
pub fn write_order(path: &Path, new_order: f64) -> Result<(), String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Cannot read {:?}: {}", path, e))?;
    let (lines, body) = split_ticket(&content, path)?;
    let new_lines = set_order_line(lines, new_order);
    fs::write(path, assemble(&new_lines, &body))
        .map_err(|e| format!("Cannot write {:?}: {}", path, e))
}

/// Write a new `milestone` value into a ticket's frontmatter on disk.
/// Replaces the `milestone:` line, or adds one before `dependencies:` (or at
/// the end) when the ticket has none. Everything else is preserved verbatim.
pub fn write_milestone(path: &Path, milestone: &str) -> Result<(), String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Cannot read {:?}: {}", path, e))?;
    let (lines, body) = split_ticket(&content, path)?;
    let new_line = format!("milestone: {}", yaml_scalar(milestone));

    let mut written = false;
    let mut out: Vec<String> = lines
        .into_iter()
        .map(|line| {
            if line.starts_with("milestone:") {
                written = true;
                scalar_line(&line, "milestone", milestone)
            } else {
                line
            }
        })
        .collect();
    if !written {
        match out.iter().position(|l| l.starts_with("dependencies:")) {
            Some(i) => out.insert(i, new_line),
            None => {
                while out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
                    out.pop();
                }
                out.push(new_line);
            }
        }
    }
    fs::write(path, assemble(&out, &body))
        .map_err(|e| format!("Cannot write {:?}: {}", path, e))
}

/// Edit a ticket's user-facing fields in one pass.
/// Only the listed fields are touched; all other frontmatter and the body
/// are preserved verbatim. Missing keys are inserted when the dialog sets them.
pub struct EditFields {
    pub title: String,
    pub priority: String,
    pub ticket_type: String,
    pub milestone: String,
    pub dependencies: Vec<String>,
    pub ref_adrs: Vec<String>,
    pub ref_prds: Vec<String>,
    pub ref_docs: Vec<String>,
    pub body: String,
}

pub fn write_fields(path: &Path, fields: &EditFields) -> Result<(), String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Cannot read {:?}: {}", path, e))?;
    let (lines, old_body) = split_ticket(&content, path)?;
    let new_lines = apply_edit_fields(lines, fields)?;
    // Keep the body bytes when the dialog text matches what was loaded (trimmed).
    let new_body = if old_body.trim() == fields.body.trim() {
        old_body
    } else {
        body_for_write(&fields.body)
    };
    fs::write(path, assemble(&new_lines, &new_body))
        .map_err(|e| format!("Cannot write {:?}: {}", path, e))
}

fn body_for_write(body: &str) -> String {
    if body.is_empty() {
        String::new()
    } else {
        format!("\n{}", body.trim_start_matches('\n'))
    }
}

/// Where to put a missing frontmatter scalar line.
enum InsertAnchor {
    AfterKey(&'static str),
    BeforeKey(&'static str),
    BeforeReferencesOrEnd,
}

fn apply_edit_fields(lines: Vec<String>, fields: &EditFields) -> Result<Vec<String>, String> {
    let mut lines = set_or_insert_scalar(lines, "title", &fields.title, InsertAnchor::AfterKey("id"));
    lines = set_or_insert_scalar(lines, "priority", &fields.priority, InsertAnchor::AfterKey("status"));
    lines = set_or_insert_scalar(lines, "type", &fields.ticket_type, InsertAnchor::AfterKey("status"));
    lines = set_or_insert_scalar(
        lines,
        "milestone",
        &fields.milestone,
        InsertAnchor::BeforeKey("dependencies"),
    );
    lines = set_or_replace_list(lines, "dependencies", &fields.dependencies)?;
    let refs_needed = references_block_range(&lines).is_some()
        || !fields.ref_adrs.is_empty()
        || !fields.ref_prds.is_empty()
        || !fields.ref_docs.is_empty();
    if refs_needed {
        lines = ensure_references_block(lines);
        lines = set_or_replace_nested_list(lines, "adrs", &fields.ref_adrs)?;
        lines = set_or_replace_nested_list(lines, "prds", &fields.ref_prds)?;
        lines = set_or_replace_nested_list(lines, "docs", &fields.ref_docs)?;
    }
    Ok(lines)
}

/// Rewrite existing top-level scalar lines for the given keys; leave others alone.
fn rewrite_scalar_keys(lines: Vec<String>, pairs: &[(&str, &str)]) -> Vec<String> {
    lines
        .into_iter()
        .map(|line| {
            for &(key, value) in pairs {
                let prefix = format!("{}:", key);
                if line.starts_with(&prefix) {
                    return scalar_line(&line, key, value);
                }
            }
            line
        })
        .collect()
}

/// Replace an existing top-level scalar, or insert it when missing.
/// A missing key is left missing when `value` is empty, so an untouched
/// save stays byte-identical.
fn set_or_insert_scalar(lines: Vec<String>, key: &str, value: &str, anchor: InsertAnchor) -> Vec<String> {
    let prefix = format!("{}:", key);
    if lines.iter().any(|l| l.starts_with(&prefix)) {
        return rewrite_scalar_keys(lines, &[(key, value)]);
    }
    if value.is_empty() {
        return lines;
    }
    let new_line = format!("{}: {}", key, yaml_scalar(value));
    insert_line(lines, new_line, anchor)
}

fn insert_line(mut lines: Vec<String>, new_line: String, anchor: InsertAnchor) -> Vec<String> {
    let idx = match anchor {
        InsertAnchor::AfterKey(after) => {
            let prefix = format!("{}:", after);
            lines.iter().position(|l| l.starts_with(&prefix)).map(|i| i + 1)
        }
        InsertAnchor::BeforeKey(before) => {
            let prefix = format!("{}:", before);
            lines.iter().position(|l| l.starts_with(&prefix))
        }
        InsertAnchor::BeforeReferencesOrEnd => lines
            .iter()
            .position(|l| l.starts_with("references:"))
            .or_else(|| lines.iter().position(|l| l.starts_with("order:"))),
    };
    match idx {
        Some(i) => {
            lines.insert(i, new_line);
            lines
        }
        None => {
            while lines.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
                lines.pop();
            }
            lines.push(new_line);
            lines
        }
    }
}

/// How a YAML list appears in the file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ListStyle {
    Flow,
    Block,
}

fn flow_list_text(items: &[String]) -> String {
    if items.is_empty() {
        "[]".to_string()
    } else {
        let inner: Vec<String> = items.iter().map(|s| yaml_scalar(s)).collect();
        format!("[{}]", inner.join(", "))
    }
}

fn decoded_string_list(value: &serde_yaml::Value) -> Option<Vec<String>> {
    match value {
        serde_yaml::Value::Sequence(seq) => {
            let mut out = Vec::with_capacity(seq.len());
            for v in seq {
                match v {
                    serde_yaml::Value::String(s) => out.push(s.clone()),
                    serde_yaml::Value::Number(n) => out.push(n.to_string()),
                    serde_yaml::Value::Bool(b) => out.push(b.to_string()),
                    serde_yaml::Value::Null => out.push(String::new()),
                    _ => return None,
                }
            }
            Some(out)
        }
        serde_yaml::Value::Null => Some(Vec::new()),
        _ => None,
    }
}

fn lists_equal(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x == y)
}

/// Span of a top-level list key: `(start_idx, end_exclusive, style)`.
fn top_level_list_span(lines: &[String], key: &str) -> Option<(usize, usize, ListStyle)> {
    let prefix = format!("{}:", key);
    let start = lines.iter().position(|l| l.starts_with(&prefix))?;
    let after = lines[start][prefix.len()..].trim();
    if after.is_empty() {
        let mut end = start + 1;
        while end < lines.len() {
            let l = &lines[end];
            if l.is_empty() {
                break;
            }
            let trimmed = l.trim_start();
            if !l.starts_with(' ') && !l.starts_with('\t') {
                break;
            }
            if trimmed.starts_with('-') || trimmed.is_empty() {
                end += 1;
                continue;
            }
            break;
        }
        Some((start, end, ListStyle::Block))
    } else {
        Some((start, start + 1, ListStyle::Flow))
    }
}

fn current_top_level_list(lines: &[String], key: &str) -> Option<(usize, usize, ListStyle, Vec<String>)> {
    let (start, end, style) = top_level_list_span(lines, key)?;
    let yaml = lines[start..end].join("\n");
    let value: serde_yaml::Value = serde_yaml::from_str(&yaml).ok()?;
    let mapping = value.as_mapping()?;
    let list = decoded_string_list(mapping.get(serde_yaml::Value::String(key.into()))?)?;
    Some((start, end, style, list))
}

fn block_list_lines(key: &str, items: &[String], indent: &str, item_indent: &str) -> Vec<String> {
    // An empty block list is written as flow `[]` so the file still parses as a
    // sequence (a bare `key:` is YAML null and fails Vec deserialization).
    if items.is_empty() {
        return vec![format!("{}{}: []", indent, key)];
    }
    let mut out = vec![format!("{}{}:", indent, key)];
    for item in items {
        out.push(format!("{}- {}", item_indent, yaml_scalar(item)));
    }
    out
}

fn set_or_replace_list(mut lines: Vec<String>, key: &str, items: &[String]) -> Result<Vec<String>, String> {
    if let Some((start, end, style, current)) = current_top_level_list(&lines, key) {
        if lists_equal(&current, items) {
            return Ok(lines);
        }
        let replacement = match style {
            ListStyle::Flow => vec![format!("{}: {}", key, flow_list_text(items))],
            ListStyle::Block => block_list_lines(key, items, "", "  "),
        };
        lines.splice(start..end, replacement);
        return Ok(lines);
    }
    // Key line exists but is not a decodeable list: replace that span.
    if let Some((start, end, style)) = top_level_list_span(&lines, key) {
        let replacement = match style {
            ListStyle::Flow => vec![format!("{}: {}", key, flow_list_text(items))],
            ListStyle::Block => block_list_lines(key, items, "", "  "),
        };
        lines.splice(start..end, replacement);
        return Ok(lines);
    }
    if items.is_empty() {
        return Ok(lines);
    }
    let new_line = format!("{}: {}", key, flow_list_text(items));
    Ok(insert_line(lines, new_line, InsertAnchor::BeforeReferencesOrEnd))
}

fn references_block_range(lines: &[String]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| l.starts_with("references:"))?;
    let mut end = start + 1;
    while end < lines.len() {
        let l = &lines[end];
        if l.is_empty() {
            break;
        }
        if !l.starts_with(' ') && !l.starts_with('\t') {
            break;
        }
        end += 1;
    }
    Some((start, end))
}

fn ensure_references_block(mut lines: Vec<String>) -> Vec<String> {
    if references_block_range(&lines).is_some() {
        return lines;
    }
    let block = [
        "references:".to_string(),
        "  adrs: []".to_string(),
        "  prds: []".to_string(),
        "  docs: []".to_string(),
    ];
    let idx = lines.iter().position(|l| l.starts_with("order:"));
    match idx {
        Some(i) => {
            for (n, line) in block.into_iter().enumerate() {
                lines.insert(i + n, line);
            }
        }
        None => {
            while lines.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
                lines.pop();
            }
            lines.extend(block);
        }
    }
    lines
}

fn nested_list_span(lines: &[String], key: &str) -> Option<(usize, usize, ListStyle)> {
    let (ref_start, ref_end) = references_block_range(lines)?;
    let prefix = format!("  {}:", key);
    let start = (ref_start + 1..ref_end).find(|&i| lines[i].starts_with(&prefix))?;
    let after = lines[start][prefix.len()..].trim();
    if after.is_empty() {
        let mut end = start + 1;
        while end < ref_end {
            let l = &lines[end];
            let indent = l.len() - l.trim_start().len();
            if indent >= 4 && (l.trim_start().starts_with('-') || l.trim().is_empty()) {
                end += 1;
                continue;
            }
            break;
        }
        Some((start, end, ListStyle::Block))
    } else {
        Some((start, start + 1, ListStyle::Flow))
    }
}

fn current_nested_list(lines: &[String], key: &str) -> Option<(usize, usize, ListStyle, Vec<String>)> {
    let (start, end, style) = nested_list_span(lines, key)?;
    let list = match style {
        ListStyle::Flow => {
            let prefix = format!("  {}:", key);
            let raw = lines[start][prefix.len()..].trim();
            let value: serde_yaml::Value = serde_yaml::from_str(&format!("k: {}", raw)).ok()?;
            decoded_string_list(value.as_mapping()?.get("k")?)?
        }
        ListStyle::Block => {
            let mut y = String::from("k:\n");
            for line in &lines[start + 1..end] {
                let rest = line.strip_prefix("  ").unwrap_or(line.as_str());
                y.push_str(rest);
                y.push('\n');
            }
            let value: serde_yaml::Value = serde_yaml::from_str(&y).ok()?;
            decoded_string_list(value.as_mapping()?.get("k")?)?
        }
    };
    Some((start, end, style, list))
}

fn set_or_replace_nested_list(mut lines: Vec<String>, key: &str, items: &[String]) -> Result<Vec<String>, String> {
    if let Some((start, end, style, current)) = current_nested_list(&lines, key) {
        if lists_equal(&current, items) {
            return Ok(lines);
        }
        let replacement = match style {
            ListStyle::Flow => vec![format!("  {}: {}", key, flow_list_text(items))],
            ListStyle::Block => block_list_lines(key, items, "  ", "    "),
        };
        lines.splice(start..end, replacement);
        return Ok(lines);
    }
    // Nested key line exists but is not decodeable: replace that span.
    if let Some((start, end, style)) = nested_list_span(&lines, key) {
        let replacement = match style {
            ListStyle::Flow => vec![format!("  {}: {}", key, flow_list_text(items))],
            ListStyle::Block => block_list_lines(key, items, "  ", "    "),
        };
        lines.splice(start..end, replacement);
        return Ok(lines);
    }
    // Key missing inside references: insert only when the dialog sets items.
    if items.is_empty() {
        return Ok(lines);
    }
    if let Some((_rs, re)) = references_block_range(&lines) {
        lines.insert(re, format!("  {}: {}", key, flow_list_text(items)));
        return Ok(lines);
    }
    Err(format!("references block missing while writing {}", key))
}

/// Decide the order values to write when `dragged_id` is placed in a column.
///
/// `after_id` is the ticket it should appear after, or "" for the top of the
/// column. An id that isn't in the column means "at the bottom". When
/// `after_id` is the dragged ticket's own id, the card stays exactly where it
/// is. The dragged ticket may or may not already be in `column_tickets`.
///
/// The result lists `(ticket id, order)` pairs to write. It always contains
/// the dragged ticket, so a placement made on the board never leaves a ticket
/// without an order. Tickets without an order sort after ordered ones, so when
/// the ticket lands below some of them, those get orders too. That keeps the
/// saved order the same as what the board shows.
///
/// `0.0` is an ordinary value here. Only a missing `order` means unordered.
pub fn place_in_column(after_id: &str, dragged_id: &str, column_tickets: &[Ticket]) -> Vec<(String, f64)> {
    let mut others: Vec<&Ticket> = column_tickets
        .iter()
        .filter(|t| t.frontmatter.id != dragged_id)
        .collect();
    others.sort_by(|a, b| {
        compare_order(a.frontmatter.order, b.frontmatter.order)
            .then(a.frontmatter.id.cmp(&b.frontmatter.id))
    });

    // Insert position: 0 is the top, k + 1 is just after others[k].
    let idx = if after_id.is_empty() {
        0
    } else if after_id == dragged_id {
        // "After itself" means the card stays where it is (SB-023): keep its
        // current order and touch nothing else. A dragged id that is not in
        // this column at all still falls through to the bottom.
        if let Some(t) = column_tickets.iter().find(|t| t.frontmatter.id == dragged_id) {
            if let Some(order) = t.frontmatter.order {
                return vec![(dragged_id.to_string(), order)];
            }
        }
        others.len()
    } else {
        others
            .iter()
            .position(|t| t.frontmatter.id == after_id)
            .map(|p| p + 1)
            .unwrap_or(others.len())
    };

    // Ordered tickets come first, so this is the number of leading ones.
    let ordered = others.iter().take_while(|t| t.frontmatter.order.is_some()).count();

    let mut writes: Vec<(String, f64)> = Vec::new();
    let new_order = if idx <= ordered {
        let prev = if idx > 0 { others[idx - 1].frontmatter.order } else { None };
        let next = if idx < ordered { others[idx].frontmatter.order } else { None };
        match (prev, next) {
            (None, None) => 1.0,
            (None, Some(n)) => n - 1.0,
            (Some(p), None) => p + 1.0,
            (Some(p), Some(n)) => (p + n) / 2.0,
        }
    } else {
        // Landing below unordered tickets: number them after the last ordered one.
        let base = if ordered > 0 {
            others[ordered - 1].frontmatter.order.unwrap_or(0.0)
        } else {
            0.0
        };
        for (n, t) in others[ordered..idx].iter().enumerate() {
            writes.push((t.frontmatter.id.clone(), base + (n + 1) as f64));
        }
        base + (idx - ordered + 1) as f64
    };
    writes.push((dragged_id.to_string(), new_order));

    // The column as it will look: every ticket that has an order, top to bottom.
    let mut sequence: Vec<(String, Option<f64>)> = others
        .iter()
        .map(|t| {
            let order = writes
                .iter()
                .find(|(id, _)| *id == t.frontmatter.id)
                .map(|(_, o)| *o)
                .or(t.frontmatter.order);
            (t.frontmatter.id.clone(), order)
        })
        .collect();
    sequence.insert(idx, (dragged_id.to_string(), Some(new_order)));
    let ordered_part: Vec<&(String, Option<f64>)> = sequence
        .iter()
        .take_while(|(_, o)| o.is_some())
        .collect();

    // Neighbours that ended up too close together (or equal): renumber 1, 2, 3...
    let crowded = ordered_part.windows(2).any(|w| {
        let a = w[0].1.unwrap_or(0.0);
        let b = w[1].1.unwrap_or(0.0);
        (b - a).abs() < REBALANCE_THRESHOLD
    });
    if crowded {
        return ordered_part
            .iter()
            .enumerate()
            .map(|(i, (id, _))| (id.clone(), (i + 1) as f64))
            .collect();
    }

    writes
}

/// Move a ticket to `new_status` at the bottom of that column — the same disk
/// write as dragging the card onto the last position in the column. Used by
/// the edit-dialog status drop-down.
pub fn apply_status_change(
    items_dir: &Path,
    ticket_id: &str,
    new_status: &str,
    all_tickets: &[Ticket],
) -> Result<f64, String> {
    let column_tickets: Vec<Ticket> = all_tickets
        .iter()
        .filter(|t| t.frontmatter.status.eq_ignore_ascii_case(new_status))
        .cloned()
        .collect();
    let after_id = last_in_column(&column_tickets);
    apply_drop(items_dir, ticket_id, &after_id, new_status, &column_tickets)
}

/// Place a ticket in a column and save the result: the ticket's own file gets
/// its new status and order, and any other file whose order has to change gets
/// that too. Returns the order written for the dragged ticket.
pub fn apply_drop(
    items_dir: &Path,
    dragged_id: &str,
    after_id: &str,
    status: &str,
    column_tickets: &[Ticket],
) -> Result<f64, String> {
    let writes = place_in_column(after_id, dragged_id, column_tickets);

    let dragged_order = writes
        .iter()
        .find(|(id, _)| id == dragged_id)
        .map(|(_, o)| *o)
        .ok_or_else(|| format!("No order computed for {}", dragged_id))?;

    // The dragged ticket first: if its file is missing, nothing else is touched.
    let dragged_path = items_dir.join(format!("{}.md", dragged_id));
    if !dragged_path.exists() {
        return Err(format!("Ticket file not found: {:?}", dragged_path));
    }

    // No-op guard (SB-023): a drop that would leave every file exactly as it is
    // on disk — same status, and every computed order already the one the file
    // holds, compared numerically so 2.0 == 2.000000 — writes nothing at all:
    // no fs::write, so neither content nor modification time changes.
    if drop_changes_nothing(items_dir, dragged_id, status, &writes) {
        return Ok(dragged_order);
    }

    write_status_and_order(&dragged_path, status, dragged_order)?;

    // Files that cannot be parsed are never written, so they are skipped.
    let others: Vec<(String, f64)> = writes.iter().filter(|(id, _)| id != dragged_id).cloned().collect();
    write_orders(items_dir, &others, dragged_id, column_tickets)?;

    Ok(dragged_order)
}

/// True when every file a drop would write already holds exactly those values:
/// the dragged ticket's status, and each written order compared numerically.
/// Reads only, so a no-op leaves content and mtime untouched.
fn drop_changes_nothing(items_dir: &Path, dragged_id: &str, status: &str, writes: &[(String, f64)]) -> bool {
    writes.iter().all(|(id, order)| {
        match parse_ticket(&items_dir.join(format!("{}.md", id))) {
            Some(t) => (id != dragged_id || t.frontmatter.status == status) && t.frontmatter.order == Some(*order),
            None => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str, content: Option<&str>) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("qctrl-test-{}-{}", std::process::id(), name));
        let _ = fs::remove_file(&path);
        if let Some(c) = content {
            fs::write(&path, c).unwrap();
        }
        path
    }

    #[test]
    fn reads_project_key() {
        let p = temp_file("ok.yaml", Some("# comment\nproject_key: RC\n_commit: v1.0.0\n"));
        assert_eq!(read_project_key(&p), Some("RC".to_string()));
    }

    #[test]
    fn missing_file_gives_none() {
        let p = temp_file("missing.yaml", None);
        assert_eq!(read_project_key(&p), None);
    }

    #[test]
    fn missing_or_empty_key_gives_none() {
        let p = temp_file("nokey.yaml", Some("_commit: v1.0.0\n"));
        assert_eq!(read_project_key(&p), None);
        let p = temp_file("empty.yaml", Some("project_key: \"\"\n"));
        assert_eq!(read_project_key(&p), None);
    }

    #[test]
    fn invalid_yaml_gives_none() {
        let p = temp_file("bad.yaml", Some("project_key: [unclosed\n"));
        assert_eq!(read_project_key(&p), None);
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("qctrl-test-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_ticket(dir: &Path, id: &str) {
        let content = format!("---\nid: {}\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\n---\n\nbody\n", id);
        fs::write(dir.join(format!("{}.md", id)), content).unwrap();
    }

    #[test]
    fn id_number_only_matches_own_key() {
        assert_eq!(id_number("SB-007", "SB"), Some(7));
        assert_eq!(id_number("APP-003", "SB"), None);
        assert_eq!(id_number("SB-007", "S"), None);
        assert_eq!(id_number("SB-007", "SBX"), None);
    }

    #[test]
    fn numbering_continues_within_a_key() {
        let items = temp_dir("items-a");
        let archive = temp_dir("archive-a");
        write_ticket(&items, "SB-001");
        write_ticket(&items, "SB-023");
        write_ticket(&archive, "SB-012");
        assert_eq!(next_ticket_id("SB", 3, &items, &archive), "SB-024");
    }

    #[test]
    fn new_key_starts_at_001() {
        let items = temp_dir("items-b");
        let archive = temp_dir("archive-b");
        write_ticket(&items, "SB-023");
        assert_eq!(next_ticket_id("APP", 3, &items, &archive), "APP-001");
    }

    #[test]
    fn keys_keep_separate_sequences() {
        let items = temp_dir("items-c");
        let archive = temp_dir("archive-c");
        write_ticket(&items, "SB-023");
        write_ticket(&items, "APP-001");
        write_ticket(&archive, "APP-004");
        assert_eq!(next_ticket_id("SB", 3, &items, &archive), "SB-024");
        assert_eq!(next_ticket_id("APP", 3, &items, &archive), "APP-005");
    }

    #[test]
    fn reads_ticket_id_digits() {
        let p = temp_file("digits-ok.yaml", Some("project_key: RC\nticket_id_digits: 4\n"));
        assert_eq!(read_ticket_id_digits(&p), 4);
    }

    #[test]
    fn ticket_id_digits_falls_back_to_3() {
        let p = temp_file("digits-missing-file.yaml", None);
        assert_eq!(read_ticket_id_digits(&p), 3);
        let p = temp_file("digits-nokey.yaml", Some("project_key: RC\n"));
        assert_eq!(read_ticket_id_digits(&p), 3);
        let p = temp_file("digits-bad-yaml.yaml", Some("ticket_id_digits: [unclosed\n"));
        assert_eq!(read_ticket_id_digits(&p), 3);
    }

    #[test]
    fn invalid_ticket_id_digits_fall_back_to_3() {
        for (name, content) in [
            ("digits-zero.yaml", "ticket_id_digits: 0\n"),
            ("digits-negative.yaml", "ticket_id_digits: -2\n"),
            ("digits-fraction.yaml", "ticket_id_digits: 3.5\n"),
            ("digits-text.yaml", "ticket_id_digits: four\n"),
            ("digits-empty.yaml", "ticket_id_digits:\n"),
        ] {
            let p = temp_file(name, Some(content));
            assert_eq!(read_ticket_id_digits(&p), 3, "{}", name);
        }
    }

    #[test]
    fn next_id_uses_the_configured_width() {
        let items = temp_dir("items-d");
        let archive = temp_dir("archive-d");
        write_ticket(&items, "SB-023");
        assert_eq!(next_ticket_id("SB", 4, &items, &archive), "SB-0024");
        assert_eq!(next_ticket_id("SB", 5, &items, &archive), "SB-00024");
        assert_eq!(next_ticket_id("SB", 1, &items, &archive), "SB-24");
    }

    #[test]
    fn mixed_widths_still_count_and_wide_numbers_grow() {
        let items = temp_dir("items-e");
        let archive = temp_dir("archive-e");
        write_ticket(&items, "SB-023");
        write_ticket(&items, "SB-0150");
        assert_eq!(next_ticket_id("SB", 3, &items, &archive), "SB-151");
        assert_eq!(next_ticket_id("SB", 4, &items, &archive), "SB-0151");
        write_ticket(&archive, "SB-999");
        write_ticket(&archive, "SB-1000");
        assert_eq!(next_ticket_id("SB", 3, &items, &archive), "SB-1001");
    }

    // --- order handling (SB-025) -------------------------------------------

    /// Write a ticket with an optional order line. None leaves the key out.
    fn write_ordered(dir: &Path, id: &str, status: &str, order: Option<&str>) {
        let order_line = order.map(|o| format!("order: {}\n", o)).unwrap_or_default();
        let content = format!(
            "---\nid: {}\ntitle: t\nstatus: {}\ntype: feature\npriority: must\n{}---\n\nbody\n",
            id, status, order_line
        );
        fs::write(dir.join(format!("{}.md", id)), content).unwrap();
    }

    fn column(dir: &Path, status: &str) -> Vec<Ticket> {
        load_tickets(dir)
            .into_iter()
            .filter(|t| t.frontmatter.status == status)
            .collect()
    }

    fn ids(tickets: &[Ticket]) -> Vec<String> {
        tickets.iter().map(|t| t.frontmatter.id.clone()).collect()
    }

    fn order_of(dir: &Path, id: &str) -> Option<f64> {
        parse_ticket(&dir.join(format!("{}.md", id))).unwrap().frontmatter.order
    }

    #[test]
    fn missing_empty_and_null_order_load_as_unordered() {
        let dir = temp_dir("ord-load");
        write_ordered(&dir, "A-001", "OPEN", None);
        write_ordered(&dir, "A-002", "OPEN", Some(""));
        write_ordered(&dir, "A-003", "OPEN", Some("null"));
        write_ordered(&dir, "A-004", "OPEN", Some("0.0"));
        assert_eq!(order_of(&dir, "A-001"), None);
        assert_eq!(order_of(&dir, "A-002"), None);
        assert_eq!(order_of(&dir, "A-003"), None);
        assert_eq!(order_of(&dir, "A-004"), Some(0.0));
    }

    #[test]
    fn unordered_tickets_sort_after_ordered_ones_then_by_id() {
        let dir = temp_dir("ord-sort");
        write_ordered(&dir, "A-001", "OPEN", None);
        write_ordered(&dir, "A-002", "OPEN", Some("5.0"));
        write_ordered(&dir, "A-003", "OPEN", Some("0.0"));
        write_ordered(&dir, "A-004", "OPEN", None);
        write_ordered(&dir, "A-005", "OPEN", Some("-2.0"));
        assert_eq!(
            ids(&load_tickets(&dir)),
            vec!["A-005", "A-003", "A-002", "A-001", "A-004"]
        );
    }

    #[test]
    fn zero_is_an_ordinary_order() {
        // The original bug: dropping above a card with order 1.0 computed exactly 0.0.
        let dir = temp_dir("ord-zero");
        write_ordered(&dir, "A-001", "READY", Some("1.0"));
        write_ordered(&dir, "A-002", "OPEN", Some("3.0"));
        let col = column(&dir, "READY");
        let order = apply_drop(&dir, "A-002", "", "READY", &col).unwrap();
        assert_eq!(order, 0.0);
        assert_eq!(order_of(&dir, "A-002"), Some(0.0));
        assert_eq!(ids(&column(&dir, "READY")), vec!["A-002", "A-001"]);
    }

    #[test]
    fn midpoint_of_minus_one_and_one_is_kept() {
        let dir = temp_dir("ord-mid");
        write_ordered(&dir, "A-001", "READY", Some("-1.0"));
        write_ordered(&dir, "A-002", "READY", Some("1.0"));
        write_ordered(&dir, "A-003", "OPEN", None);
        let col = column(&dir, "READY");
        apply_drop(&dir, "A-003", "A-001", "READY", &col).unwrap();
        assert_eq!(order_of(&dir, "A-003"), Some(0.0));
        assert_eq!(ids(&column(&dir, "READY")), vec!["A-001", "A-003", "A-002"]);
    }

    #[test]
    fn drop_into_an_empty_column() {
        let dir = temp_dir("ord-empty");
        write_ordered(&dir, "A-001", "OPEN", None);
        let col = column(&dir, "READY");
        assert!(col.is_empty());
        apply_drop(&dir, "A-001", "", "READY", &col).unwrap();
        assert_eq!(order_of(&dir, "A-001"), Some(1.0));
        assert_eq!(column(&dir, "READY").len(), 1);
    }

    #[test]
    fn drop_at_top_bottom_and_between() {
        let dir = temp_dir("ord-pos");
        write_ordered(&dir, "A-001", "READY", Some("1.0"));
        write_ordered(&dir, "A-002", "READY", Some("2.0"));
        write_ordered(&dir, "A-003", "OPEN", None);
        write_ordered(&dir, "A-004", "OPEN", None);
        write_ordered(&dir, "A-005", "OPEN", None);

        let col = column(&dir, "READY");
        apply_drop(&dir, "A-003", "", "READY", &col).unwrap();
        assert_eq!(ids(&column(&dir, "READY")), vec!["A-003", "A-001", "A-002"]);

        let col = column(&dir, "READY");
        apply_drop(&dir, "A-004", "A-002", "READY", &col).unwrap();
        assert_eq!(ids(&column(&dir, "READY")), vec!["A-003", "A-001", "A-002", "A-004"]);

        let col = column(&dir, "READY");
        apply_drop(&dir, "A-005", "A-001", "READY", &col).unwrap();
        assert_eq!(
            ids(&column(&dir, "READY")),
            vec!["A-003", "A-001", "A-005", "A-002", "A-004"]
        );
    }

    #[test]
    fn no_drop_leaves_a_ticket_without_an_order() {
        let dir = temp_dir("ord-never-none");
        write_ordered(&dir, "A-001", "READY", None);
        write_ordered(&dir, "A-002", "READY", None);
        for after in ["", "A-001", "A-002", "unknown-id"] {
            write_ordered(&dir, "A-003", "OPEN", None);
            let col = column(&dir, "READY");
            apply_drop(&dir, "A-003", after, "READY", &col).unwrap();
            assert!(order_of(&dir, "A-003").is_some(), "after={:?}", after);
        }
    }

    #[test]
    fn dropping_below_unordered_tickets_numbers_them_so_the_view_matches() {
        let dir = temp_dir("ord-below-unordered");
        write_ordered(&dir, "A-001", "READY", Some("4.0"));
        write_ordered(&dir, "A-002", "READY", None);
        write_ordered(&dir, "A-003", "READY", None);
        write_ordered(&dir, "A-004", "OPEN", None);
        let before = column(&dir, "READY");
        assert_eq!(ids(&before), vec!["A-001", "A-002", "A-003"]);
        // Drop between the two unordered tickets.
        apply_drop(&dir, "A-004", "A-002", "READY", &before).unwrap();
        assert_eq!(
            ids(&column(&dir, "READY")),
            vec!["A-001", "A-002", "A-004", "A-003"]
        );
        assert!(order_of(&dir, "A-002").is_some());
        assert!(order_of(&dir, "A-004").is_some());
    }

    #[test]
    fn same_column_move_keeps_the_rest_in_place() {
        let dir = temp_dir("ord-same-col");
        write_ordered(&dir, "A-001", "READY", Some("1.0"));
        write_ordered(&dir, "A-002", "READY", Some("2.0"));
        write_ordered(&dir, "A-003", "READY", Some("3.0"));
        let col = column(&dir, "READY");
        apply_drop(&dir, "A-001", "A-003", "READY", &col).unwrap();
        assert_eq!(ids(&column(&dir, "READY")), vec!["A-002", "A-003", "A-001"]);
        assert_eq!(order_of(&dir, "A-002"), Some(2.0));
        assert_eq!(order_of(&dir, "A-003"), Some(3.0));
    }

    #[test]
    fn crowded_neighbours_are_renumbered_in_the_same_order() {
        let dir = temp_dir("ord-crowded");
        write_ordered(&dir, "A-001", "READY", Some("1.0"));
        write_ordered(&dir, "A-002", "READY", Some("1.0005"));
        write_ordered(&dir, "A-003", "OPEN", None);
        let col = column(&dir, "READY");
        apply_drop(&dir, "A-003", "A-001", "READY", &col).unwrap();
        assert_eq!(ids(&column(&dir, "READY")), vec!["A-001", "A-003", "A-002"]);
        assert_eq!(order_of(&dir, "A-001"), Some(1.0));
        assert_eq!(order_of(&dir, "A-003"), Some(2.0));
        assert_eq!(order_of(&dir, "A-002"), Some(3.0));
    }

    #[test]
    fn a_missing_dragged_file_changes_nothing() {
        let dir = temp_dir("ord-missing");
        write_ordered(&dir, "A-001", "READY", Some("1.0"));
        let col = column(&dir, "READY");
        assert!(apply_drop(&dir, "A-999", "", "READY", &col).is_err());
        assert_eq!(order_of(&dir, "A-001"), Some(1.0));
    }

    // --- SB-023: a drop at or near the card's own position ---------------------

    /// Write the listed tickets into one column and load them back in display order.
    fn column_of(dir: &Path, status: &str, ids_orders: &[(&str, &str)]) -> Vec<Ticket> {
        for (id, order) in ids_orders {
            write_ordered(dir, id, status, Some(order));
        }
        column(dir, status)
    }

    /// (file name, content, modification time) of every file in `dir`, sorted by name.
    fn snapshot(dir: &Path) -> Vec<(String, String, std::time::SystemTime)> {
        let mut v: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| {
                let p = e.unwrap().path();
                let meta = fs::metadata(&p).unwrap();
                (
                    p.file_name().unwrap().to_string_lossy().to_string(),
                    fs::read_to_string(&p).unwrap(),
                    meta.modified().unwrap(),
                )
            })
            .collect();
        v.sort();
        v
    }

    #[test]
    fn place_in_column_stays_put_for_the_board_after_ids() {
        // The board emits, for the slots own / just above / just below the
        // dragged card, the id of the card above it ("" for the top card); the
        // card's own id is also accepted as "stay".
        let dir = temp_dir("sb023-place");
        let col = column_of(&dir, "OPEN", &[("A-1", "1.0"), ("A-2", "2.0"), ("A-3", "3.0"), ("A-4", "4.0")]);

        // Middle card.
        for after in ["A-1", "A-2"] {
            assert_eq!(place_in_column(after, "A-2", &col), vec![("A-2".to_string(), 2.0)], "after={:?}", after);
        }
        // Top card.
        for after in ["", "A-1"] {
            assert_eq!(place_in_column(after, "A-1", &col), vec![("A-1".to_string(), 1.0)], "after={:?}", after);
        }
        // Bottom card.
        for after in ["A-3", "A-4"] {
            assert_eq!(place_in_column(after, "A-4", &col), vec![("A-4".to_string(), 4.0)], "after={:?}", after);
        }
        // A genuinely unknown id still means the bottom.
        assert_eq!(place_in_column("ZZ-9", "A-1", &col), vec![("A-1".to_string(), 5.0)]);
    }

    #[test]
    fn a_drop_that_changes_nothing_writes_no_file() {
        let dir = temp_dir("sb023-noop");
        let col = column_of(&dir, "READY", &[("A-1", "1.0"), ("A-2", "2.0"), ("A-3", "3.0"), ("A-4", "4.0")]);
        let before = snapshot(&dir);

        // Own slot, just above and just below of the middle card: after "A-1".
        assert_eq!(apply_drop(&dir, "A-2", "A-1", "READY", &col).unwrap(), 2.0);
        // Its own id as after-id stays too.
        assert_eq!(apply_drop(&dir, "A-2", "A-2", "READY", &col).unwrap(), 2.0);
        // First slot (top card) and last slot (bottom card).
        assert_eq!(apply_drop(&dir, "A-1", "", "READY", &col).unwrap(), 1.0);
        assert_eq!(apply_drop(&dir, "A-1", "A-1", "READY", &col).unwrap(), 1.0);
        assert_eq!(apply_drop(&dir, "A-4", "A-3", "READY", &col).unwrap(), 4.0);
        assert_eq!(apply_drop(&dir, "A-4", "A-4", "READY", &col).unwrap(), 4.0);

        assert_eq!(snapshot(&dir), before, "no file's content and no mtime changed");
    }

    #[test]
    fn a_no_op_drop_in_a_single_card_column_writes_nothing() {
        let dir = temp_dir("sb023-single");
        let col = column_of(&dir, "OPEN", &[("A-1", "1.0")]);
        let before = snapshot(&dir);
        assert_eq!(apply_drop(&dir, "A-1", "", "OPEN", &col).unwrap(), 1.0);
        assert_eq!(apply_drop(&dir, "A-1", "A-1", "OPEN", &col).unwrap(), 1.0);
        assert_eq!(snapshot(&dir), before);
    }

    #[test]
    fn a_drop_further_away_still_reorders_and_writes() {
        let dir = temp_dir("sb023-far");
        let col = column_of(&dir, "READY", &[("A-1", "1.0"), ("A-2", "2.0"), ("A-3", "3.0"), ("A-4", "4.0")]);
        let before = snapshot(&dir);

        let order = apply_drop(&dir, "A-1", "A-3", "READY", &col).unwrap();
        assert_eq!(order, 3.5);
        assert_eq!(ids(&column(&dir, "READY")), vec!["A-2", "A-3", "A-1", "A-4"]);
        assert_ne!(snapshot(&dir), before, "a real move rewrites the file");
    }

    #[test]
    fn a_cross_column_drop_is_unaffected_by_the_stay_rule() {
        let dir = temp_dir("sb023-cross");
        write_ordered(&dir, "A-1", "READY", Some("1.0"));
        write_ordered(&dir, "A-2", "READY", Some("2.0"));
        write_ordered(&dir, "B-1", "OPEN", Some("1.0"));
        let ready = column(&dir, "READY");
        let before = snapshot(&dir);

        // The target column has no B-1: an after-id that is not in it still
        // means what it means, and the status change is written.
        let order = apply_drop(&dir, "B-1", "A-1", "READY", &ready).unwrap();
        assert_eq!(order, 1.5);
        assert_eq!(order_of(&dir, "B-1"), Some(1.5));
        assert_eq!(parse_ticket(&dir.join("B-1.md")).unwrap().frontmatter.status, "READY");
        assert_ne!(snapshot(&dir), before);
    }

    /// File contents only (no mtimes), sorted by name — for comparing two dirs.
    fn contents_snapshot(dir: &Path) -> Vec<(String, String)> {
        snapshot(dir)
            .into_iter()
            .map(|(name, content, _)| (name, content))
            .collect()
    }

    #[test]
    fn edit_dialog_status_change_matches_drag_to_column_bottom() {
        // Same starting board in two dirs: dialog path vs drag-to-bottom path.
        let dialog = temp_dir("sb020-dialog");
        let drag = temp_dir("sb020-drag");
        for dir in [&dialog, &drag] {
            write_ordered(dir, "A-1", "READY", Some("1.0"));
            write_ordered(dir, "A-2", "READY", Some("2.0"));
            write_ordered(dir, "B-1", "OPEN", Some("3.0"));
            write_ordered(dir, "B-2", "OPEN", Some("4.0"));
        }

        let all = load_tickets(&dialog);
        apply_status_change(&dialog, "B-1", "READY", &all).unwrap();

        let ready = column(&drag, "READY");
        let after_id = last_in_column(&ready);
        apply_drop(&drag, "B-1", &after_id, "READY", &ready).unwrap();

        assert_eq!(contents_snapshot(&dialog), contents_snapshot(&drag));
        assert_eq!(
            ids(&column(&dialog, "READY")),
            vec!["A-1", "A-2", "B-1"]
        );
        assert_eq!(parse_ticket(&dialog.join("B-1.md")).unwrap().frontmatter.status, "READY");
        assert!(order_of(&dialog, "B-1").is_some());
    }

    fn template_file(dir: &Path) -> std::path::PathBuf {
        let p = dir.join("_template.md");
        fs::write(
            &p,
            "---\nid: SB-000\ntitle: Short imperative title (≤ 100 characters)\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: []\nreferences:\n  adrs: []\n---\n\n## Description\n",
        )
        .unwrap();
        p
    }

    #[test]
    fn a_ticket_created_in_the_gui_goes_to_the_bottom_of_open() {
        let dir = temp_dir("ord-create");
        let tpl_dir = temp_dir("ord-create-tpl");
        let template = template_file(&tpl_dir);
        write_ordered(&dir, "SB-001", "OPEN", Some("2.0"));
        write_ordered(&dir, "SB-002", "OPEN", None);
        write_ordered(&dir, "SB-003", "READY", Some("1.0"));
        let open = column(&dir, "OPEN");
        create_ticket_in_column("SB-004", &dir, &template, &open).unwrap();
        assert!(order_of(&dir, "SB-004").is_some());
        assert_eq!(ids(&column(&dir, "OPEN")), vec!["SB-001", "SB-002", "SB-004"]);
        // The unordered ticket above it got a number so the view matches the files.
        assert!(order_of(&dir, "SB-002").is_some());
    }

    #[test]
    fn a_ticket_created_in_an_empty_open_column_is_ordered() {
        let dir = temp_dir("ord-create-empty");
        let tpl_dir = temp_dir("ord-create-empty-tpl");
        let template = template_file(&tpl_dir);
        create_ticket_in_column("SB-001", &dir, &template, &[]).unwrap();
        assert_eq!(order_of(&dir, "SB-001"), Some(1.0));
    }

    #[test]
    fn a_ticket_made_from_the_template_alone_stays_unordered() {
        let dir = temp_dir("ord-tpl-only");
        let tpl_dir = temp_dir("ord-tpl-only-tpl");
        let template = template_file(&tpl_dir);
        create_ticket("SB-001", &dir, &template).unwrap();
        assert_eq!(order_of(&dir, "SB-001"), None);
    }

    #[test]
    fn writers_keep_the_closing_delimiter_on_its_own_line() {
        let dir = temp_dir("ord-delims");
        write_ordered(&dir, "A-001", "OPEN", Some("1.0"));
        let path = dir.join("A-001.md");

        write_order(&path, 7.0).unwrap();
        write_status(&path, "READY").unwrap();
        write_status_and_order(&path, "DONE", 9.0).unwrap();
        write_fields(
            &path,
            &EditFields {
                title: "New".into(),
                priority: "should".into(),
                ticket_type: "bug".into(),
                milestone: "M2".into(),
                dependencies: vec![],
                ref_adrs: vec![],
                ref_prds: vec![],
                ref_docs: vec![],
                body: "Body text".into(),
            },
        )
        .unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\n---\n"), "closing delimiter on its own line: {:?}", text);
        assert!(!text.contains("---\n---"), "no doubled delimiter: {:?}", text);
        let t = parse_ticket(&path).unwrap();
        assert_eq!(t.frontmatter.status, "DONE");
        assert_eq!(t.frontmatter.order, Some(9.0));
        assert_eq!(t.frontmatter.title, "New");
        assert_eq!(t.body, "Body text");
    }

    #[test]
    fn writing_an_order_adds_the_key_when_the_ticket_has_none() {
        let dir = temp_dir("ord-add-key");
        write_ordered(&dir, "A-001", "OPEN", None);
        let path = dir.join("A-001.md");
        write_order(&path, 3.0).unwrap();
        assert_eq!(order_of(&dir, "A-001"), Some(3.0));
        assert_eq!(parse_ticket(&path).unwrap().body, "body");
    }

    fn milestone_of(path: &Path) -> Option<String> {
        parse_ticket(path).unwrap().frontmatter.milestone
    }

    #[test]
    fn writing_a_milestone_replaces_the_line_and_keeps_the_rest() {
        let dir = temp_dir("ms-replace");
        let path = dir.join("A-001.md");
        fs::write(&path, "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: []\n---\n\nbody\n").unwrap();
        write_milestone(&path, "M2").unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M2\ndependencies: []\n---\n\nbody\n"
        );
    }

    #[test]
    fn writing_a_milestone_adds_a_missing_line_before_dependencies() {
        let dir = temp_dir("ms-add");
        let path = dir.join("A-001.md");
        fs::write(&path, "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\ndependencies: []\n---\n\nbody\n").unwrap();
        write_milestone(&path, "M2").unwrap();
        assert_eq!(milestone_of(&path), Some("M2".to_string()));
        assert_eq!(parse_ticket(&path).unwrap().body, "body");

        write_ordered(&dir, "A-002", "OPEN", None);
        let p2 = dir.join("A-002.md");
        write_milestone(&p2, "M3").unwrap();
        assert_eq!(milestone_of(&p2), Some("M3".to_string()));
    }

    #[test]
    fn a_numeric_looking_milestone_is_quoted_and_reads_back_as_text() {
        let dir = temp_dir("ms-quote");
        write_ordered(&dir, "A-001", "OPEN", None);
        let path = dir.join("A-001.md");
        write_milestone(&path, "1.0").unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("milestone: '1.0'\n"));
        assert_eq!(milestone_of(&path), Some("1.0".to_string()));
        write_milestone(&path, "v1.0").unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("milestone: v1.0\n"));
    }

    #[test]
    fn an_unquoted_numeric_milestone_typed_by_hand_still_loads() {
        let dir = temp_dir("ms-hand-number");
        let path = dir.join("A-001.md");
        fs::write(&path, "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: 1.0\n---\n\nbody\n").unwrap();
        assert_eq!(milestone_of(&path), Some("1.0".to_string()));
    }

    // --- special characters, broken files, repair (SB-035) -----------------

    /// The titles the acceptance criteria name, plus other awkward ones.
    const SPECIAL_TITLES: &[&str] = &[
        "\"enter\" closes the \"New Backlog Item\" dialog",
        "\"starts with a quote",
        "ends with a quote\"",
        "has \"embedded\" quotes",
        "it's an apostrophe",
        "both 'single' and \"double\" quotes",
        "colon: space",
        "hash #comment",
        "[starts with a bracket",
        "- starts with a dash",
        "&starts with an ampersand",
        "*starts with a star",
        "back\\slash and C:\\path",
        "triple --- dash",
        "---",
        "ünïcödé — 日本語 ✓",
        "{brace",
        "!bang",
        "|pipe",
        ">gt",
        "%percent",
        "@at",
        "`tick",
        "'single at start",
        "ends with a single quote'",
        "  padded  ",
        "",
        "1.0",
        "true",
        "null",
        "~",
        "yes",
        "123",
        "a: b: c",
        "# only a comment",
    ];

    const ORIGINAL_SB034: &str = "---\nid: SB-034\ntitle: \"enter\" closes the \"New Backlog Item\" dialog\nstatus: OPEN\ntype: feature\npriority: should\nmilestone: M1\ndependencies: []\nreferences:\n  adrs: []\n  prds: []\n  docs: []\norder: 18.000000\n---\n\n## Description\n\nBody.\n";

    fn ticket_with_title_line(dir: &Path, id: &str, title_line: &str) -> std::path::PathBuf {
        let path = dir.join(format!("{}.md", id));
        fs::write(
            &path,
            format!("---\nid: {}\n{}\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: []\n---\n\nbody\n", id, title_line),
        )
        .unwrap();
        path
    }

    fn edit_with_title(title: &str) -> EditFields {
        EditFields {
            title: title.to_string(),
            priority: "must".into(),
            ticket_type: "feature".into(),
            milestone: "M1".into(),
            dependencies: vec![],
            ref_adrs: vec![],
            ref_prds: vec![],
            ref_docs: vec![],
            body: "b".into(),
        }
    }

    #[test]
    fn every_special_title_is_written_as_valid_yaml_and_reads_back_exactly() {
        let dir = temp_dir("sc-titles");
        for (i, title) in SPECIAL_TITLES.iter().enumerate() {
            let path = ticket_with_title_line(&dir, &format!("A-{:03}", i), "title: x");
            write_fields(&path, &edit_with_title(title)).unwrap();
            let text = fs::read_to_string(&path).unwrap();
            let (yaml, _) = split_frontmatter(&text).unwrap();
            let parsed: TicketFrontmatter = serde_yaml::from_str(yaml)
                .unwrap_or_else(|e| panic!("title {:?} wrote invalid YAML: {}\n{}", title, e, text));
            assert_eq!(&parsed.title, title, "title {:?}", title);
            let loaded = read_ticket(&path).unwrap();
            assert!(!loaded.is_broken(), "title {:?}", title);
            assert_eq!(&loaded.frontmatter.title, title);
        }
    }

    #[test]
    fn new_tickets_get_their_title_and_priority_through_the_writer() {
        let dir = temp_dir("sc-create");
        let tpl_dir = temp_dir("sc-create-tpl");
        let template = template_file(&tpl_dir);
        for (i, title) in SPECIAL_TITLES.iter().enumerate() {
            let id = format!("SB-{:03}", i + 1);
            let deps = Vec::new();
            let path = create_ticket_in_column_with(
                &id,
                &dir,
                &template,
                &[],
                Some(NewTicketText {
                    title,
                    status: "OPEN",
                    priority: "should",
                    ticket_type: "feature",
                    milestone: "M1",
                    dependencies: &deps,
                    ref_adrs: &deps,
                    ref_prds: &deps,
                    ref_docs: &deps,
                    body: "## Description\n",
                }),
            )
            .unwrap();
            let t = read_ticket(&path).unwrap();
            assert!(!t.is_broken(), "title {:?}", title);
            assert_eq!(&t.frontmatter.title, title);
            assert_eq!(t.frontmatter.priority, "should");
            assert_eq!(t.frontmatter.id, id);
        }
    }

    #[test]
    fn the_example_title_is_stored_in_single_quotes() {
        assert_eq!(
            yaml_scalar("\"enter\" closes the \"New Backlog Item\" dialog"),
            "'\"enter\" closes the \"New Backlog Item\" dialog'"
        );
        assert_eq!(yaml_scalar("it's"), "it's");
        assert_eq!(yaml_scalar("'it''s'"), "'''it''''s'''");
        assert_eq!(yaml_scalar("a: b"), "'a: b'");
        assert_eq!(yaml_scalar(""), "''");
    }

    #[test]
    fn a_title_that_needs_no_quoting_is_written_plain() {
        for title in ["Plain title", "Add support for it's", "back\\slash", "a --- b", "ünïcödé", "Fix bug#12", "v1.0", "a:b"] {
            assert_eq!(yaml_scalar(title), title, "{:?}", title);
        }
    }

    #[test]
    fn line_breaks_in_a_value_become_spaces() {
        assert_eq!(yaml_scalar("a\nb\r\nc\rd"), "a b c d");
    }

    #[test]
    fn control_characters_still_give_valid_yaml() {
        let v = "bell\u{7}char";
        let line = format!("k: {}", yaml_scalar(v));
        let m: std::collections::HashMap<String, String> = serde_yaml::from_str(&line).unwrap();
        assert_eq!(m["k"], v);
    }

    #[test]
    fn saving_without_changing_the_title_leaves_the_line_byte_identical() {
        let dir = temp_dir("sc-unchanged");
        let lines = [
            "title: Plain title",
            "title: 'already quoted'",
            "title: \"double quoted\"",
            "title:   spaced   # with a comment",
            "title: 'it''s \"quoted\"'",
        ];
        for (i, line) in lines.iter().enumerate() {
            let path = ticket_with_title_line(&dir, &format!("A-{:03}", i), line);
            let t = read_ticket(&path).unwrap();
            write_fields(
                &path,
                &EditFields {
                    title: t.frontmatter.title.clone(),
                    priority: t.frontmatter.priority.clone(),
                    ticket_type: t.frontmatter.ticket_type.clone(),
                    milestone: t.frontmatter.milestone.clone().unwrap_or_default(),
                    dependencies: t.frontmatter.dependencies.clone(),
                    ref_adrs: t.frontmatter.references.adrs.clone(),
                    ref_prds: t.frontmatter.references.prds.clone(),
                    ref_docs: t.frontmatter.references.docs.clone(),
                    body: t.body.clone(),
                },
            )
            .unwrap();
            let after = fs::read_to_string(&path).unwrap();
            let title_line = after.lines().find(|l| l.starts_with("title:")).unwrap();
            assert_eq!(title_line, *line);
        }
    }

    #[test]
    fn priority_type_and_milestone_go_through_the_same_function() {
        let dir = temp_dir("sc-fields");
        let path = ticket_with_title_line(&dir, "A-001", "title: t");
        write_fields(
            &path,
            &EditFields {
                title: "t".into(),
                priority: "must: now".into(),
                ticket_type: "a #b".into(),
                milestone: "1.0".into(),
                dependencies: vec![],
                ref_adrs: vec![],
                ref_prds: vec![],
                ref_docs: vec![],
                body: "".into(),
            },
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("priority: 'must: now'\n"), "{}", text);
        assert!(text.contains("type: 'a #b'\n"), "{}", text);
        assert!(text.contains("milestone: '1.0'\n"), "{}", text);
        let t = read_ticket(&path).unwrap();
        assert_eq!(t.frontmatter.priority, "must: now");
        assert_eq!(t.frontmatter.ticket_type, "a #b");
        assert_eq!(t.frontmatter.milestone.as_deref(), Some("1.0"));

        write_milestone(&path, "it's M2").unwrap();
        assert_eq!(milestone_of(&path), Some("it's M2".to_string()));
        write_milestone(&path, "{x}").unwrap();
        assert_eq!(milestone_of(&path), Some("{x}".to_string()));
    }

    #[test]
    fn a_dash_run_inside_a_title_does_not_split_the_file() {
        let dir = temp_dir("sc-dashes");
        let path = ticket_with_title_line(&dir, "A-001", "title: before --- after");
        let t = read_ticket(&path).unwrap();
        assert_eq!(t.frontmatter.title, "before --- after");
        assert_eq!(t.body, "body");
        write_order(&path, 2.0).unwrap();
        write_status(&path, "READY").unwrap();
        let t = read_ticket(&path).unwrap();
        assert_eq!(t.frontmatter.title, "before --- after");
        assert_eq!(t.frontmatter.status, "READY");
        assert_eq!(t.body, "body");
    }

    #[test]
    fn only_a_line_with_just_dashes_is_a_delimiter() {
        let text = "---\nid: A\ntitle: x --- y\n---\n\nbody with --- inside\n---\nmore\n";
        let (yaml, body) = split_frontmatter(text).unwrap();
        assert_eq!(yaml, "\nid: A\ntitle: x --- y\n");
        assert_eq!(body, "\n\nbody with --- inside\n---\nmore\n");
        assert!(split_frontmatter("---\nid: A\n").is_none());
        assert!(split_frontmatter("text\n---\nid: A\n---\n").is_none());
        assert!(split_frontmatter("---  \r\nid: A\r\n---\r\nbody").is_some());
    }

    #[test]
    fn a_ticket_with_broken_yaml_is_read_by_the_fallback() {
        let dir = temp_dir("sc-fallback");
        fs::write(dir.join("SB-034.md"), ORIGINAL_SB034).unwrap();
        let result = load_all(&dir);
        assert!(result.unreadable.is_empty());
        assert_eq!(result.tickets.len(), 1);
        let t = &result.tickets[0];
        assert!(t.is_broken());
        assert_eq!(t.frontmatter.id, "SB-034");
        assert_eq!(t.frontmatter.status, "OPEN");
        assert_eq!(t.frontmatter.priority, "should");
        assert_eq!(t.frontmatter.ticket_type, "feature");
        assert_eq!(t.frontmatter.milestone.as_deref(), Some("M1"));
        assert_eq!(t.frontmatter.order, Some(18.0));
        assert!(t.frontmatter.dependencies.is_empty());
        assert!(t.frontmatter.references.adrs.is_empty());
        assert!(t.frontmatter.references.prds.is_empty());
        assert!(t.frontmatter.references.docs.is_empty());
        // The title is exactly what the file says, leading quotation mark included.
        assert_eq!(t.frontmatter.title, "\"enter\" closes the \"New Backlog Item\" dialog");
        assert_eq!(t.file_name(), "SB-034.md");
        let error = t.parse_error.as_deref().unwrap();
        assert!(error.contains("line 3 column 16"), "{}", error);
        assert!(t.body.contains("## Description"));
    }

    #[test]
    fn a_fallback_ticket_sorts_with_the_others_and_shows_in_its_column() {
        let dir = temp_dir("sc-fallback-col");
        fs::write(dir.join("SB-034.md"), ORIGINAL_SB034).unwrap();
        write_ordered(&dir, "SB-001", "OPEN", Some("20.0"));
        write_ordered(&dir, "SB-002", "OPEN", Some("1.0"));
        assert_eq!(ids(&column(&dir, "OPEN")), vec!["SB-002", "SB-034", "SB-001"]);
    }

    #[test]
    fn a_file_without_a_readable_id_or_status_is_listed_as_unreadable() {
        let dir = temp_dir("sc-unreadable");
        fs::write(dir.join("A-001.md"), "---\nid: A-001\ntitle: \"bad\" x\nstatus: SOMETHING\n---\n").unwrap();
        fs::write(dir.join("A-002.md"), "---\nid: A-002\ntitle: \"bad\" x\n---\n").unwrap();
        fs::write(dir.join("A-003.md"), "---\ntitle: \"bad\" x\nstatus: OPEN\n---\n").unwrap();
        fs::write(dir.join("A-004.md"), "no frontmatter at all\n").unwrap();
        fs::write(dir.join("A-005.md"), "---\nid: A-005\nstatus: OPEN\n").unwrap();
        write_ordered(&dir, "A-006", "OPEN", None);
        let result = load_all(&dir);
        assert_eq!(ids(&result.tickets), vec!["A-006"]);
        let names: Vec<&str> = result.unreadable.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, vec!["A-001.md", "A-002.md", "A-003.md", "A-004.md", "A-005.md"]);
        assert!(result.unreadable.iter().all(|u| !u.error.is_empty()));
        // Every .md file is either a ticket or listed.
        assert_eq!(result.tickets.len() + result.unreadable.len(), markdown_files(&dir).len());
    }

    #[test]
    fn each_unreadable_file_is_reported_once_per_load() {
        let dir = temp_dir("sc-once");
        fs::write(dir.join("SB-034.md"), ORIGINAL_SB034).unwrap();
        fs::write(dir.join("A-004.md"), "no frontmatter at all\n").unwrap();
        write_ordered(&dir, "A-006", "OPEN", None);
        let result = load_all(&dir);
        let warnings = result.warnings();
        assert_eq!(warnings.len(), 2);
        assert_eq!(warnings.iter().filter(|w| w.contains("SB-034.md")).count(), 1);
        assert_eq!(warnings.iter().filter(|w| w.contains("A-004.md")).count(), 1);
    }

    #[test]
    fn next_id_counts_a_file_that_cannot_be_parsed() {
        let items = temp_dir("sc-next-items");
        let archive = temp_dir("sc-next-archive");
        fs::write(items.join("SB-034.md"), ORIGINAL_SB034).unwrap();
        assert_eq!(next_ticket_id("SB", 3, &items, &archive), "SB-035");
        // A file with no readable frontmatter still takes its number from the name.
        fs::write(archive.join("SB-040.md"), "garbage\n").unwrap();
        assert_eq!(next_ticket_id("SB", 3, &items, &archive), "SB-041");
        // Other keys and other file names are ignored.
        fs::write(items.join("APP-099.md"), "garbage\n").unwrap();
        fs::write(items.join("notes.md"), "garbage\n").unwrap();
        assert_eq!(next_ticket_id("SB", 3, &items, &archive), "SB-041");
    }

    #[test]
    fn writers_refuse_a_file_with_invalid_yaml_and_leave_it_untouched() {
        let dir = temp_dir("sc-refuse");
        let path = dir.join("SB-034.md");
        fs::write(&path, ORIGINAL_SB034).unwrap();
        assert!(write_order(&path, 1.0).is_err());
        assert!(write_status(&path, "READY").is_err());
        assert!(write_status_and_order(&path, "READY", 1.0).is_err());
        assert!(write_milestone(&path, "M2").is_err());
        assert!(write_fields(&path, &edit_with_title("t")).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), ORIGINAL_SB034);
    }

    #[test]
    fn a_drop_skips_neighbours_that_cannot_be_parsed() {
        let dir = temp_dir("sc-drop-skip");
        fs::write(dir.join("SB-034.md"), ORIGINAL_SB034).unwrap();
        write_ordered(&dir, "A-001", "OPEN", Some("17.0"));
        write_ordered(&dir, "A-002", "READY", Some("1.0"));
        let col = column(&dir, "OPEN");
        assert_eq!(ids(&col), vec!["A-001", "SB-034"]);
        apply_drop(&dir, "A-002", "A-001", "OPEN", &col).unwrap();
        assert_eq!(fs::read_to_string(dir.join("SB-034.md")).unwrap(), ORIGINAL_SB034);
        assert_eq!(read_ticket(&dir.join("A-002.md")).unwrap().frontmatter.status, "OPEN");
    }

    #[test]
    fn a_new_ticket_skips_neighbours_that_cannot_be_parsed() {
        let dir = temp_dir("sc-create-skip");
        let tpl_dir = temp_dir("sc-create-skip-tpl");
        let template = template_file(&tpl_dir);
        fs::write(dir.join("SB-034.md"), ORIGINAL_SB034).unwrap();
        write_ordered(&dir, "SB-001", "OPEN", None);
        let open = column(&dir, "OPEN");
        create_ticket_in_column_with("SB-035", &dir, &template, &open, None).unwrap();
        assert_eq!(fs::read_to_string(dir.join("SB-034.md")).unwrap(), ORIGINAL_SB034);
        assert!(order_of(&dir, "SB-035").is_some());
    }

    #[test]
    fn repair_rewrites_only_the_title_line() {
        let dir = temp_dir("sc-repair");
        let path = dir.join("SB-034.md");
        fs::write(&path, ORIGINAL_SB034).unwrap();
        repair_title(&path).unwrap();
        let after = fs::read_to_string(&path).unwrap();
        let expected = ORIGINAL_SB034.replace(
            "title: \"enter\" closes the \"New Backlog Item\" dialog",
            "title: '\"enter\" closes the \"New Backlog Item\" dialog'",
        );
        assert_eq!(after, expected);
        let before_lines: Vec<&str> = ORIGINAL_SB034.lines().collect();
        let after_lines: Vec<&str> = after.lines().collect();
        assert_eq!(before_lines.len(), after_lines.len());
        let changed: Vec<usize> = (0..before_lines.len()).filter(|&i| before_lines[i] != after_lines[i]).collect();
        assert_eq!(changed, vec![2]);
        let t = read_ticket(&path).unwrap();
        assert!(!t.is_broken());
        assert_eq!(t.frontmatter.title, "\"enter\" closes the \"New Backlog Item\" dialog");
        // The repaired ticket can be written again.
        write_order(&path, 3.0).unwrap();
    }

    #[test]
    fn repair_keeps_every_other_byte_including_crlf() {
        let dir = temp_dir("sc-repair-crlf");
        let path = dir.join("SB-034.md");
        let crlf = ORIGINAL_SB034.replace('\n', "\r\n");
        fs::write(&path, &crlf).unwrap();
        repair_title(&path).unwrap();
        let after = fs::read_to_string(&path).unwrap();
        assert_eq!(
            after,
            crlf.replace(
                "title: \"enter\" closes the \"New Backlog Item\" dialog",
                "title: '\"enter\" closes the \"New Backlog Item\" dialog'"
            )
        );
    }

    #[test]
    fn repair_refuses_when_the_title_is_not_the_problem() {
        let dir = temp_dir("sc-repair-other");
        let path = dir.join("A-001.md");
        let text = "---\nid: A-001\ntitle: fine\nstatus: OPEN\npriority: [oops\n---\n";
        fs::write(&path, text).unwrap();
        assert!(repair_title(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn repair_with_dashes_and_apostrophes_in_the_title() {
        let dir = temp_dir("sc-repair-odd");
        let path = ticket_with_title_line(&dir, "A-001", "title: \"it's --- odd\" really");
        assert!(read_ticket(&path).unwrap().is_broken());
        repair_title(&path).unwrap();
        let t = read_ticket(&path).unwrap();
        assert!(!t.is_broken());
        assert_eq!(t.frontmatter.title, "\"it's --- odd\" really");
    }

    // --- unified dialog field writing (SB-019) --------------------------------

    fn full_edit(
        title: &str,
        priority: &str,
        ticket_type: &str,
        milestone: &str,
        deps: Vec<String>,
        adrs: Vec<String>,
        prds: Vec<String>,
        docs: Vec<String>,
        body: &str,
    ) -> EditFields {
        EditFields {
            title: title.into(),
            priority: priority.into(),
            ticket_type: ticket_type.into(),
            milestone: milestone.into(),
            dependencies: deps,
            ref_adrs: adrs,
            ref_prds: prds,
            ref_docs: docs,
            body: body.into(),
        }
    }

    #[test]
    fn every_dialog_field_round_trips_including_a_quoted_title() {
        let dir = temp_dir("sb019-round");
        let path = dir.join("A-001.md");
        fs::write(
            &path,
            "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: []\nreferences:\n  adrs: []\n  prds: []\n  docs: []\n---\n\nold\n",
        )
        .unwrap();
        let title = "\"enter\" closes the dialog";
        write_fields(
            &path,
            &full_edit(
                title,
                "should",
                "bug",
                "M2",
                vec!["SB-005".into(), "SB-006".into()],
                vec!["0001-foo.md".into()],
                vec!["prd.md".into()],
                vec!["docs/a.md".into()],
                "## Description\n\nBody here.\n",
            ),
        )
        .unwrap();
        let t = read_ticket(&path).unwrap();
        assert_eq!(t.frontmatter.title, title);
        assert_eq!(t.frontmatter.priority, "should");
        assert_eq!(t.frontmatter.ticket_type, "bug");
        assert_eq!(t.frontmatter.milestone.as_deref(), Some("M2"));
        assert_eq!(t.frontmatter.dependencies, vec!["SB-005", "SB-006"]);
        assert_eq!(t.frontmatter.references.adrs, vec!["0001-foo.md"]);
        assert_eq!(t.frontmatter.references.prds, vec!["prd.md"]);
        assert_eq!(t.frontmatter.references.docs, vec!["docs/a.md"]);
        assert!(t.body.contains("Body here."));
    }

    #[test]
    fn an_unchanged_save_is_byte_for_byte_identical() {
        let dir = temp_dir("sb019-ident");
        let path = dir.join("A-001.md");
        let original = "---\nid: A-001\ntitle: Keep me\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: [SB-005]\nreferences:\n  adrs: []\n  prds: []\n  docs: [backlog/spec.md]\norder: 1.000000\n---\n\n## Description\n\nNotes.\n";
        fs::write(&path, original).unwrap();
        let t = read_ticket(&path).unwrap();
        write_fields(
            &path,
            &full_edit(
                &t.frontmatter.title,
                &t.frontmatter.priority,
                &t.frontmatter.ticket_type,
                t.frontmatter.milestone.as_deref().unwrap_or(""),
                t.frontmatter.dependencies.clone(),
                t.frontmatter.references.adrs.clone(),
                t.frontmatter.references.prds.clone(),
                t.frontmatter.references.docs.clone(),
                &t.body,
            ),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn unknown_type_and_priority_survive_a_save() {
        let dir = temp_dir("sb019-unknown");
        let path = dir.join("A-001.md");
        let original = "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: custom-type\npriority: urgent\nmilestone: M1\ndependencies: []\n---\n\nbody\n";
        fs::write(&path, original).unwrap();
        write_fields(
            &path,
            &full_edit("t", "urgent", "custom-type", "M1", vec![], vec![], vec![], vec![], "body"),
        )
        .unwrap();
        let after = fs::read_to_string(&path).unwrap();
        assert!(after.contains("type: custom-type\n"), "{}", after);
        assert!(after.contains("priority: urgent\n"), "{}", after);
        let t = read_ticket(&path).unwrap();
        assert_eq!(t.frontmatter.ticket_type, "custom-type");
        assert_eq!(t.frontmatter.priority, "urgent");
    }

    #[test]
    fn a_missing_type_line_is_added_when_set() {
        let dir = temp_dir("sb019-missing");
        let path = dir.join("A-001.md");
        fs::write(
            &path,
            "---\nid: A-001\ntitle: t\nstatus: OPEN\npriority: must\ndependencies: []\n---\n\nbody\n",
        )
        .unwrap();
        write_fields(
            &path,
            &full_edit("t", "must", "bug", "M9", vec![], vec![], vec![], vec![], "body"),
        )
        .unwrap();
        let t = read_ticket(&path).unwrap();
        assert_eq!(t.frontmatter.ticket_type, "bug");
        assert_eq!(t.frontmatter.milestone.as_deref(), Some("M9"));
        assert!(fs::read_to_string(&path).unwrap().contains("type: bug\n"));
        assert!(fs::read_to_string(&path).unwrap().contains("milestone: M9\n"));
    }

    #[test]
    fn a_new_ticket_lands_in_the_column_of_its_chosen_status() {
        let dir = temp_dir("sb019-col");
        let tpl_dir = temp_dir("sb019-col-tpl");
        let template = template_file(&tpl_dir);
        write_ordered(&dir, "SB-001", "READY", Some("1.0"));
        write_ordered(&dir, "SB-002", "READY", Some("2.0"));
        write_ordered(&dir, "SB-003", "OPEN", Some("1.0"));
        let ready = column(&dir, "READY");
        let deps = Vec::new();
        create_ticket_in_column_with(
            "SB-004",
            &dir,
            &template,
            &ready,
            Some(NewTicketText {
                title: "New in ready",
                status: "READY",
                priority: "could",
                ticket_type: "chore",
                milestone: "M1",
                dependencies: &deps,
                ref_adrs: &deps,
                ref_prds: &deps,
                ref_docs: &deps,
                body: "## Description\n",
            }),
        )
        .unwrap();
        let t = read_ticket(&dir.join("SB-004.md")).unwrap();
        assert_eq!(t.frontmatter.status, "READY");
        assert_eq!(ids(&column(&dir, "READY")), vec!["SB-001", "SB-002", "SB-004"]);
        assert!(order_of(&dir, "SB-004").is_some());
    }

    #[test]
    fn dependencies_flow_style_is_preserved_when_rewritten() {
        let dir = temp_dir("sb019-flow");
        let path = dir.join("A-001.md");
        fs::write(
            &path,
            "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: [SB-001]\nreferences:\n  adrs: []\n  prds: []\n  docs: []\n---\n\nbody\n",
        )
        .unwrap();
        write_fields(
            &path,
            &full_edit(
                "t",
                "must",
                "feature",
                "M1",
                vec!["SB-001".into(), "SB-002".into()],
                vec![],
                vec![],
                vec![],
                "body",
            ),
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("dependencies: [SB-001, SB-002]\n"), "{}", text);
    }

    #[test]
    fn parse_comma_list_trims_and_drops_empties() {
        assert_eq!(
            parse_comma_list(" SB-005 , SB-006, , "),
            vec!["SB-005".to_string(), "SB-006".to_string()]
        );
        assert!(parse_comma_list("  ").is_empty());
    }

    #[test]
    fn fallback_reads_dependencies_and_references() {
        let dir = temp_dir("sb019-fallback-lists");
        let path = dir.join("SB-050.md");
        let original = "---\nid: SB-050\ntitle: \"enter\" closes the dialog\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: [SB-001, SB-002]\nreferences:\n  adrs: [0001-a.md]\n  prds: [prd.md]\n  docs: [docs/a.md]\norder: 1.000000\n---\n\n## Description\n\nBody.\n";
        fs::write(&path, original).unwrap();
        let t = read_ticket(&path).unwrap();
        assert!(t.is_broken());
        assert_eq!(t.frontmatter.dependencies, vec!["SB-001", "SB-002"]);
        assert_eq!(t.frontmatter.references.adrs, vec!["0001-a.md"]);
        assert_eq!(t.frontmatter.references.prds, vec!["prd.md"]);
        assert_eq!(t.frontmatter.references.docs, vec!["docs/a.md"]);

        repair_title(&path).unwrap();
        write_fields(
            &path,
            &full_edit(
                &t.frontmatter.title,
                &t.frontmatter.priority,
                &t.frontmatter.ticket_type,
                t.frontmatter.milestone.as_deref().unwrap_or(""),
                t.frontmatter.dependencies.clone(),
                t.frontmatter.references.adrs.clone(),
                t.frontmatter.references.prds.clone(),
                t.frontmatter.references.docs.clone(),
                &t.body,
            ),
        )
        .unwrap();
        let after = fs::read_to_string(&path).unwrap();
        assert!(after.contains("dependencies: [SB-001, SB-002]\n"), "{}", after);
        assert!(after.contains("  adrs: [0001-a.md]\n"), "{}", after);
        assert!(after.contains("  prds: [prd.md]\n"), "{}", after);
        assert!(after.contains("  docs: [docs/a.md]\n"), "{}", after);
    }

    #[test]
    fn incomplete_references_stay_byte_identical_on_untouched_save() {
        let dir = temp_dir("sb019-incomplete-refs");
        let path = dir.join("A-001.md");
        let original = "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: []\nreferences:\n  adrs: []\norder: 1.000000\n---\n\nbody\n";
        fs::write(&path, original).unwrap();
        let t = read_ticket(&path).unwrap();
        write_fields(
            &path,
            &full_edit(
                &t.frontmatter.title,
                &t.frontmatter.priority,
                &t.frontmatter.ticket_type,
                t.frontmatter.milestone.as_deref().unwrap_or(""),
                t.frontmatter.dependencies.clone(),
                t.frontmatter.references.adrs.clone(),
                t.frontmatter.references.prds.clone(),
                t.frontmatter.references.docs.clone(),
                &t.body,
            ),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn security_create_writes_neutral_stub_title_and_body() {
        let dir = temp_dir("sb019-sec-create");
        let tpl_dir = temp_dir("sb019-sec-create-tpl");
        let template = template_file(&tpl_dir);
        let deps = Vec::new();
        let path = create_ticket_in_column_with(
            "SB-090",
            &dir,
            &template,
            &[],
            Some(NewTicketText {
                title: "secret details from the dialog",
                status: "OPEN",
                priority: "must",
                ticket_type: "security",
                milestone: "M1",
                dependencies: &deps,
                ref_adrs: &deps,
                ref_prds: &deps,
                ref_docs: &deps,
                body: "## Description\n\nDo not store this.\n",
            }),
        )
        .unwrap();
        let t = read_ticket(&path).unwrap();
        assert_eq!(t.frontmatter.title, SECURITY_STUB_TITLE);
        assert_eq!(t.frontmatter.ticket_type, "security");
        assert_eq!(t.body, security_stub_body("SB-090").trim());
        assert!(!fs::read_to_string(&path).unwrap().contains("Do not store this"));
    }

    #[test]
    fn next_id_counts_private_stems() {
        let root = temp_dir("sb019-next-private");
        let items = root.join("items");
        let archive = root.join("archive");
        let private = root.join("private");
        fs::create_dir_all(&items).unwrap();
        fs::create_dir_all(&archive).unwrap();
        fs::create_dir_all(&private).unwrap();
        write_ordered(&items, "SB-010", "OPEN", None);
        fs::write(private.join("SB-040.md"), "---\nid: SB-040\n---\n").unwrap();
        assert_eq!(next_ticket_id("SB", 3, &items, &archive), "SB-041");
    }

    #[test]
    fn ticket_id_rejects_path_segments() {
        assert!(ticket_id_is_safe("SB-001"));
        assert!(!ticket_id_is_safe(""));
        assert!(!ticket_id_is_safe(".."));
        assert!(!ticket_id_is_safe("a/b"));
        assert!(!ticket_id_is_safe("a\\b"));
    }

    #[test]
    fn clearing_dependencies_writes_empty_list() {
        let dir = temp_dir("sb019-clear-deps");
        let path = dir.join("A-001.md");
        fs::write(
            &path,
            "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies:\n  - SB-001\nreferences:\n  adrs: []\n  prds: []\n  docs: []\n---\n\nbody\n",
        )
        .unwrap();
        write_fields(
            &path,
            &full_edit("t", "must", "feature", "M1", vec![], vec![], vec![], vec![], "body"),
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("dependencies: []\n"), "{}", text);
    }

    #[test]
    fn unparseable_dependencies_line_is_replaced_not_duplicated() {
        let dir = temp_dir("sb019-bad-deps");
        let path = dir.join("A-001.md");
        fs::write(
            &path,
            "---\nid: A-001\ntitle: t\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: {not: a list}\n---\n\nbody\n",
        )
        .unwrap();
        write_fields(
            &path,
            &full_edit(
                "t",
                "must",
                "feature",
                "M1",
                vec!["SB-002".into()],
                vec![],
                vec![],
                vec![],
                "body",
            ),
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("dependencies:").count(), 1, "{}", text);
        assert!(text.contains("dependencies: [SB-002]\n"), "{}", text);
    }

    #[test]
    fn unknown_dependency_ids_lists_only_missing_ones() {
        let known = vec!["SB-001".into(), "SB-002".into()];
        assert!(unknown_dependency_ids(&[], &known).is_empty());
        assert!(unknown_dependency_ids(&[ "SB-001".into() ], &known).is_empty());
        assert_eq!(
            unknown_dependency_ids(&[ "SB-001".into(), "SB-099".into(), "SB-100".into() ], &known),
            vec!["SB-099".to_string(), "SB-100".to_string()]
        );
    }

    #[test]
    fn load_template_seed_reads_every_dialog_field() {
        let dir = temp_dir("sb019-template-seed");
        let path = dir.join("_template.md");
        fs::write(
            &path,
            "---\nid: XX-000\ntitle: Template title\nstatus: OPEN\ntype: feature\npriority: must\nmilestone: M1\ndependencies: [SB-001]\nreferences:\n  adrs: [0001.md]\n  prds: []\n  docs: [docs/a.md]\n---\n\n## Description\n\nSeed body.\n",
        )
        .unwrap();
        let seed = load_template_seed(&path).unwrap();
        assert_eq!(seed.title, "Template title");
        assert_eq!(seed.status, "OPEN");
        assert_eq!(seed.priority, "must");
        assert_eq!(seed.ticket_type, "feature");
        assert_eq!(seed.milestone, "M1");
        assert_eq!(seed.dependencies, vec!["SB-001"]);
        assert_eq!(seed.ref_adrs, vec!["0001.md"]);
        assert!(seed.ref_prds.is_empty());
        assert_eq!(seed.ref_docs, vec!["docs/a.md"]);
        assert!(seed.body.contains("Seed body."));
    }
}
