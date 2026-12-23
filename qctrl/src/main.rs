mod milestones;
mod prompts;
mod root;
mod ticket;
mod watch;
#[cfg(test)]
mod ui_tests;

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use prompts::DialogPrompts;
use root::{open_debug_log, resolve_root, working_dir, RootOutcome};
use ticket::{
    apply_drop, apply_status_change, create_ticket_in_column_with, format_comma_list,
    load_template_seed, next_ticket_id, parse_comma_list, private_ticket_exists, repair_title,
    ticket_id_is_safe, unknown_dependency_ids, write_fields, EditFields, NewTicketText, Ticket,
    UnreadableFile,
};
use log::{debug, info, warn};
use watch::Snapshot;

slint::include_modules!();

fn priority_colour(priority: &str) -> slint::Color {
    match priority {
        "must" => slint::Color::from_rgb_u8(224, 82, 82),
        "should" => slint::Color::from_rgb_u8(224, 169, 82),
        _ => slint::Color::from_rgb_u8(136, 136, 136),
    }
}

fn to_ticket_data(t: &Ticket) -> TicketData {
    TicketData {
        id: t.frontmatter.id.clone().into(),
        title: t.frontmatter.title.clone().into(),
        status: t.frontmatter.status.clone().into(),
        priority: t.frontmatter.priority.clone().into(),
        ticket_type: t.frontmatter.ticket_type.clone().into(),
        milestone: t.frontmatter.milestone.clone().unwrap_or_default().into(),
        body: t.body.clone().into(),
        priority_colour: priority_colour(&t.frontmatter.priority),
        broken: t.is_broken(),
        file: t.file_name().into(),
        error: t.parse_error.clone().unwrap_or_default().into(),
    }
}

/// What the user was doing when a flagged ticket stopped them to offer a
/// repair of its title line. After the repair the same action runs again.
#[derive(Clone)]
enum PendingAction {
    Reorder { dragged_id: String, after_id: String, column_status: String },
    MoveToMilestone { id: String, target: String },
    Edit {
        id: String,
        title: String,
        status: String,
        priority: String,
        ticket_type: String,
        milestone: String,
        deps: String,
        ref_adrs: String,
        ref_prds: String,
        ref_docs: String,
        body: String,
    },
}

/// The ticket with this id, if it is flagged as having broken YAML.
fn broken_ticket(tickets: &[Ticket], id: &str) -> Option<Ticket> {
    tickets.iter().find(|t| t.frontmatter.id == id && t.is_broken()).cloned()
}

/// Ask whether to repair a flagged ticket's title line before `action` goes ahead.
/// Nothing is written until the user agrees.
fn offer_repair(app: &AppWindow, pending: &Mutex<Option<PendingAction>>, ticket: &Ticket, action: PendingAction) {
    info!("Offering to repair the title line of {}", ticket.frontmatter.id);
    *pending.lock().unwrap() = Some(action);
    app.set_repair_message(
        format!(
            "{} cannot be parsed as YAML: {}\n\nRepair rewrites only its title line, quoting it. Declining changes nothing.",
            ticket.file_name(),
            ticket.parse_error.clone().unwrap_or_default()
        )
        .into(),
    );
    app.set_repair_visible(true);
}

thread_local! {
    /// What the board shows right now. Only the UI thread reads or writes it.
    /// Comparing a fresh read against it is how a reload after an outside change
    /// is told apart from the echo of the app's own write (SB-028).
    static SHOWN: RefCell<Option<Snapshot>> = const { RefCell::new(None) };
    /// True while a reload waits for a drag or a dialog to finish.
    static DEFERRED: Cell<bool> = const { Cell::new(false) };
}

/// Put a freshly read snapshot on the board and remember it as what is shown.
fn show(
    app: &AppWindow,
    snapshot: Snapshot,
    tickets: &Mutex<Vec<Ticket>>,
    milestones_path: &std::path::Path,
) {
    *tickets.lock().unwrap() = snapshot.tickets.clone();
    app.set_unreadable_files(unreadable_model(&snapshot.unreadable));
    populate_board(app, &tickets.lock().unwrap(), milestones_path);
    SHOWN.with(|s| *s.borrow_mut() = Some(snapshot));
}

/// Load the items folder again, keep the tickets, show the board and the list
/// of unreadable files. Always repaints: this is the reload after the app's own
/// actions.
fn reload(
    app: &AppWindow,
    items_dir: &std::path::Path,
    tickets: &Mutex<Vec<Ticket>>,
    milestones_path: &std::path::Path,
) {
    let snapshot = Snapshot::read(items_dir, milestones_path);
    show(app, snapshot, tickets, milestones_path);
}

