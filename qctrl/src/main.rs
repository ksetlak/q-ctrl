mod milestones;
mod prompts;
mod root;
mod ticket;
#[cfg(test)]
mod ui_tests;

use std::sync::{Arc, Mutex};
use prompts::DialogPrompts;
use root::{open_debug_log, resolve_root, working_dir, RootOutcome};
use ticket::{apply_drop, create_ticket_in_column, load_tickets, next_ticket_id, write_fields, EditFields, Ticket};
use log::{debug, info, warn};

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
    }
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

    let tickets = Arc::new(Mutex::new(load_tickets(&items_dir)));

    let app = AppWindow::new().expect("Failed to create application window");
    populate_board(&app, &tickets.lock().unwrap(), &milestones_path);

    // --- New item: requested (compute next ID) ---
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let archive_dir_c = archive_dir.clone();
        let answers_path_c = answers_path.clone();
        let tickets_c = tickets.clone();
        app.on_new_item_requested(move || {
            let locked = tickets_c.lock().unwrap();
            let key = resolve_project_key(&answers_path_c, &locked);
            info!("New item requested. Project key: {}", key);
            let digits = ticket::read_ticket_id_digits(&answers_path_c);
            let next_id = next_ticket_id(&key, digits, &items_dir_c, &archive_dir_c);
            info!("Next ID: {}", next_id);
            if let Some(app) = app_weak.upgrade() {
                app.set_dialog_next_id(next_id.into());
                app.set_dialog_error("".into());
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
        app.on_new_item_confirmed(move |title, priority| {
            let app = match app_weak.upgrade() {
                Some(a) => a,
                None => return,
            };

            let locked = tickets_c.lock().unwrap();
            let key = resolve_project_key(&answers_path_c, &locked);
            // New tickets start in the OPEN column and appear at its bottom.
            let open_column: Vec<Ticket> = locked
                .iter()
                .filter(|t| t.frontmatter.status.eq_ignore_ascii_case("OPEN"))
                .cloned()
                .collect();
            drop(locked);

            let digits = ticket::read_ticket_id_digits(&answers_path_c);
            let next_id = next_ticket_id(&key, digits, &items_dir_c, &archive_dir_c);
            info!("Creating ticket {} (title={:?}, priority={})", next_id, title, priority);

            match create_ticket_in_column(&next_id, &items_dir_c, &template_path_c, &open_column) {
                Ok(path) => {
                    info!("Created {:?}", path);
                    if let Ok(content) = std::fs::read_to_string(&path) {
                        let patched = content
                            .replacen(
                                "title: Short imperative title (≤ 100 characters)",
                                &format!("title: {}", title),
                                1,
                            )
                            .replacen("priority: must", &format!("priority: {}", priority), 1);
                        let _ = std::fs::write(&path, patched);
                    }
                    // On the "Current milestone" board a new ticket joins the
                    // current milestone, so it doesn't vanish at once. On
                    // "All tasks" it keeps the template's milestone.
                    let current = app.get_current_milestone().to_string();
                    if !app.get_board_all() && !current.is_empty() {
                        if let Err(e) = ticket::write_milestone(&path, &current) {
                            warn!("Could not set milestone {:?} on {}: {}", current, next_id, e);
                        }
                    }
                    let fresh = load_tickets(&items_dir_c);
                    *tickets_c.lock().unwrap() = fresh;
                    populate_board(&app, &tickets_c.lock().unwrap(), &milestones_path_c);
                    app.set_dialog_visible(false);
                }
                Err(e) => {
                    warn!("Failed to create ticket: {}", e);
                    app.set_dialog_error(e.into());
                }
            }
        });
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
                    let fresh = load_tickets(&items_dir_c);
                    *tickets_c.lock().unwrap() = fresh;
                    populate_board(&app, &tickets_c.lock().unwrap(), &milestones_path_c);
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
            drop(locked);
            let target_open = views.iter().any(|v| v.name == target && v.droppable());
            if !allowed || !target_open {
                warn!("Move of {} to milestone {:?} refused", id, target);
                return;
            }

            info!("Moving {} to milestone {:?}", id, target);
            match ticket::write_milestone(&items_dir_c.join(format!("{}.md", id)), &target) {
                Ok(()) => {
                    *tickets_c.lock().unwrap() = load_tickets(&items_dir_c);
                    populate_board(&app, &tickets_c.lock().unwrap(), &milestones_path_c);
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
                    populate_board(&app, &tickets_c.lock().unwrap(), &milestones_path_c);
                }
                Err(e) => warn!("Close failed: {}", e),
            }
        });
    }
    {
        let app_weak = app.as_weak();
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
                    populate_board(&app, &tickets_c.lock().unwrap(), &milestones_path_c);
                }
                Err(e) => warn!("Reopen failed: {}", e),
            }
        });
    }

    // Fixed model arrays — must match the ComboBox model order in app.slint exactly.
    const PRIORITY_MODEL: &[&str] = &["must", "should", "could"];
    const TYPE_MODEL: &[&str] = &["feature", "bug", "refactor", "perf", "security", "chore", "docs", "test", "setup", "infra"];

    fn priority_index(s: &str) -> i32 {
        PRIORITY_MODEL.iter().position(|&v| v == s).unwrap_or(0) as i32
    }

    fn type_index(s: &str) -> i32 {
        TYPE_MODEL.iter().position(|&v| v == s).unwrap_or(0) as i32
    }

    // --- Card clicked: open edit dialog ---
    {
        let app_weak = app.as_weak();
        let tickets_c = tickets.clone();
        app.on_card_clicked(move |id| {
            let app = match app_weak.upgrade() {
                Some(a) => a,
                None => return,
            };
            let locked = tickets_c.lock().unwrap();
            if let Some(t) = locked.iter().find(|t| t.frontmatter.id == id.as_str()) {
                app.set_edit_id(t.frontmatter.id.clone().into());
                app.set_edit_status(t.frontmatter.status.clone().into());
                app.set_edit_title(t.frontmatter.title.clone().into());
                app.set_edit_priority_index(priority_index(&t.frontmatter.priority));
                app.set_edit_type_index(type_index(&t.frontmatter.ticket_type));
                app.set_edit_milestone(t.frontmatter.milestone.clone().unwrap_or_default().into());
                app.set_edit_body(t.body.clone().into());
                app.set_edit_error("".into());
                app.set_edit_visible(true);
            }
        });
    }

    // --- Edit confirmed: resolve indices → strings, write fields, reload board ---
    {
        let app_weak = app.as_weak();
        let items_dir_c = items_dir.clone();
        let tickets_c = tickets.clone();
        let milestones_path_c = milestones_path.clone();
        app.on_edit_confirmed(move |id, title, priority_idx, type_idx, milestone, body| {
            let app = match app_weak.upgrade() {
                Some(a) => a,
                None => return,
            };
            let priority = PRIORITY_MODEL.get(priority_idx as usize).copied().unwrap_or("must");
            let ticket_type = TYPE_MODEL.get(type_idx as usize).copied().unwrap_or("feature");
            let path = items_dir_c.join(format!("{}.md", id));
            let fields = EditFields {
                title: title.to_string(),
                priority: priority.to_string(),
                ticket_type: ticket_type.to_string(),
                milestone: milestone.to_string(),
                body: body.to_string(),
            };
            match write_fields(&path, &fields) {
                Ok(()) => {
                    info!("Edited ticket {} (priority={}, type={})", id, priority, ticket_type);
                    let fresh = load_tickets(&items_dir_c);
                    *tickets_c.lock().unwrap() = fresh;
                    populate_board(&app, &tickets_c.lock().unwrap(), &milestones_path_c);
                    app.set_edit_visible(false);
                }
                Err(e) => {
                    warn!("Edit failed for {}: {}", id, e);
                    app.set_edit_error(e.into());
                }
            }
        });
    }

    // --- Edit cancelled ---
    {
        let app_weak = app.as_weak();
        app.on_edit_cancelled(move || {
            if let Some(app) = app_weak.upgrade() {
                app.set_edit_visible(false);
            }
        });
    }

    app.run().expect("Failed to run application");
}
