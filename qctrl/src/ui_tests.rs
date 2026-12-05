//! Drag tests for the milestones view (SB-012), run against Slint's testing
//! backend with a fake window and fake pointer events.
//!
//! They live in one test function because the testing backend can only be
//! initialised once per process.

use super::*;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

fn ticket(id: &str) -> TicketData {
    TicketData {
        id: id.into(),
        title: format!("Ticket {}", id).into(),
        status: "OPEN".into(),
        priority: "must".into(),
        ticket_type: "feature".into(),
        milestone: "M1".into(),
        body: "".into(),
        priority_colour: slint::Color::from_rgb_u8(200, 0, 0),
    }
}

fn column(name: &str, closed: bool, ids: &[&str]) -> MilestoneData {
    let not_done: Vec<TicketData> = ids.iter().map(|i| ticket(i)).collect();
    MilestoneData {
        name: name.into(),
        label: name.into(),
        closed,
        droppable: !closed,
        can_close: false,
        done_count: 0,
        total_count: ids.len() as i32,
        not_done: slint::ModelRc::new(slint::VecModel::from(not_done)),
        done: slint::ModelRc::new(slint::VecModel::from(Vec::<TicketData>::new())),
    }
}

fn model(columns: Vec<MilestoneData>) -> slint::ModelRc<MilestoneData> {
    slint::ModelRc::new(slint::VecModel::from(columns))
}

fn at(x: f32, y: f32) -> slint::LogicalPosition {
    slint::LogicalPosition::new(x, y)
}

#[test]
fn dragging_in_the_milestones_view() {
    i_slint_backend_testing::init_integration_test_with_mock_time();
    let app = AppWindow::new().unwrap();
    // Match AppWindow preferred size so all 7 board columns are in view (SB-013).
    app.window().set_size(slint::LogicalSize::new(1680.0, 800.0));
    app.set_view(1);
    app.show().unwrap();
    let win = app.window();

    // 1. The dragged card sits under the cursor wherever it is in the column
    //    (the first, the third and the sixth card used to drift away).
    let ids: Vec<String> = (1..=9).map(|i| format!("T-{}", i)).collect();
    let id_refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
    app.set_milestones(model(vec![column("M1", false, &id_refs)]));
    let mut seen = std::collections::BTreeSet::new();
    let mut y = 100.0f32;
    while y < 780.0 {
        win.dispatch_event(WindowEvent::PointerMoved { position: at(120.0, y) });
        win.dispatch_event(WindowEvent::PointerPressed { position: at(120.0, y), button: PointerEventButton::Left });
        let id = app.get_drag_id().to_string();
        if !id.is_empty() && seen.insert(id.clone()) {
            assert_eq!(app.get_drag_y(), y, "card {id}: ghost y");
            assert_eq!(app.get_drag_x(), 120.0, "card {id}: ghost x");
        }
        win.dispatch_event(WindowEvent::PointerReleased { position: at(120.0, y), button: PointerEventButton::Left });
        y += 5.0;
    }
    assert_eq!(seen.len(), 9, "every card could be picked up: {:?}", seen);

    // 2. Where a card can be dropped. Columns start at x=20, are 300 wide and
    //    10 apart: M1 20..320, M2 330..630, M3 (closed) 640..940.
    app.set_milestones(model(vec![
        column("M1", false, &["A-1", "A-2", "A-3", "A-4", "A-5"]),
        column("M2", false, &["B-1"]),
        column("M3", true, &[]),
    ]));
    let moves: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = moves.clone();
    app.on_move_to_milestone(move |id, to| sink.borrow_mut().push((id.to_string(), to.to_string())));

    // The app tells the window which ticket is being dragged (its milestone
    // decides which column counts as "own"); do the same here.
    let weak = app.as_weak();
    app.on_drag_started_rust(move |id| weak.unwrap().set_drag_ghost_ticket(ticket(&id)));

    // Where the columns and cards really are, so the test doesn't depend on a
    // font or a style. Everything below is aimed relative to them.
    let rect = |e: &i_slint_backend_testing::ElementHandle| {
        let (p, z) = (e.absolute_position(), e.size());
        (p.x, p.y, z.width, z.height)
    };
    let mut cols: Vec<(f32, f32, f32, f32)> =
        i_slint_backend_testing::ElementHandle::find_by_element_type_name(&app, "MilestoneColumn")
            .map(|e| rect(&e))
            .collect();
    cols.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cards: Vec<(f32, f32, f32, f32)> =
        i_slint_backend_testing::ElementHandle::find_by_element_type_name(&app, "MilestoneCard")
            .map(|e| rect(&e))
            .collect();
    cards.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let note = format!("window {:?}, columns {:?}, cards {:?}", win.size(), cols, cards);
    assert_eq!(cols.len(), 3, "three columns: {note}");
    assert_eq!(cards.len(), 6, "six cards: {note}");
    let centre_x = |c: (f32, f32, f32, f32)| c.0 + c.2 / 2.0;
    let fourth = cards[3]; // A-4, the fourth card of the first column
    let (press_x, press_y) = (fourth.0 + fourth.2 / 2.0, fourth.1 + fourth.3 / 2.0);
    let win_h = win.size().height as f32;

    // (label, release x, release y, expected column under the cursor, expected move)
    let drops: [(&str, f32, f32, i32, bool); 9] = [
        ("own column", centre_x(cols[0]), press_y, 0, false),
        ("another open milestone", centre_x(cols[1]), press_y, 1, true),
        ("top of another open milestone", centre_x(cols[1]), cols[1].1 + 20.0, 1, true),
        ("closed milestone", centre_x(cols[2]), press_y, 2, false),
        ("gap between columns", (cols[0].0 + cols[0].2 + cols[1].0) / 2.0, press_y, -1, false),
        ("past the last column", cols[2].0 + cols[2].2 + 100.0, press_y, -1, false),
        ("left of the first column", cols[0].0 - 8.0, press_y, -1, false),
        ("header area", centre_x(cols[1]), 30.0, -1, false),
        ("below the milestones area", centre_x(cols[1]), win_h - 1.0, -1, false),
    ];
    for (label, x, y, column_index, moved) in drops {
        let before = moves.borrow().len();
        win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x, press_y) });
        win.dispatch_event(WindowEvent::PointerPressed { position: at(press_x, press_y), button: PointerEventButton::Left });
        assert_eq!(app.get_drag_id(), "A-4", "{label}: picked up A-4 at ({press_x}, {press_y}): {note}");
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
        assert_eq!(app.get_ms_hover_index(), column_index, "{label}: column under ({x}, {y}): {note}");
        win.dispatch_event(WindowEvent::PointerReleased { position: at(x, y), button: PointerEventButton::Left });
        assert_eq!(moves.borrow().len() > before, moved, "{label}: move requested: {note}");
    }
    assert_eq!(
        moves.borrow().as_slice(),
        &[("A-4".to_string(), "M2".to_string()), ("A-4".to_string(), "M2".to_string())]
    );

    board_switch(&app);
    board_drops(&app);
}