/// Reload after a change made outside the app: repaint only when the files now
/// differ from what the board shows. Returns whether it repainted.
fn reload_if_changed(
    app: &AppWindow,
    items_dir: &std::path::Path,
    tickets: &Mutex<Vec<Ticket>>,
    milestones_path: &std::path::Path,
) -> bool {
    let snapshot = Snapshot::read(items_dir, milestones_path);
    let changed = SHOWN.with(|s| watch::needs_repaint(s.borrow().as_ref(), &snapshot));
    if changed {
        info!("Files changed outside the app, reloading the board");
        show(app, snapshot, tickets, milestones_path);
    } else {
        debug!("Files changed, but the board already shows them");
    }
    changed
}

/// True while the user is in the middle of something a reload must not disturb:
/// a card is pressed or dragged, or a dialog or question is open.
fn user_is_busy(app: &AppWindow) -> bool {
    !app.get_drag_id().is_empty()
        || !app.get_press_id().is_empty()
        || app.get_dialog_visible()
        || app.get_repair_visible()
        || app.get_confirm_close_visible()
}

/// How often a deferred reload checks whether the user is done.
const RECHECK_EVERY: Duration = Duration::from_millis(250);

/// Everything a reload after an outside change needs. It travels from the
/// watcher thread to the UI thread, so it holds only thread-safe handles.
#[derive(Clone)]
struct OutsideReload {
    app: slint::Weak<AppWindow>,
    items_dir: std::path::PathBuf,
    milestones_path: std::path::PathBuf,
    tickets: Arc<Mutex<Vec<Ticket>>>,
}

/// Reload now, or, if the user is dragging or has a dialog open, as soon as
/// they are done. Runs on the UI thread. Several changes that arrive while one
/// reload is waiting share it: the reload reads the files when it runs.
fn reload_after_outside_change(ctx: OutsideReload) {
    if DEFERRED.with(|d| d.get()) {
        return;
    }
    try_outside_reload(ctx);
}

fn try_outside_reload(ctx: OutsideReload) {
    let Some(app) = ctx.app.upgrade() else { return };
    if user_is_busy(&app) {
        if !DEFERRED.with(|d| d.replace(true)) {
            info!("Files changed while you are busy with a drag or a dialog; reloading when you are done");
        }
        slint::Timer::single_shot(RECHECK_EVERY, move || try_outside_reload(ctx));
        return;
    }
    DEFERRED.with(|d| d.set(false));
    reload_if_changed(&app, &ctx.items_dir, &ctx.tickets, &ctx.milestones_path);
}

fn unreadable_model(files: &[UnreadableFile]) -> slint::ModelRc<UnreadableData> {
    slint::ModelRc::new(slint::VecModel::from(
        files
            .iter()
            .map(|f| UnreadableData { name: f.name.clone().into(), error: f.error.clone().into() })
            .collect::<Vec<_>>(),
    ))
}

fn filter_model(tickets: &[Ticket], status: &str) -> slint::ModelRc<TicketData> {
    let matching: Vec<TicketData> = tickets
        .iter()
        .filter(|t| t.frontmatter.status.to_uppercase() == status)
        .map(to_ticket_data)
        .collect();
    debug!("Column {:?}: {} tickets", status, matching.len());
    slint::ModelRc::new(slint::VecModel::from(matching))
}

fn ticket_model(tickets: &[Ticket]) -> slint::ModelRc<TicketData> {
    slint::ModelRc::new(slint::VecModel::from(
        tickets.iter().map(to_ticket_data).collect::<Vec<_>>(),
    ))
}

/// Fill the milestones view and the progress summary on the board.
fn populate_milestones(app: &AppWindow, tickets: &[Ticket], milestones_path: &std::path::Path) {
    let file = milestones::read_file(milestones_path);
    let views = milestones::build(tickets, &file);

    let data: Vec<MilestoneData> = views
        .iter()
        .map(|v| MilestoneData {
            name: v.name.clone().into(),
            label: if v.unassigned { "No milestone".into() } else { v.name.clone().into() },
            closed: v.closed,
            droppable: v.droppable(),
            can_close: v.can_close(),
            done_count: v.done.len() as i32,
            total_count: v.total() as i32,
            not_done: ticket_model(&v.not_done),
            done: ticket_model(&v.done),
        })
        .collect();
    app.set_milestones(slint::ModelRc::new(slint::VecModel::from(data)));

    match milestones::current(&views) {
        Some(v) => {
            app.set_current_milestone(v.name.clone().into());
            app.set_current_done(v.done.len() as i32);
            app.set_current_total(v.total() as i32);
        }
        None => {
            app.set_current_milestone("".into());
            app.set_current_done(0);
            app.set_current_total(0);
        }
    }
}

fn populate_board(app: &AppWindow, tickets: &[Ticket], milestones_path: &std::path::Path) {
    populate_milestones(app, tickets, milestones_path);
    // "Current milestone" shows only its tickets; "All tasks", or no current
    // milestone, shows everything.
    let current = app.get_current_milestone().to_string();
    let focus = if app.get_board_all() || current.is_empty() { None } else { Some(current.as_str()) };
    let shown = milestones::board_tickets(tickets, focus);
    let tickets = shown.as_slice();
    info!("Populating board with {} tickets", tickets.len());
    app.set_tickets_open(filter_model(tickets, "OPEN"));
    app.set_tickets_ready(filter_model(tickets, "READY"));
    app.set_tickets_on_hold(filter_model(tickets, "ON-HOLD"));
    app.set_tickets_in_progress(filter_model(tickets, "IN_PROGRESS"));
    app.set_tickets_awaiting(filter_model(tickets, "AWAITING_OPERATOR"));
    app.set_tickets_canceled(filter_model(tickets, "CANCELED"));
    app.set_tickets_done(filter_model(tickets, "DONE"));
}

/// Resolve the ticket ID prefix.
/// 1. `project_key` in `.copier-answers.yml` at the repo root (source of truth, managed by Copier)
/// 2. the prefix of an existing ticket, if the config is missing or has no key
/// 3. `APP`, Scaffold's default
fn resolve_project_key(answers_path: &std::path::Path, tickets: &[Ticket]) -> String {
    if let Some(key) = ticket::read_project_key(answers_path) {
        return key;
    }
    tickets
        .iter()
        .filter_map(|t| t.frontmatter.id.split('-').next().map(String::from))
        .find(|k| !k.is_empty())
        .unwrap_or_else(|| {
            warn!("No project_key in .copier-answers.yml and no tickets to infer from — falling back to APP");
            "APP".to_string()
        })
}