fn board_ticket(id: &str, status: &str, milestone: Option<&str>) -> crate::ticket::Ticket {
    crate::ticket::Ticket {
        frontmatter: crate::ticket::TicketFrontmatter {
            id: id.to_string(),
            title: format!("Ticket {id}"),
            status: status.to_string(),
            priority: "must".to_string(),
            ticket_type: "feature".to_string(),
            order: None,
            milestone: milestone.map(String::from),
        },
        body: String::new(),
        path: std::path::PathBuf::new(),
    }
}

fn rows(model: slint::ModelRc<TicketData>) -> usize {
    use slint::Model;
    model.row_count()
}

/// The "Current milestone" / "All tasks" switch decides which tickets the board shows.
fn board_switch(app: &AppWindow) {
    let dir = std::env::temp_dir().join(format!("qctrl-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("milestones.yaml"); // missing: nothing is closed
    let tickets = vec![
        board_ticket("A-1", "OPEN", Some("M1")),
        board_ticket("A-2", "DONE", Some("M1")),
        board_ticket("A-3", "OPEN", Some("M2")),
        board_ticket("A-4", "READY", None),
        board_ticket("A-5", "CANCELED", Some("M1")),
    ];

    assert!(!app.get_board_all(), "the board starts on the current milestone");
    populate_board(app, &tickets, &path);
    assert_eq!(app.get_current_milestone(), "M1");
    assert_eq!(rows(app.get_tickets_open()), 1, "current milestone: only A-1 is open");
    assert_eq!(rows(app.get_tickets_ready()), 0, "a ticket without a milestone is hidden");
    assert_eq!(rows(app.get_tickets_done()), 1);
    assert_eq!(rows(app.get_tickets_canceled()), 1);

    app.set_board_all(true);
    populate_board(app, &tickets, &path);
    assert_eq!(rows(app.get_tickets_open()), 2, "all tasks: every ticket");
    assert_eq!(rows(app.get_tickets_ready()), 1);

    // With every milestone closed there is no current milestone: the board shows
    // everything, whatever the switch says.
    app.set_board_all(false);
    std::fs::write(&path, "milestones:\n  - name: \"M1\"\n    closed: true\n  - name: \"M2\"\n    closed: true\n").unwrap();
    populate_board(app, &tickets, &path);
    assert_eq!(app.get_current_milestone(), "");
    assert_eq!(rows(app.get_tickets_open()), 2, "no current milestone: all tasks");
    assert_eq!(rows(app.get_tickets_ready()), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// On the board a card must be dropped inside a column.
fn board_drops(app: &AppWindow) {
    let win = app.window();
    app.set_view(0);
    app.set_board_all(true);
    let tickets = vec![
        board_ticket("A-1", "OPEN", Some("M1")),
        board_ticket("A-2", "OPEN", Some("M1")),
        board_ticket("A-3", "READY", Some("M1")),
    ];
    populate_board(app, &tickets, std::path::Path::new("/nonexistent/milestones.yaml"));

    let moves: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = moves.clone();
    app.on_reorder_ticket(move |id, _after, status| sink.borrow_mut().push((id.to_string(), status.to_string())));
    let weak = app.as_weak();
    let all = tickets.clone();
    app.on_drag_started_rust(move |id| {
        if let Some(t) = all.iter().find(|t| t.frontmatter.id == id.as_str()) {
            weak.unwrap().set_drag_ghost_ticket(to_ticket_data(t));
        }
    });

    let rect = |e: &i_slint_backend_testing::ElementHandle| {
        let (p, z) = (e.absolute_position(), e.size());
        (p.x, p.y, z.width, z.height)
    };
    let mut cols: Vec<(f32, f32, f32, f32)> =
        i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "KanbanColumn")
            .map(|e| rect(&e))
            .collect();
    cols.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cards: Vec<(f32, f32, f32, f32)> =
        i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "TicketCard")
            .map(|e| rect(&e))
            .collect();
    cards.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let note = format!("window {:?}, columns {:?}, cards {:?}", win.size(), cols, cards);
    // At the preferred open width all seven columns (OPEN…DONE) are visible.
    assert_eq!(cols.len(), 7, "all seven board columns are in the window: {note}");
    assert_eq!(cards.len(), 3, "three cards: {note}");
    let centre_x = |c: (f32, f32, f32, f32)| c.0 + c.2 / 2.0;
    let (press_x, press_y) = (centre_x(cards[0]), cards[0].1 + cards[0].3 / 2.0);
    let drop_y = cards[0].1 + 20.0;
    let win_w = win.size().width as f32;
    assert!(centre_x(cols[6]) < win_w, "the DONE column is visible: {note}");

    // (label, release x, release y, expected column under the cursor, expected status)
    let drops: [(&str, f32, f32, &str, Option<&str>); 6] = [
        ("another column", centre_x(cols[1]), drop_y, "READY", Some("READY")),
        ("own column", centre_x(cols[0]), drop_y, "OPEN", Some("OPEN")),
        ("gap between columns", (cols[0].0 + cols[0].2 + cols[1].0) / 2.0, drop_y, "", None),
        ("left of the first column", cols[0].0 - 3.0, drop_y, "", None),
        ("outside the window on the right", win_w + 100.0, drop_y, "", None),
        ("header area", centre_x(cols[1]), 20.0, "", None),
    ];
    for (label, x, y, column, status) in drops {
        let before = moves.borrow().len();
        win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x, press_y) });
        win.dispatch_event(WindowEvent::PointerPressed { position: at(press_x, press_y), button: PointerEventButton::Left });
        assert_eq!(app.get_drag_id(), "A-1", "{label}: picked up A-1: {note}");
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
        assert_eq!(app.get_drag_hover_col(), column, "{label}: column under ({x}, {y}): {note}");
        win.dispatch_event(WindowEvent::PointerReleased { position: at(x, y), button: PointerEventButton::Left });
        let got: Vec<(String, String)> = moves.borrow()[before..].to_vec();
        match status {
            Some(s) => assert_eq!(got, vec![("A-1".to_string(), s.to_string())], "{label}: drop: {note}"),
            None => assert!(got.is_empty(), "{label}: nothing changes, got {got:?}: {note}"),
        }
    }
}