fn main() {
    // Resolve the final project root first. The debug log lives in that root
    // and env_logger can only be initialised once, so nothing is logged or
    // created before the root is final. A quit here leaves no log file.
    // No logger is installed yet, on purpose: the quit message must stay the
    // only line on stderr, and the dialog library's own log output would add
    // lines.
    let cwd = working_dir();
    let mut prompts = DialogPrompts;
    let root = match resolve_root(cwd, &mut prompts) {
        RootOutcome::Project(root) => root,
        RootOutcome::Quit { code, message } => {
            if let Some(message) = message {
                eprintln!("{}", message);
            }
            std::process::exit(code);
        }
    };

    // Logs go to qctrl-debug.log in the project root (gitignored). The root is
    // always a Scaffold project here.
    let log_target = open_debug_log(&root).map(|f| env_logger::Target::Pipe(Box::new(f)));

    let mut logger = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("debug")
    );
    if let Some(target) = log_target {
        logger.target(target);
    }
    logger.init();

    info!("Q-CTRL starting");
    info!("Project root: {:?}", root);

    let items_dir = root.join("backlog").join("items");
    let archive_dir = root.join("backlog").join("archive");
    let template_path = root.join("backlog").join("_template.md");
    let answers_path = root.join(".copier-answers.yml");
    let milestones_path = root.join("backlog").join("milestones.yaml");

    info!("items_dir:     {:?}", items_dir);
    info!("archive_dir:   {:?}", archive_dir);
    info!("template_path: {:?}", template_path);
    info!("answers_path:   {:?}", answers_path);

    let tickets: Arc<Mutex<Vec<Ticket>>> = Arc::new(Mutex::new(Vec::new()));
    let pending: Arc<Mutex<Option<PendingAction>>> = Arc::new(Mutex::new(None));

    let app = AppWindow::new().expect("Failed to create application window");
    reload(&app, &items_dir, &tickets, &milestones_path);

    // Fixed model arrays — must match the ComboBox defaults in app.slint.
    const PRIORITY_MODEL: &[&str] = &["must", "should", "could"];
    const TYPE_MODEL: &[&str] = &[
        "feature", "bug", "refactor", "perf", "security", "chore", "docs", "test", "setup", "infra",
    ];
    const STATUS_MODEL: &[&str] = &[
        "OPEN",
        "READY",
        "ON-HOLD",
        "IN_PROGRESS",
        "AWAITING_OPERATOR",
        "CANCELED",
        "DONE",
    ];

    /// ComboBox model and selected index. A non-canonical value is prepended.
    fn enum_combo(known: &[&str], current: &str) -> (slint::ModelRc<slint::SharedString>, i32) {
        if let Some(idx) = known.iter().position(|&v| v == current) {
            let items: Vec<slint::SharedString> = known.iter().map(|&s| s.into()).collect();
            (slint::ModelRc::new(slint::VecModel::from(items)), idx as i32)
        } else if current.is_empty() {
            // Missing line: show an empty choice, not the first known value.
            let mut items: Vec<slint::SharedString> = Vec::with_capacity(known.len() + 1);
            items.push("".into());
            items.extend(known.iter().map(|&s| s.into()));
            (slint::ModelRc::new(slint::VecModel::from(items)), 0)
        } else {
            let mut items: Vec<slint::SharedString> = Vec::with_capacity(known.len() + 1);
            items.push(current.into());
            items.extend(known.iter().map(|&s| s.into()));
            (slint::ModelRc::new(slint::VecModel::from(items)), 0)
        }
    }

    fn apply_dep_warning(app: &AppWindow, deps_text: &str, tickets: &[Ticket]) {
        let deps = parse_comma_list(deps_text);
        let known: Vec<String> = tickets.iter().map(|t| t.frontmatter.id.clone()).collect();
        let unknown = unknown_dependency_ids(&deps, &known);
        if unknown.is_empty() {
            app.set_dialog_dep_warning("".into());
        } else {
            app.set_dialog_dep_warning(
                format!("Unknown dependency ID(s): {}", unknown.join(", ")).into(),
            );
        }
    }

    fn apply_security_gate(app: &AppWindow, items_dir: &std::path::Path, id: &str, ticket_type: &str) {
        if ticket_type == "security" {
            let exists = private_ticket_exists(items_dir, id);
            app.set_dialog_security_blocked(!exists);
            if exists {
                app.set_dialog_security_warning("".into());
            } else {
                let action = if app.get_dialog_is_create() {
                    "create"
                } else {
                    "save"
                };
                app.set_dialog_security_warning(
                    format!(
                        "type is security: {} is blocked until backlog/private/{}.md exists.",
                        action, id
                    )
                    .into(),
                );
            }
        } else {
            app.set_dialog_security_blocked(false);
            app.set_dialog_security_warning("".into());
        }
    }

    fn refresh_create_id(app: &AppWindow, items_dir: &std::path::Path, archive_dir: &std::path::Path, answers_path: &std::path::Path, tickets: &[Ticket]) -> String {
        let key = resolve_project_key(answers_path, tickets);
        let digits = ticket::read_ticket_id_digits(answers_path);
        let next_id = next_ticket_id(&key, digits, items_dir, archive_dir);
        app.set_dialog_next_id(next_id.clone().into());
        app.set_edit_id(next_id.clone().into());
        next_id
    }

    // --- New item: requested (seed from template, next ID) ---
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let archive_dir_c = archive_dir.clone();
        let answers_path_c = answers_path.clone();
        let template_path_c = template_path.clone();
        let tickets_c = tickets.clone();
        app.on_new_item_requested(move || {
            let locked = tickets_c.lock().unwrap();
            let key = resolve_project_key(&answers_path_c, &locked);
            info!("New item requested. Project key: {}", key);
            let digits = ticket::read_ticket_id_digits(&answers_path_c);
            let next_id = next_ticket_id(&key, digits, &items_dir_c, &archive_dir_c);
            info!("Next ID: {}", next_id);
            let seed = match load_template_seed(&template_path_c) {
                Ok(s) => s,
                Err(e) => {
                    warn!("Cannot seed create dialog from template: {}", e);
                    if let Some(app) = app_weak.upgrade() {
                        app.set_dialog_error(e.into());
                    }
                    return;
                }
            };
            if let Some(app) = app_weak.upgrade() {
                let (status_model, status_idx) = enum_combo(STATUS_MODEL, &seed.status);
                let (priority_model, priority_idx) = enum_combo(PRIORITY_MODEL, &seed.priority);
                let (type_model, type_idx) = enum_combo(TYPE_MODEL, &seed.ticket_type);
                app.set_dialog_is_create(true);
                app.set_dialog_next_id(next_id.clone().into());
                app.set_edit_id(next_id.clone().into());
                app.set_edit_title(seed.title.into());
                app.set_dialog_title(app.get_edit_title());
                app.set_edit_status_model(status_model);
                app.set_edit_status_index(status_idx);
                app.set_edit_priority_model(priority_model);
                app.set_edit_priority_index(priority_idx);
                app.set_dialog_priority_index(priority_idx);
                app.set_edit_type_model(type_model);
                app.set_edit_type_index(type_idx);
                app.set_edit_milestone(seed.milestone.into());
                app.set_edit_deps(format_comma_list(&seed.dependencies).into());
                app.set_edit_ref_adrs(format_comma_list(&seed.ref_adrs).into());
                app.set_edit_ref_prds(format_comma_list(&seed.ref_prds).into());
                app.set_edit_ref_docs(format_comma_list(&seed.ref_docs).into());
                app.set_edit_body(seed.body.into());
                app.set_edit_broken(false);
                app.set_edit_file("".into());
                app.set_edit_parse_error("".into());
                app.set_dialog_error("".into());
                app.set_edit_error("".into());
                app.set_dialog_more_open(false);
                apply_dep_warning(&app, &app.get_edit_deps(), &locked);
                apply_security_gate(&app, &items_dir_c, &next_id, &seed.ticket_type);
            }
        });
    }

    // --- New item: confirmed (create file, reload) ---
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let archive_dir_c = archive_dir.clone();
        let answers_path_c = answers_path.clone();
        let template_path_c = template_path.clone();
        let tickets_c = tickets.clone();
        let milestones_path_c = milestones_path.clone();
        app.on_new_item_confirmed(
            move |title, status, priority, ticket_type, milestone, deps, adrs, prds, docs, body| {
                let app = match app_weak.upgrade() {
                    Some(a) => a,
                    None => return,
                };

                let locked = tickets_c.lock().unwrap();
                let status = status.to_string();
                let column: Vec<Ticket> = locked
                    .iter()
                    .filter(|t| t.frontmatter.status.eq_ignore_ascii_case(&status))
                    .cloned()
                    .collect();
                let id = app.get_dialog_next_id().to_string();
                if !ticket_id_is_safe(&id) {
                    let refreshed = refresh_create_id(
                        &app,
                        &items_dir_c,
                        &archive_dir_c,
                        &answers_path_c,
                        &locked,
                    );
                    apply_security_gate(&app, &items_dir_c, &refreshed, ticket_type.as_str());
                    app.set_dialog_error(format!("Invalid ticket ID; proposed ID refreshed to {}.", refreshed).into());
                    return;
                }
                let dest = items_dir_c.join(format!("{}.md", id));
                if dest.exists() {
                    let refreshed = refresh_create_id(
                        &app,
                        &items_dir_c,
                        &archive_dir_c,
                        &answers_path_c,
                        &locked,
                    );
                    apply_security_gate(&app, &items_dir_c, &refreshed, ticket_type.as_str());
                    app.set_dialog_error(
                        format!(
                            "ID {} is already taken; proposed ID refreshed to {}.",
                            id, refreshed
                        )
                        .into(),
                    );
                    return;
                }
                drop(locked);

                if ticket_type.as_str() == "security" && !private_ticket_exists(&items_dir_c, &id) {
                    apply_security_gate(&app, &items_dir_c, &id, "security");
                    return;
                }
                let deps_v = parse_comma_list(&deps);
                let adrs_v = parse_comma_list(&adrs);
                let prds_v = parse_comma_list(&prds);
                let docs_v = parse_comma_list(&docs);
                info!(
                    "Creating ticket {} (title={:?}, status={}, priority={})",
                    id, title, status, priority
                );

                let text = NewTicketText {
                    title: title.as_str(),
                    status: status.as_str(),
                    priority: priority.as_str(),
                    ticket_type: ticket_type.as_str(),
                    milestone: milestone.as_str(),
                    dependencies: &deps_v,
                    ref_adrs: &adrs_v,
                    ref_prds: &prds_v,
                    ref_docs: &docs_v,
                    body: body.as_str(),
                };
                match create_ticket_in_column_with(
                    &id,
                    &items_dir_c,
                    &template_path_c,
                    &column,
                    Some(text),
                ) {
                    Ok(path) => {
                        info!("Created {:?}", path);
                        reload(&app, &items_dir_c, &tickets_c, &milestones_path_c);
                        app.set_dialog_visible(false);
                    }
                    Err(e) => {
                        warn!("Failed to create ticket: {}", e);
                        app.set_dialog_error(e.into());
                    }
                }
            },
        );
    }

    // --- New item: cancelled ---
    {
        let app_weak = app.as_weak();
        app.on_new_item_cancelled(move || {
            if let Some(app) = app_weak.upgrade() {
                app.set_dialog_visible(false);
            }
        });
    }

    // --- Dialog: live dependency warning and security gate ---
    {
        let app_weak = app.as_weak();
        let tickets_c = tickets.clone();
        app.on_dialog_deps_edited(move |text| {
            if let Some(app) = app_weak.upgrade() {
                apply_dep_warning(&app, text.as_str(), &tickets_c.lock().unwrap());
            }
        });
    }
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        app.on_dialog_type_changed(move |ticket_type| {
            if let Some(app) = app_weak.upgrade() {
                let id = if app.get_dialog_is_create() {
                    app.get_dialog_next_id().to_string()
                } else {
                    app.get_edit_id().to_string()
                };
                apply_security_gate(&app, &items_dir_c, &id, ticket_type.as_str());
            }
        });
    }

    // --- Drag: ghost ticket lookup ---
    {
        let app_weak = app.as_weak();
        let tickets_c = tickets.clone();
        app.on_drag_started_rust(move |id| {
            let locked = tickets_c.lock().unwrap();
            if let Some(t) = locked.iter().find(|t| t.frontmatter.id == id.as_str()) {
                if let Some(app) = app_weak.upgrade() {
                    app.set_drag_ghost_ticket(to_ticket_data(t));
                }
            }
        });
    }

    // --- Drag-and-drop reorder ---
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let tickets_c = tickets.clone();
        let milestones_path_c = milestones_path.clone();
        let pending_c = pending.clone();
        app.on_reorder_ticket(move |dragged_id, after_id, column_status| {
            let app = match app_weak.upgrade() {
                Some(a) => a,
                None => return,
            };

            let dragged_id = dragged_id.to_string();
            let after_id = after_id.to_string();
            let column_status = column_status.to_string();

            info!(
                "reorder-ticket: dragged={}, after={:?}, column={}",
                dragged_id,
                if after_id.is_empty() { "<top>" } else { &after_id },
                column_status
            );

            let locked = tickets_c.lock().unwrap();

            // A flagged card is not written until its title line is repaired.
            if let Some(t) = broken_ticket(&locked, &dragged_id) {
                drop(locked);
                let action = PendingAction::Reorder { dragged_id, after_id, column_status };
                offer_repair(&app, &pending_c, &t, action);
                return;
            }

            // Tickets currently in the target column, in display order.
            let column_tickets: Vec<Ticket> = locked
                .iter()
                .filter(|t| t.frontmatter.status.eq_ignore_ascii_case(&column_status))
                .cloned()
                .collect();
            drop(locked);

            // Every drop, within a column or across columns, ends with a real
            // order that matches where the card was dropped.
            match apply_drop(&items_dir_c, &dragged_id, &after_id, &column_status, &column_tickets) {
                Ok(order) => {
                    info!("Dropped {} in {} @ {:.6}", dragged_id, column_status, order);
                    reload(&app, &items_dir_c, &tickets_c, &milestones_path_c);
                }
                Err(e) => warn!("Drop failed: {}", e),
            }
        });
    }

    // --- Milestones: move a not-done ticket to another milestone ---
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let tickets_c = tickets.clone();
        let milestones_path_c = milestones_path.clone();
        let pending_c = pending.clone();
        app.on_move_to_milestone(move |id, target| {
            let app = match app_weak.upgrade() {
                Some(a) => a,
                None => return,
            };
            let id = id.to_string();
            let target = target.to_string();

            // Check again against what is on disk now: only a ticket that is
            // not done can move, and only to an open (not closed) milestone.
            let locked = tickets_c.lock().unwrap();
            // Dropping a card on the milestone it is already in changes nothing.
            if locked.iter().any(|t| {
                t.frontmatter.id == id
                    && t.frontmatter.milestone.as_deref().unwrap_or("").trim() == target
            }) {
                return;
            }
            let allowed = locked.iter().find(|t| t.frontmatter.id == id).map(|t| {
                !milestones::is_done(t) && !milestones::is_canceled(t)
            }).unwrap_or(false);
            let file = milestones::read_file(&milestones_path_c);
            let views = milestones::build(&locked, &file);
            let flagged = broken_ticket(&locked, &id);
            drop(locked);
            let target_open = views.iter().any(|v| v.name == target && v.droppable());
            if !allowed || !target_open {
                warn!("Move of {} to milestone {:?} refused", id, target);
                return;
            }

            // A flagged card is not written until its title line is repaired.
            if let Some(t) = flagged {
                offer_repair(&app, &pending_c, &t, PendingAction::MoveToMilestone { id, target });
                return;
            }

            info!("Moving {} to milestone {:?}", id, target);
            match ticket::write_milestone(&items_dir_c.join(format!("{}.md", id)), &target) {
                Ok(()) => {
                    reload(&app, &items_dir_c, &tickets_c, &milestones_path_c);
                }
                Err(e) => warn!("Move failed: {}", e),
            }
        });
    }

    // --- Board switch: "Current milestone" or "All tasks" ---
    {
        let app_weak = app.as_weak();
        let tickets_c = tickets.clone();
        let milestones_path_c = milestones_path.clone();
        app.on_board_focus_changed(move || {
            if let Some(app) = app_weak.upgrade() {
                populate_board(&app, &tickets_c.lock().unwrap(), &milestones_path_c);
            }
        });
    }

    // --- Milestones: close and reopen ---
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let tickets_c = tickets.clone();
        let milestones_path_c = milestones_path.clone();
        app.on_close_milestone(move |name| {
            let app = match app_weak.upgrade() {
                Some(a) => a,
                None => return,
            };
            let name = name.to_string();
            let locked = tickets_c.lock().unwrap();
            let file = milestones::read_file(&milestones_path_c);
            let mut views = milestones::build(&locked, &file);
            // Closing is only allowed when nothing in the milestone is left to do.
            match views.iter_mut().find(|v| v.name == name && !v.unassigned) {
                Some(v) if v.can_close() => v.closed = true,
                _ => {
                    warn!("Close of milestone {:?} refused", name);
                    return;
                }
            }
            let entries = milestones::entries_of(&views);
            drop(locked);
            match milestones::write_file(&milestones_path_c, &entries) {
                Ok(()) => {
                    info!("Closed milestone {:?}", name);
                    reload(&app, &items_dir_c, &tickets_c, &milestones_path_c);
                }
                Err(e) => warn!("Close failed: {}", e),
            }
        });
    }
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let tickets_c = tickets.clone();
        let milestones_path_c = milestones_path.clone();
        app.on_reopen_milestone(move |name| {
            let app = match app_weak.upgrade() {
                Some(a) => a,
                None => return,
            };
            let name = name.to_string();
            let locked = tickets_c.lock().unwrap();
            let file = milestones::read_file(&milestones_path_c);
            let mut views = milestones::build(&locked, &file);
            if let Some(v) = views.iter_mut().find(|v| v.name == name && !v.unassigned) {
                v.closed = false;
            }
            let entries = milestones::entries_of(&views);
            drop(locked);
            match milestones::write_file(&milestones_path_c, &entries) {
                Ok(()) => {
                    info!("Reopened milestone {:?}", name);
                    reload(&app, &items_dir_c, &tickets_c, &milestones_path_c);
                }
                Err(e) => warn!("Reopen failed: {}", e),
            }
        });
    }

    // --- Card clicked: open the shared ticket dialog in edit mode ---
    {
        let app_weak = app.as_weak();
        let tickets_c = tickets.clone();
        let items_dir_c = items_dir.clone();
        app.on_card_clicked(move |id| {
            let app = match app_weak.upgrade() {
                Some(a) => a,
                None => return,
            };
            let locked = tickets_c.lock().unwrap();
            if let Some(t) = locked.iter().find(|t| t.frontmatter.id == id.as_str()) {
                let (status_model, status_idx) = enum_combo(STATUS_MODEL, &t.frontmatter.status);
                let (priority_model, priority_idx) =
                    enum_combo(PRIORITY_MODEL, &t.frontmatter.priority);
                let (type_model, type_idx) = enum_combo(TYPE_MODEL, &t.frontmatter.ticket_type);
                app.set_dialog_is_create(false);
                app.set_dialog_more_open(false);
                app.set_edit_id(t.frontmatter.id.clone().into());
                app.set_edit_title(t.frontmatter.title.clone().into());
                app.set_edit_status_model(status_model);
                app.set_edit_status_index(status_idx);
                app.set_edit_priority_model(priority_model);
                app.set_edit_priority_index(priority_idx);
                app.set_edit_type_model(type_model);
                app.set_edit_type_index(type_idx);
                app.set_edit_milestone(t.frontmatter.milestone.clone().unwrap_or_default().into());
                app.set_edit_deps(format_comma_list(&t.frontmatter.dependencies).into());
                app.set_edit_ref_adrs(format_comma_list(&t.frontmatter.references.adrs).into());
                app.set_edit_ref_prds(format_comma_list(&t.frontmatter.references.prds).into());
                app.set_edit_ref_docs(format_comma_list(&t.frontmatter.references.docs).into());
                app.set_edit_body(t.body.clone().into());
                app.set_edit_broken(t.is_broken());
                app.set_edit_file(t.file_name().into());
                app.set_edit_parse_error(t.parse_error.clone().unwrap_or_default().into());
                app.set_edit_error("".into());
                app.set_dialog_error("".into());
                apply_security_gate(
                    &app,
                    &items_dir_c,
                    &t.frontmatter.id,
                    &t.frontmatter.ticket_type,
                );
                apply_dep_warning(&app, &format_comma_list(&t.frontmatter.dependencies), &locked);
                app.set_dialog_visible(true);
            }
        });
    }

    // --- Edit confirmed: write fields, maybe move status ---
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let tickets_c = tickets.clone();
        let milestones_path_c = milestones_path.clone();
        let pending_c = pending.clone();
        app.on_edit_confirmed(
            move |id, title, status, priority, ticket_type, milestone, deps, adrs, prds, docs, body| {
                let app = match app_weak.upgrade() {
                    Some(a) => a,
                    None => return,
                };
                if !ticket_id_is_safe(id.as_str()) {
                    app.set_edit_error("Invalid ticket ID.".into());
                    return;
                }
                if ticket_type.as_str() == "security"
                    && !private_ticket_exists(&items_dir_c, id.as_str())
                {
                    apply_security_gate(&app, &items_dir_c, id.as_str(), "security");
                    return;
                }
                let flagged = broken_ticket(&tickets_c.lock().unwrap(), id.as_str());
                if let Some(t) = flagged {
                    let action = PendingAction::Edit {
                        id: id.to_string(),
                        title: title.to_string(),
                        status: status.to_string(),
                        priority: priority.to_string(),
                        ticket_type: ticket_type.to_string(),
                        milestone: milestone.to_string(),
                        deps: deps.to_string(),
                        ref_adrs: adrs.to_string(),
                        ref_prds: prds.to_string(),
                        ref_docs: docs.to_string(),
                        body: body.to_string(),
                    };
                    offer_repair(&app, &pending_c, &t, action);
                    return;
                }
                let path = items_dir_c.join(format!("{}.md", id));
                let fields = EditFields {
                    title: title.to_string(),
                    priority: priority.to_string(),
                    ticket_type: ticket_type.to_string(),
                    milestone: milestone.to_string(),
                    dependencies: parse_comma_list(&deps),
                    ref_adrs: parse_comma_list(&adrs),
                    ref_prds: parse_comma_list(&prds),
                    ref_docs: parse_comma_list(&docs),
                    body: body.to_string(),
                };
                let original_status = tickets_c
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|t| t.frontmatter.id == id.as_str())
                    .map(|t| t.frontmatter.status.clone());
                let status_changed = original_status.as_deref() != Some(status.as_str());

                if let Err(e) = write_fields(&path, &fields) {
                    warn!("Edit failed for {}: {}", id, e);
                    app.set_edit_error(e.into());
                    return;
                }

                if status_changed {
                    let locked = tickets_c.lock().unwrap();
                    let all = locked.clone();
                    drop(locked);
                    if let Err(e) =
                        apply_status_change(&items_dir_c, id.as_str(), status.as_str(), &all)
                    {
                        warn!("Status change failed for {}: {}", id, e);
                        app.set_edit_error(e.into());
                        return;
                    }
                }

                info!(
                    "Edited ticket {} (priority={}, type={}, status={})",
                    id, priority, ticket_type, status
                );
                reload(&app, &items_dir_c, &tickets_c, &milestones_path_c);
                app.set_dialog_visible(false);
            },
        );
    }

    // --- Repair of a flagged ticket's title line: agreed or declined ---
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let tickets_c = tickets.clone();
        let milestones_path_c = milestones_path.clone();
        let pending_c = pending.clone();
        app.on_repair_confirmed(move || {
            let app = match app_weak.upgrade() {
                Some(a) => a,
                None => return,
            };
            let action = match pending_c.lock().unwrap().take() {
                Some(a) => a,
                None => return,
            };
            let id = match &action {
                PendingAction::Reorder { dragged_id, .. } => dragged_id.clone(),
                PendingAction::MoveToMilestone { id, .. } => id.clone(),
                PendingAction::Edit { id, .. } => id.clone(),
            };
            let path = items_dir_c.join(format!("{}.md", id));
            match repair_title(&path) {
                Ok(()) => {
                    info!("Repaired the title line of {}", id);
                    reload(&app, &items_dir_c, &tickets_c, &milestones_path_c);
                }
                Err(e) => {
                    warn!("Repair of {} failed: {}", id, e);
                    app.set_edit_error(e.into());
                    return;
                }
            }
            // The card is no longer flagged, so the action goes through now.
            match action {
                PendingAction::Reorder { dragged_id, after_id, column_status } => {
                    app.invoke_reorder_ticket(dragged_id.into(), after_id.into(), column_status.into());
                }
                PendingAction::MoveToMilestone { id, target } => {
                    app.invoke_move_to_milestone(id.into(), target.into());
                }
                PendingAction::Edit {
                    id,
                    title,
                    status,
                    priority,
                    ticket_type,
                    milestone,
                    deps,
                    ref_adrs,
                    ref_prds,
                    ref_docs,
                    body,
                } => {
                    app.invoke_edit_confirmed(
                        id.into(),
                        title.into(),
                        status.into(),
                        priority.into(),
                        ticket_type.into(),
                        milestone.into(),
                        deps.into(),
                        ref_adrs.into(),
                        ref_prds.into(),
                        ref_docs.into(),
                        body.into(),
                    );
                }
            }
        });
    }
    {
        let pending_c = pending.clone();
        app.on_repair_cancelled(move || {
            // Declined: nothing was written, and nothing will be.
            *pending_c.lock().unwrap() = None;
        });
    }

    // --- Edit cancelled ---
    {
        let app_weak = app.as_weak();
        app.on_edit_cancelled(move || {
            if let Some(app) = app_weak.upgrade() {
                app.set_dialog_visible(false);
            }
        });
    }

    // --- Outside changes: watch the ticket files and the milestone file ---
    let outside = OutsideReload {
        app: app.as_weak(),
        items_dir: items_dir.clone(),
        milestones_path: milestones_path.clone(),
        tickets: tickets.clone(),
    };
    // Kept until the window closes; dropping it stops the watcher.
    let watching = watch::start(&items_dir, &milestones_path, watch::Timing::default(), move || {
        // Runs on the watcher's thread. The reload itself must run on the UI thread.
        let ctx = outside.clone();
        if slint::invoke_from_event_loop(move || reload_after_outside_change(ctx)).is_err() {
            debug!("The window is gone; ignoring a file change");
        }
    });
    match watching.mechanism {
        watch::Mechanism::Events => info!("Board refreshes from file system events"),
        watch::Mechanism::Polling => {
            warn!("Board refreshes by checking the files every {:?}", watch::POLL_INTERVAL)
        }
    }

    app.run().expect("Failed to run application");
    drop(watching);
}
