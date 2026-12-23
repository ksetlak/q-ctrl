//! Drag tests for the milestones view (SB-012), the Enter key in the New
//! Backlog Item dialog (SB-034), the drag-threshold click-vs-drag behaviour
//! (SB-016), horizontal edge auto-scroll while dragging (SB-022), and broken
//! YAML ticket visibility (SB-035), and the reload after changes made outside the
//! app (SB-028), run against Slint's testing backend with a
//! fake window and fake pointer events.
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
        broken: false,
        file: "".into(),
        error: "".into(),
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
        assert_eq!(app.get_drag_id(), "", "pressing alone picks nothing up");
        // A card is picked up once the cursor has moved the threshold away.
        win.dispatch_event(WindowEvent::PointerMoved { position: at(120.0, y + 6.0) });
        let id = app.get_drag_id().to_string();
        if !id.is_empty() && seen.insert(id.clone()) {
            assert_eq!(app.get_drag_y(), y + 6.0, "card {id}: ghost y");
            assert_eq!(app.get_drag_x(), 120.0, "card {id}: ghost x");
        }
        win.dispatch_event(WindowEvent::PointerReleased { position: at(120.0, y + 6.0), button: PointerEventButton::Left });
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
        assert_eq!(app.get_drag_id(), "", "{label}: pressing alone picks nothing up: {note}");
        win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x + 10.0, press_y) });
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
    board_near_drops(&app);
    // Click-vs-drag before column auto-scroll: SB-033 leaves each column's
    // viewport scrolled, which can hide a single card from ElementHandle.
    board_click_vs_drag(&app);
    milestones_click_vs_drag(&app);
    board_autoscroll(&app);
    new_item_enter(&app);
    auto_scroll_board(&app);
    auto_scroll_milestones(&app);
    board_broken_and_unreadable(&app);
    board_outside_reload(&app);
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
            dependencies: Vec::new(),
            references: crate::ticket::TicketReferences::default(),
        },
        body: String::new(),
        path: std::path::PathBuf::new(),
        parse_error: None,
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
        assert_eq!(app.get_drag_id(), "", "{label}: pressing alone picks nothing up: {note}");
        win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x + 10.0, press_y) });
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

/// Dropping a card at or near its own slot must emit the after-id of the slot
/// it already occupies — own, just above and just below all give the same
/// after-id — while a drop further away still emits a different one (SB-023).
fn board_near_drops(app: &AppWindow) {
    let win = app.window();
    win.set_size(slint::LogicalSize::new(1800.0, 800.0));
    app.set_view(0);
    app.set_board_all(true);
    app.set_board_scroll_x(0.0);
    let tickets = vec![
        board_ticket("A-1", "OPEN", Some("M1")),
        board_ticket("A-2", "OPEN", Some("M1")),
        board_ticket("A-3", "OPEN", Some("M1")),
        board_ticket("A-4", "OPEN", Some("M1")),
    ];
    populate_board(app, &tickets, std::path::Path::new("/nonexistent/milestones.yaml"));

    let drops: Rc<RefCell<Vec<(String, String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = drops.clone();
    app.on_reorder_ticket(move |id, after, status| {
        sink.borrow_mut().push((id.to_string(), after.to_string(), status.to_string()))
    });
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
    assert_eq!(cols.len(), 7, "all seven board columns are in the window: {note}");
    assert_eq!(cards.len(), 4, "four cards, all in OPEN: {note}");

    let open = cols[0];
    let x = open.0 + open.2 / 2.0;
    // The cards area starts 38px below the column top (see KanbanColumn).
    assert!((cards[0].1 - open.1 - 38.0).abs() < 1.0, "cards start 38px down: {note}");
    let top = cards[0].1;
    let slot = cards[1].1 - cards[0].1; // 88px card + 6px spacing
    assert!((slot - 94.0).abs() < 1.0, "one slot is 94px: {note}");

    // (label, dragged card index, release y relative to the cards area, expected after-id)
    let cases: [(&str, usize, f32, &str); 7] = [
        ("own slot, middle card", 1, 94.0 + 86.0, "A-1"),
        ("just above the middle card", 1, 86.0, "A-1"),
        ("just below the middle card", 1, 2.0 * 94.0 + 2.0, "A-1"),
        ("far below, middle of the fourth card", 1, 3.0 * 94.0 + 44.0, "A-3"),
        ("top card dropped in the slot below", 0, 94.0 + 2.0, ""),
        ("own slot, bottom card", 3, 3.0 * 94.0 + 86.0, "A-3"),
        ("just above the bottom card", 3, 2.0 * 94.0 + 86.0, "A-3"),
    ];
    for (label, card, rel_y, expected_after) in cases {
        let press_y = cards[card].1 + cards[card].3 / 2.0;
        let release_y = top + rel_y;
        let before = drops.borrow().len();
        let dragged = format!("A-{}", card + 1);
        press(app, x, press_y);
        assert_eq!(app.get_drag_id(), dragged.as_str(), "{label}: picked up {dragged}: {note}");
        pointer_to(app, x, release_y);
        assert_eq!(app.get_drag_hover_col(), "OPEN", "{label}: hovering OPEN: {note}");
        release(app, x, release_y);
        let got: Vec<(String, String, String)> = drops.borrow()[before..].to_vec();
        assert_eq!(
            got,
            vec![(dragged.clone(), expected_after.to_string(), "OPEN".to_string())],
            "{label}: emitted (id, after, status): {note}"
        );
    }
}

/// While a card is dragged, holding the cursor near the top or bottom of a column
/// scrolls that column's card list (SB-033).
fn board_autoscroll(app: &AppWindow) {
    use i_slint_backend_testing::{mock_elapsed_time, ElementHandle};
    use std::time::Duration;

    let win = app.window();
    // All seven columns must be inside the window.
    win.set_size(slint::LogicalSize::new(1800.0, 800.0));
    app.set_view(0);
    app.set_board_all(true);
    app.set_board_scroll_x(0.0);
    let statuses = ["OPEN", "READY", "ON-HOLD", "IN_PROGRESS", "AWAITING_OPERATOR", "CANCELED", "DONE"];
    let mut tickets = Vec::new();
    for (k, status) in statuses.iter().enumerate() {
        // Column 6 (DONE) holds one card only: a list that fits must not move.
        let n = if k == 6 { 1 } else { 15 };
        for i in 0..n {
            tickets.push(board_ticket(&format!("C{k}-{i:02}"), status, Some("M1")));
        }
    }
    populate_board(app, &tickets, std::path::Path::new("/nonexistent/milestones.yaml"));

    let reorders: Rc<RefCell<Vec<(String, String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = reorders.clone();
    app.on_reorder_ticket(move |id, after, status| sink.borrow_mut().push((id.to_string(), after.to_string(), status.to_string())));
    let weak = app.as_weak();
    let all = tickets.clone();
    app.on_drag_started_rust(move |id| {
        if let Some(t) = all.iter().find(|t| t.frontmatter.id == id.as_str()) {
            weak.unwrap().set_drag_ghost_ticket(to_ticket_data(t));
        }
    });

    let cols: Rc<RefCell<Vec<(f32, f32, f32, f32)>>> = Rc::new(RefCell::new({
        let mut v: Vec<(f32, f32, f32, f32)> = ElementHandle::find_by_element_type_name(app, "KanbanColumn")
            .map(|e| {
                let (p, z) = (e.absolute_position(), e.size());
                (p.x, p.y, z.width, z.height)
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }));
    assert_eq!(cols.borrow().len(), 7, "seven columns: {:?}", cols.borrow());
    let refresh_cols = || {
        let mut v: Vec<(f32, f32, f32, f32)> = ElementHandle::find_by_element_type_name(app, "KanbanColumn")
            .map(|e| {
                let (p, z) = (e.absolute_position(), e.size());
                (p.x, p.y, z.width, z.height)
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        *cols.borrow_mut() = v;
    };
    // y of every card of column k that the testing backend lists (cards far outside
    // the visible list are not listed), top to bottom.
    let card_ys = |k: usize| -> Vec<f32> {
        let cols = cols.borrow();
        let mut ys: Vec<f32> = ElementHandle::find_by_element_type_name(app, "TicketCard")
            .map(|e| (e.absolute_position(), e.size()))
            .filter(|(p, z)| p.x + z.width / 2.0 > cols[k].0 && p.x + z.width / 2.0 < cols[k].0 + cols[k].2)
            .map(|(p, _)| p.y)
            .collect();
        ys.sort_by(|a, b| a.total_cmp(b));
        ys
    };
    // Advance the mock clock one 16ms tick at a time and return how far (px, negative =
    // scrolled down) the first listed card of column k moved. The first listed card
    // changes when one scrolls out of the list, so every step is read modulo a slot.
    let advance = |k: usize, n: u32| -> f32 {
        let mut total = 0.0;
        let mut prev = card_ys(k)[0];
        for _ in 0..n {
            mock_elapsed_time(Duration::from_millis(16));
            let cur = card_ys(k)[0];
            let mut d = cur - prev;
            while d > 47.0 { d -= 94.0; }
            while d < -47.0 { d += 94.0; }
            total += d;
            prev = cur;
        }
        total
    };
    let centre_x = |k: usize| {
        let cols = cols.borrow();
        cols[k].0 + cols[k].2 / 2.0
    };
    let col_bottom_y = |k: usize| {
        let cols = cols.borrow();
        cols[k].1 + cols[k].3 - 12.0
    };
    let col_top_y = |k: usize| cols.borrow()[k].1 + 12.0;
    let col_mid_y = |k: usize| {
        let cols = cols.borrow();
        cols[k].1 + cols[k].3 / 2.0
    };
    // Plain clock ticks, for the long scrolls that are not measured step by step.
    let tick = |n: u32| {
        for _ in 0..n {
            mock_elapsed_time(Duration::from_millis(16));
        }
    };
    let start: Vec<Vec<f32>> = (0..7).map(card_ys).collect();
    assert!(start[0].len() >= 6, "the first column lists several cards: {:?} {start:?}", cols.borrow());
    assert_eq!(start[6].len(), 1);
    let cards_top = |k: usize| cols.borrow()[k].1 + 38.0; // where slot 0 starts

    for k in 0..7 {
        // The card is picked up in the neighbouring column, so the scrolled column is not the source.
        let src = (k + 1) % 7;
        let (press_x, press_y) = (centre_x(src), start[src][0] + 30.0);
        let (x, bottom_y, top_y) = (centre_x(k), col_bottom_y(k), col_top_y(k));
        let mid = (x, col_mid_y(k));
        let note = format!("column {k}: columns {:?}", cols.borrow());
        let before = reorders.borrow().len();
        let press = || {
            win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x, press_y) });
            win.dispatch_event(WindowEvent::PointerPressed { position: at(press_x, press_y), button: PointerEventButton::Left });
            assert_eq!(app.get_drag_id(), "", "pressing alone picks nothing up");
            win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x + 10.0, press_y) });
        };

        press();
        assert_eq!(app.get_drag_id().to_string(), format!("C{src}-00"), "picked up: {note}");

        // Nothing scrolls with the cursor in the middle of the list, however long it is held.
        win.dispatch_event(WindowEvent::PointerMoved { position: at(mid.0, mid.1) });
        assert_eq!(advance(k, 5), 0.0, "middle of the list: no scroll: {note}");

        // Bottom edge: scrolls down continuously (10px per 16ms tick), and only this column.
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, bottom_y) });
        assert!(!app.get_drag_hover_col().is_empty(), "hovering a column: {note}");
        let first = advance(k, 5);
        let second = advance(k, 5);
        if k == 6 {
            assert_eq!((first, second), (0.0, 0.0), "a list that fits does not move: {note}");
        } else {
            assert!((first + 50.0).abs() < 12.0 && (second + 50.0).abs() < 12.0, "scrolls steadily down: {first} {second}: {note}");
        }
        for other in (0..7).filter(|o| *o != k) {
            assert_eq!(card_ys(other), start[other], "column {other} does not scroll: {note}");
        }

        // The drop lands where the cursor is (the slot the indicator shows), and scrolling stops with the drop.
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, bottom_y) });
        win.dispatch_event(WindowEvent::PointerReleased { position: at(x, bottom_y), button: PointerEventButton::Left });
        let drops: Vec<(String, String, String)> = reorders.borrow()[before..].to_vec();
        assert_eq!(drops.len(), 1, "one drop: {note}");
        assert_eq!(drops[0].0, format!("C{src}-00"), "dropped card: {note}");
        let slot = if drops[0].1.is_empty() { 0 } else { drops[0].1.rsplit('-').next().unwrap().parse::<i32>().unwrap() + 1 };
        let expected = if k == 6 { 1 } else { ((bottom_y - cards_top(k) - (first + second)) / 94.0).floor() as i32 };
        assert!((slot - expected).abs() <= 1, "dropped in slot {slot}, expected about {expected}: {note}");
        let stopped = card_ys(k);
        assert_eq!(advance(k, 5), 0.0, "nothing scrolls after the drop: {note}");
        assert_eq!(card_ys(k), stopped);
        if k == 6 {
            continue;
        }

        // Top edge: scrolls back up, and stops at the start of the list.
        press();
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, top_y) });
        let up = advance(k, 5);
        assert!((up - 50.0).abs() < 12.0, "scrolls steadily up: {up}: {note}");
        tick(100);
        // (The drop indicator at the top of the list pushes the cards down by up to 9px.)
        assert!((card_ys(k)[0] - start[k][0]).abs() < 12.0, "stops at the start of the list: {:?}: {note}", card_ys(k));
        // Down to the end: stops at the end of the list.
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, bottom_y) });
        tick(200);
        let end = card_ys(k);
        assert_eq!(advance(k, 5), 0.0, "stops at the end of the list: {note}");
        assert_eq!(card_ys(k), end);
        assert!(end.last().unwrap() + 88.0 <= cols.borrow()[k].1 + cols.borrow()[k].3, "last card is fully visible at the end: {note}");
        // Leaving the zone stops it too.
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, top_y + 200.0) });
        win.dispatch_event(WindowEvent::PointerMoved { position: at(mid.0, mid.1) });
        assert_eq!(advance(k, 5), 0.0, "no scroll outside the zones: {note}");
        win.dispatch_event(WindowEvent::PointerReleased { position: at(mid.0, mid.1), button: PointerEventButton::Left });
        // Scroll back to the start for the next round.
        press();
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, top_y) });
        tick(200);
        win.dispatch_event(WindowEvent::PointerReleased { position: at(x, top_y), button: PointerEventButton::Left });
        assert_eq!(card_ys(k)[0], start[k][0], "back at the start: {note}");
    }

    // AC6: edge auto-scroll still works when the board itself is scrolled horizontally.
    // Narrow the window so the board overflows, then set a non-zero board-scroll-x.
    // The testing backend only lists on-screen columns, so match them back to status
    // indices via the pre-scroll geometry.
    let orig_cols = cols.borrow().clone();
    win.set_size(slint::LogicalSize::new(900.0, 800.0));
    app.set_board_scroll_x(-500.0);
    let scroll_x = app.get_board_scroll_x();
    assert!(scroll_x < -1.0, "board scrolled horizontally: {scroll_x}");
    refresh_cols();
    assert!(cols.borrow().len() >= 2, "visible columns after horizontal scroll: {:?}", cols.borrow());
    let status_of = |geom_i: usize| -> usize {
        let (vx, _, _, _) = cols.borrow()[geom_i];
        orig_cols
            .iter()
            .enumerate()
            .map(|(i, (ox, _, _, _))| (i, (ox + scroll_x - vx).abs()))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
            .unwrap()
    };
    // Two distinct tall (non-DONE) columns that are on screen.
    let mut visible_tall: Vec<(usize, usize)> = (0..cols.borrow().len())
        .map(|g| (g, status_of(g)))
        .filter(|(_, s)| *s < 6)
        .collect();
    visible_tall.sort_by_key(|(_, s)| *s);
    visible_tall.dedup_by_key(|(_, s)| *s);
    assert!(visible_tall.len() >= 2, "need two tall columns on screen: {visible_tall:?}");
    let (g_k, k) = visible_tall[0];
    let (g_src, src) = visible_tall[1];
    let ys_k = card_ys(g_k);
    let ys_src = card_ys(g_src);
    assert!(ys_k.len() >= 2 && ys_src.len() >= 1, "cards listed after horizontal scroll: k={k} src={src}");
    let (press_x, press_y) = (centre_x(g_src), ys_src[0] + 30.0);
    let (x, bottom_y) = (centre_x(g_k), col_bottom_y(g_k));
    win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x, press_y) });
    win.dispatch_event(WindowEvent::PointerPressed { position: at(press_x, press_y), button: PointerEventButton::Left });
    assert_eq!(app.get_drag_id(), "", "pressing alone picks nothing up");
    win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x + 10.0, press_y) });
    assert_eq!(app.get_drag_id().to_string(), format!("C{src}-00"), "picked up under horizontal scroll");
    win.dispatch_event(WindowEvent::PointerMoved { position: at(x, bottom_y) });
    let scrolled = advance(g_k, 5);
    assert!((scrolled + 50.0).abs() < 12.0, "edge scroll with board-scroll-x: {scrolled}");
    win.dispatch_event(WindowEvent::PointerReleased { position: at(x, bottom_y), button: PointerEventButton::Left });
    // Reset board scroll and window for the source-column case.
    app.set_board_scroll_x(0.0);
    win.set_size(slint::LogicalSize::new(1800.0, 800.0));
    refresh_cols();
    assert_eq!(cols.borrow().len(), 7, "all columns back: {:?}", cols.borrow());

    // Same-column / source-column: press in column k, hold its bottom zone until the
    // grabbed card would leave the clipped viewport, then drop — scroll and drop still work.
    let k = 0usize;
    // Return the source column to the top first.
    {
        let (x, top_y) = (centre_x(k), col_top_y(k));
        let ys = card_ys(k);
        let (press_x, press_y) = (centre_x(k), ys[0] + 30.0);
        win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x, press_y) });
        win.dispatch_event(WindowEvent::PointerPressed { position: at(press_x, press_y), button: PointerEventButton::Left });
        win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x + 10.0, press_y) });
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, top_y) });
        tick(200);
        win.dispatch_event(WindowEvent::PointerReleased { position: at(x, top_y), button: PointerEventButton::Left });
    }
    let before = reorders.borrow().len();
    let ys = card_ys(k);
    let (press_x, press_y) = (centre_x(k), ys[0] + 30.0);
    let (x, bottom_y) = (centre_x(k), col_bottom_y(k));
    win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x, press_y) });
    win.dispatch_event(WindowEvent::PointerPressed { position: at(press_x, press_y), button: PointerEventButton::Left });
    assert_eq!(app.get_drag_id(), "", "pressing alone picks nothing up");
    win.dispatch_event(WindowEvent::PointerMoved { position: at(press_x + 10.0, press_y) });
    assert_eq!(app.get_drag_id().to_string(), "C0-00", "source-column pick-up");
    win.dispatch_event(WindowEvent::PointerMoved { position: at(x, bottom_y) });
    // Enough ticks that the grabbed card scrolls out of the visible list.
    let moved = advance(k, 20);
    assert!(moved < -150.0, "source column scrolls while holding its own card: {moved}");
    assert_eq!(app.get_drag_id().to_string(), "C0-00", "grab held after source card leaves view");
    win.dispatch_event(WindowEvent::PointerMoved { position: at(x, bottom_y) });
    win.dispatch_event(WindowEvent::PointerReleased { position: at(x, bottom_y), button: PointerEventButton::Left });
    let drops: Vec<(String, String, String)> = reorders.borrow()[before..].to_vec();
    assert_eq!(drops.len(), 1, "one drop after source-column scroll");
    assert_eq!(drops[0].0, "C0-00");
    assert_eq!(drops[0].2, "OPEN");
}

/// Enter in the title field of the New Backlog Item dialog does what Create does.
fn new_item_enter(app: &AppWindow) {
    let win = app.window();
    app.set_view(0);
    app.set_dialog_is_create(true);
    app.set_edit_title("".into());
    app.set_edit_priority_index(1);
    app.set_edit_status_index(0);
    app.set_edit_type_index(0);
    app.set_dialog_security_blocked(false);
    app.set_dialog_visible(true);

    let confirmed: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = confirmed.clone();
    app.on_new_item_confirmed(move |title, _status, priority, _ty, _ms, _deps, _a, _p, _d, _body| {
        sink.borrow_mut().push((title.to_string(), priority.to_string()));
    });

    // Focus the title field the way a user does: click into it.
    let title_field = i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "LineEdit")
        .find(|e| e.accessible_placeholder_text().as_deref() == Some("Title"))
        .expect("the dialog has a title field");
    let (p, z) = (title_field.absolute_position(), title_field.size());
    let centre = at(p.x + z.width / 2.0, p.y + z.height / 2.0);
    win.dispatch_event(WindowEvent::PointerMoved { position: centre });
    win.dispatch_event(WindowEvent::PointerPressed { position: centre, button: PointerEventButton::Left });
    win.dispatch_event(WindowEvent::PointerReleased { position: centre, button: PointerEventButton::Left });

    let press_enter = || {
        win.dispatch_event(WindowEvent::KeyPressed { text: slint::platform::Key::Return.into() });
        win.dispatch_event(WindowEvent::KeyReleased { text: slint::platform::Key::Return.into() });
    };

    // An empty title: Create is disabled, so Enter does nothing.
    press_enter();
    assert!(confirmed.borrow().is_empty(), "Enter with an empty title: {:?}", confirmed.borrow());
    assert!(app.get_dialog_visible(), "the dialog stays open");

    // A title: Enter confirms once, with the title and the chosen priority.
    app.set_edit_title("Fix the thing".into());
    press_enter();
    assert_eq!(confirmed.borrow().as_slice(), &[("Fix the thing".to_string(), "should".to_string())]);

    // Clicking Create still confirms (the app closes the dialog on success).
    let create = i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "AppButton")
        .find(|e| e.accessible_label().as_deref() == Some("Create"))
        .or_else(|| {
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "AppButton")
                .filter(|e| e.absolute_position().y > p.y)
                .max_by(|a, b| a.absolute_position().x.total_cmp(&b.absolute_position().x))
        })
        .expect("the dialog has a Create button");
    let (cp, cz) = (create.absolute_position(), create.size());
    let c = at(cp.x + cz.width / 2.0, cp.y + cz.height / 2.0);
    win.dispatch_event(WindowEvent::PointerMoved { position: c });
    win.dispatch_event(WindowEvent::PointerPressed { position: c, button: PointerEventButton::Left });
    win.dispatch_event(WindowEvent::PointerReleased { position: c, button: PointerEventButton::Left });
    assert_eq!(confirmed.borrow().len(), 2, "Create click confirms: {:?}", confirmed.borrow());

    app.set_dialog_visible(false);
}

/// What one press-move-release gesture on a card did.
struct Gesture {
    clicks: Vec<String>,
    drops: Vec<String>,
    /// Drag state read after each move, and after the press.
    dragging: Vec<bool>,
    /// The first move that showed any drag visuals (hover column or ghost state).
    highlighted: Vec<bool>,
}

/// Presses at `press`, moves through `path`, releases at the last point
/// (or at `press` when `path` is empty). Records what the window did.
fn gesture(
    app: &AppWindow,
    clicks: &Rc<RefCell<Vec<String>>>,
    drops: &Rc<RefCell<Vec<(String, String)>>>,
    press: (f32, f32),
    path: &[(f32, f32)],
) -> Gesture {
    let win = app.window();
    let (c0, d0) = (clicks.borrow().len(), drops.borrow().len());
    let mut dragging = Vec::new();
    let mut highlighted = Vec::new();
    win.dispatch_event(WindowEvent::PointerMoved { position: at(press.0, press.1) });
    win.dispatch_event(WindowEvent::PointerPressed { position: at(press.0, press.1), button: PointerEventButton::Left });
    dragging.push(app.get_drag_id() != "");
    highlighted.push(app.get_drag_hover_col() != "" || app.get_ms_hover_index() >= 0);
    let mut last = press;
    for p in path {
        win.dispatch_event(WindowEvent::PointerMoved { position: at(p.0, p.1) });
        dragging.push(app.get_drag_id() != "");
        highlighted.push(app.get_drag_hover_col() != "" || app.get_ms_hover_index() >= 0);
        last = *p;
    }
    win.dispatch_event(WindowEvent::PointerReleased { position: at(last.0, last.1), button: PointerEventButton::Left });
    assert_eq!(app.get_drag_id(), "", "nothing is dragged after the release");
    assert_eq!(app.get_press_id(), "", "nothing is pressed after the release");
    Gesture {
        clicks: clicks.borrow()[c0..].to_vec(),
        drops: drops.borrow()[d0..].iter().map(|d| d.0.clone()).collect(),
        dragging,
        highlighted,
    }
}

/// The checks every card has to pass, whichever column it is in.
fn check_card(
    app: &AppWindow,
    clicks: &Rc<RefCell<Vec<String>>>,
    drops: &Rc<RefCell<Vec<(String, String)>>>,
    id: &str,
    card: (f32, f32, f32, f32),
    label: &str,
) {
    let (x, y) = (card.0 + card.2 / 2.0, card.1 + card.3 / 2.0);
    let one = vec![id.to_string()];

    // Press and release without moving: a click, nothing else.
    let g = gesture(app, clicks, drops, (x, y), &[]);
    assert_eq!(g.clicks, one, "{label}: press and release is a click");
    assert!(g.drops.is_empty(), "{label}: a click writes nothing");
    assert_eq!(g.dragging, vec![false], "{label}: pressing alone changes nothing");
    assert_eq!(g.highlighted, vec![false], "{label}: no column highlight on press");

    // Small hand movements (3 px on each axis is 4.24 px in a straight line) stay a click.
    let g = gesture(app, clicks, drops, (x, y), &[(x + 2.0, y), (x + 3.0, y + 3.0), (x - 3.0, y - 3.0)]);
    assert_eq!(g.clicks, one, "{label}: a small movement is a click");
    assert!(g.drops.is_empty(), "{label}: a small movement writes nothing");
    assert!(g.dragging.iter().all(|d| !d), "{label}: a small movement never drags: {:?}", g.dragging);
    assert!(g.highlighted.iter().all(|h| !h), "{label}: a small movement highlights nothing");

    // 4 px on each axis is 5.66 px in a straight line: that starts a drag, so the
    // distance is measured in a straight line and not per axis.
    let g = gesture(app, clicks, drops, (x, y), &[(x + 4.0, y + 4.0)]);
    assert_eq!(g.dragging, vec![false, true], "{label}: a diagonal of 4 px starts a drag");
    assert!(g.clicks.is_empty(), "{label}: a drag is not a click");

    // Exactly the threshold (5 px) starts a drag, just under (4.9 px) does not.
    let g = gesture(app, clicks, drops, (x, y), &[(x + 4.9, y)]);
    assert_eq!((g.dragging.clone(), g.clicks.clone()), (vec![false, false], one.clone()), "{label}: 4.9 px is a click");
    let g = gesture(app, clicks, drops, (x, y), &[(x + 5.0, y)]);
    assert_eq!(g.dragging, vec![false, true], "{label}: 5 px starts a drag");
    assert!(g.clicks.is_empty(), "{label}: 5 px is not a click");

    // Dragged away and back to where the button went down: a drop, never a click.
    let g = gesture(app, clicks, drops, (x, y), &[(x + 30.0, y), (x, y)]);
    assert_eq!(g.dragging, vec![false, true, true], "{label}: the drag goes on after returning");
    assert!(g.clicks.is_empty(), "{label}: returning to the origin does not open the edit dialog");
}

/// Click and drag on the board, in all seven columns, scrolled and not.
fn board_click_vs_drag(app: &AppWindow) {
    let win = app.window();
    app.set_view(0);
    app.set_board_all(true);
    app.set_board_scroll_x(0.0);
    // Preferred open width fits all seven columns (SB-013).
    win.set_size(slint::LogicalSize::new(1800.0, 800.0));
    let statuses = ["OPEN", "READY", "ON-HOLD", "IN_PROGRESS", "AWAITING_OPERATOR", "CANCELED", "DONE"];
    let ids: Vec<String> = (1..=7).map(|i| format!("C-{i}")).collect();
    let tickets: Vec<_> = ids.iter().zip(statuses).map(|(id, st)| board_ticket(id, st, Some("M1"))).collect();
    populate_board(app, &tickets, std::path::Path::new("/nonexistent/milestones.yaml"));

    let clicks: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = clicks.clone();
    app.on_card_clicked(move |id| sink.borrow_mut().push(id.to_string()));
    let drops: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = drops.clone();
    app.on_reorder_ticket(move |id, _after, status| sink.borrow_mut().push((id.to_string(), status.to_string())));
    let weak = app.as_weak();
    let all = tickets.clone();
    app.on_drag_started_rust(move |id| {
        if let Some(t) = all.iter().find(|t| t.frontmatter.id == id.as_str()) {
            weak.unwrap().set_drag_ghost_ticket(to_ticket_data(t));
        }
    });

    let cards_now = |app: &AppWindow| {
        let mut cards: Vec<(f32, f32, f32, f32)> =
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "TicketCard")
                .map(|e| {
                    let (p, z) = (e.absolute_position(), e.size());
                    (p.x, p.y, z.width, z.height)
                })
                .collect();
        cards.sort_by(|a, b| a.0.total_cmp(&b.0));
        cards
    };

    let cards = cards_now(app);
    assert_eq!(cards.len(), 7, "seven cards: {cards:?}");
    for (i, card) in cards.iter().enumerate() {
        assert!(card.0 + card.2 < 1800.0, "card {i} is inside the window: {cards:?}");
        check_card(app, &clicks, &drops, &ids[i], *card, &format!("column {}", statuses[i]));
    }

    // A narrow window with the board scrolled to the right.
    win.set_size(slint::LogicalSize::new(900.0, 800.0));
    win.dispatch_event(WindowEvent::PointerScrolled { position: at(450.0, 300.0), delta_x: -3000.0, delta_y: 0.0 });
    // Cards outside the window are not listed: what is left are the last four
    // columns, IN PROGRESS to DONE, and the first of them is half scrolled out.
    let cards = cards_now(app);
    assert_eq!(cards.len(), 4, "four cards are in the window: {cards:?}");
    assert!(cards[0].0 < 0.0 && cards[3].0 + cards[3].2 <= 900.0, "the board is scrolled to the right: {cards:?}");
    for (k, card) in cards.iter().enumerate() {
        check_card(app, &clicks, &drops, &ids[3 + k], *card, &format!("scrolled, column {}", statuses[3 + k]));
    }
    app.set_board_scroll_x(0.0);
    win.set_size(slint::LogicalSize::new(1800.0, 800.0));
}

/// Click and drag in the milestones view.
fn milestones_click_vs_drag(app: &AppWindow) {
    app.window().set_size(slint::LogicalSize::new(1400.0, 800.0));
    app.set_view(1);
    app.set_milestones(model(vec![column("M1", false, &["A-1", "A-2"]), column("M2", false, &["B-1"])]));
    let clicks: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = clicks.clone();
    app.on_card_clicked(move |id| sink.borrow_mut().push(id.to_string()));
    let drops: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let weak = app.as_weak();
    app.on_drag_started_rust(move |id| weak.unwrap().set_drag_ghost_ticket(ticket(&id)));
    let mut cards: Vec<(f32, f32, f32, f32)> =
        i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "MilestoneCard")
            .map(|e| {
                let (p, z) = (e.absolute_position(), e.size());
                (p.x, p.y, z.width, z.height)
            })
            .collect();
    cards.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    assert_eq!(cards.len(), 3, "three cards: {cards:?}");
    check_card(app, &clicks, &drops, "A-1", cards[0], "milestones view");
}

/// Advance the fake clock by `n` auto-scroll ticks (16ms each).
fn ticks(n: u32) {
    for _ in 0..n {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    }
}

type Rect = (f32, f32, f32, f32);

/// Elements scrolled out of the window can be missing, hence the `Option`.
fn find_rect(app: &AppWindow, id: &str) -> Option<Rect> {
    let e = i_slint_backend_testing::ElementHandle::find_by_element_id(app, id).next()?;
    let (p, z) = (e.absolute_position(), e.size());
    Some((p.x, p.y, z.width, z.height))
}

fn rect_of(app: &AppWindow, id: &str) -> Rect {
    find_rect(app, id).unwrap_or_else(|| panic!("element {id} exists"))
}

/// The first element of a component type, leftmost first.
fn first_of(app: &AppWindow, type_name: &str) -> Rect {
    let mut v: Vec<Rect> = i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, type_name)
        .map(|e| (e.absolute_position(), e.size()))
        .map(|(p, z)| (p.x, p.y, z.width, z.height))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    *v.first().unwrap_or_else(|| panic!("a {type_name} exists"))
}

fn press(app: &AppWindow, x: f32, y: f32) {
    let win = app.window();
    win.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
    win.dispatch_event(WindowEvent::PointerPressed { position: at(x, y), button: PointerEventButton::Left });
    assert_eq!(app.get_drag_id(), "", "pressing alone picks nothing up");
    win.dispatch_event(WindowEvent::PointerMoved { position: at(x + 10.0, y) });
}

fn pointer_to(app: &AppWindow, x: f32, y: f32) {
    app.window().dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
}

fn release(app: &AppWindow, x: f32, y: f32) {
    app.window().dispatch_event(WindowEvent::PointerReleased { position: at(x, y), button: PointerEventButton::Left });
}

/// The board scrolls sideways while a card is dragged near its left or right
/// edge (SB-022).
fn auto_scroll_board(app: &AppWindow) {
    app.window().set_size(slint::LogicalSize::new(1400.0, 800.0));
    app.set_view(0);
    app.set_board_all(true);
    let tickets = vec![
        board_ticket("A-1", "OPEN", Some("M1")),
        board_ticket("A-2", "READY", Some("M1")),
        board_ticket("A-4", "DONE", Some("M1")),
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

    let area = rect_of(app, "AppWindow::board-scroll");
    let (left, right) = (area.0, area.0 + area.2);
    // The seven columns are 220 wide with 10 between; the one scrolled out of the
    // window may be missing, so the other end gives the position.
    let open_x = || match find_rect(app, "AppWindow::col-open") {
        Some(o) => o.0,
        None => rect_of(app, "AppWindow::col-done").0 - 6.0 * 230.0,
    };
    let done_right = || open_x() + 6.0 * 230.0 + 220.0;
    let card_y = |app: &AppWindow| {
        let c = i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "TicketCard")
            .map(|e| (e.absolute_position(), e.size()))
            .min_by(|a, b| a.0.x.total_cmp(&b.0.x))
            .unwrap();
        c.0.y + c.1.height / 2.0
    };
    let y = card_y(app);
    let zone_y = y;
    let start_x = open_x();
    assert!(done_right() > right, "the board overflows: done ends at {}, area ends at {right}", done_right());

    // No drag, no scrolling, even with the pointer in a zone.
    pointer_to(app, right - 10.0, zone_y);
    ticks(20);
    assert_eq!(open_x(), start_x, "no scrolling without a drag");

    // Right edge: scrolls while the pointer is held still, then stops at the end.
    let first = first_of(app, "TicketCard");
    let (px, py) = (first.0 + first.2 / 2.0, first.1 + first.3 / 2.0);
    press(app, px, py);
    assert_eq!(app.get_drag_id(), "A-1");
    pointer_to(app, (left + right) / 2.0, zone_y);
    ticks(20);
    assert_eq!(open_x(), start_x, "no scrolling outside the zones");
    pointer_to(app, right - 10.0, 20.0);
    ticks(20);
    assert_eq!(open_x(), start_x, "no scrolling above the board");
    pointer_to(app, right - 10.0, zone_y);
    ticks(5);
    let after5 = open_x();
    assert!(after5 < start_x, "scrolls right: {start_x} -> {after5}");
    ticks(5);
    let after10 = open_x();
    assert!(after10 < after5, "keeps scrolling with the pointer held still: {after5} -> {after10}");
    // The speed ramps up toward the edge.
    pointer_to(app, right - 40.0, zone_y);
    let slow = open_x();
    ticks(1);
    let slow_step = slow - open_x();
    pointer_to(app, right - 2.0, zone_y);
    let fast = open_x();
    ticks(1);
    let fast_step = fast - open_x();
    assert!(slow_step > 0.0 && fast_step > slow_step, "slow step {slow_step}, fast step {fast_step}");
    ticks(200);
    let end = open_x();
    assert!(end < start_x, "scrolled to the end");
    ticks(20);
    assert_eq!(open_x(), end, "stops at the end of the board");
    assert!((done_right() - (right - 4.0)).abs() < 1.0, "the last column ends at the right edge: {} vs {right}", done_right());
    // Drop without moving the pointer: lands on the column now under it.
    pointer_to(app, right - 10.0, zone_y);
    assert_eq!(app.get_drag_hover_col(), "DONE", "column under the pointer after scrolling");
    release(app, right - 10.0, zone_y);
    assert_eq!(moves.borrow().as_slice(), &[("A-1".to_string(), "DONE".to_string())]);
    ticks(20);
    assert_eq!(open_x(), end, "no scrolling after the drop");

    // Left edge: pick up the card in the last column, scroll back to the start.
    let last = i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "TicketCard")
        .map(|e| (e.absolute_position(), e.size()))
        .max_by(|a, b| a.0.x.total_cmp(&b.0.x))
        .unwrap();
    press(app, last.0.x + last.1.width / 2.0, last.0.y + last.1.height / 2.0);
    assert_eq!(app.get_drag_id(), "A-4");
    pointer_to(app, left + 10.0, zone_y);
    ticks(5);
    let back = open_x();
    assert!(back > end, "scrolls left: {end} -> {back}");
    ticks(200);
    assert!((open_x() - (left + 4.0)).abs() < 1.0, "stops at the start of the board: {}", open_x());
    assert_eq!(app.get_drag_hover_col(), "OPEN");
    release(app, left + 10.0, zone_y);
    assert_eq!(moves.borrow()[1], ("A-4".to_string(), "OPEN".to_string()));

    // Everything fits: nothing scrolls.
    app.window().set_size(slint::LogicalSize::new(2000.0, 800.0));
    let wide = rect_of(app, "AppWindow::board-scroll");
    let wide_right = wide.0 + wide.2;
    let first = first_of(app, "TicketCard");
    press(app, first.0 + first.2 / 2.0, first.1 + first.3 / 2.0);
    let before = open_x();
    pointer_to(app, wide_right - 10.0, zone_y);
    ticks(20);
    pointer_to(app, wide.0 + 10.0, zone_y);
    ticks(20);
    assert_eq!(open_x(), before, "nothing scrolls when all columns fit");
    release(app, wide_right - 10.0, zone_y);
    app.window().set_size(slint::LogicalSize::new(1400.0, 800.0));
}

/// The same in the milestones view.
fn auto_scroll_milestones(app: &AppWindow) {
    app.window().set_size(slint::LogicalSize::new(1400.0, 800.0));
    app.set_view(1);
    let names = ["M1", "M2", "M3", "M4", "M5", "M6"];
    let mut cols: Vec<MilestoneData> = names.iter().map(|n| column(n, false, &[])).collect();
    cols[0] = column("M1", false, &["A-1"]);
    cols[5] = column("M6", false, &["A-9"]);
    app.set_milestones(model(cols));
    let moves: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = moves.clone();
    app.on_move_to_milestone(move |id, to| sink.borrow_mut().push((id.to_string(), to.to_string())));
    let weak = app.as_weak();
    app.on_drag_started_rust(move |id| {
        let mut t = ticket(&id);
        t.milestone = if id == "A-9" { "M6" } else { "M1" }.into();
        weak.unwrap().set_drag_ghost_ticket(t);
    });

    let area = rect_of(app, "AppWindow::ms-scroll");
    let (left, right) = (area.0, area.0 + area.2);
    let columns = || {
        let mut v: Vec<Rect> = i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "MilestoneColumn")
            .map(|e| (e.absolute_position(), e.size()))
            .map(|(p, z)| (p.x, p.y, z.width, z.height))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    };
    let first_x = || columns()[0].0;
    let last_right = || {
        let c = *columns().last().unwrap();
        c.0 + c.2
    };
    let start_x = first_x();
    assert!(last_right() > right, "the milestones overflow: {} vs {right}", last_right());
    let card = first_of(app, "MilestoneCard");
    let zone_y = card.1 + card.3 / 2.0;

    press(app, card.0 + card.2 / 2.0, zone_y);
    assert_eq!(app.get_drag_id(), "A-1");
    pointer_to(app, (left + right) / 2.0, zone_y);
    ticks(20);
    assert_eq!(first_x(), start_x, "no scrolling outside the zones");
    pointer_to(app, right - 10.0, 20.0);
    ticks(20);
    assert_eq!(first_x(), start_x, "no scrolling above the milestones");
    pointer_to(app, right - 10.0, zone_y);
    ticks(5);
    let after5 = first_x();
    assert!(after5 < start_x, "scrolls right: {start_x} -> {after5}");
    ticks(5);
    assert!(first_x() < after5, "keeps scrolling with the pointer held still");
    ticks(300);
    let end = first_x();
    ticks(20);
    assert_eq!(first_x(), end, "stops at the end");
    assert!((last_right() - (right - 4.0)).abs() < 1.0, "the last column ends at the right edge: {} vs {right}", last_right());
    assert_eq!(app.get_ms_hover_index(), 5, "column under the pointer after scrolling");
    release(app, right - 10.0, zone_y);
    assert_eq!(moves.borrow().as_slice(), &[("A-1".to_string(), "M6".to_string())]);
    ticks(20);
    assert_eq!(first_x(), end, "no scrolling after the drop");

    // Left edge, with the card in the last column.
    let cards: Vec<Rect> = i_slint_backend_testing::ElementHandle::find_by_element_type_name(app, "MilestoneCard")
        .map(|e| (e.absolute_position(), e.size()))
        .map(|(p, z)| (p.x, p.y, z.width, z.height))
        .collect();
    let last = cards.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    press(app, last.0 + last.2 / 2.0, last.1 + last.3 / 2.0);
    assert_eq!(app.get_drag_id(), "A-9");
    pointer_to(app, left + 10.0, zone_y);
    ticks(300);
    assert!((first_x() - (left + 4.0)).abs() < 1.0, "stops at the start: {}", first_x());
    assert_eq!(app.get_ms_hover_index(), 0);
    release(app, left + 10.0, zone_y);
    assert_eq!(moves.borrow()[1], ("A-9".to_string(), "M1".to_string()));

    // Everything fits: nothing scrolls.
    app.set_milestones(model(vec![column("M1", false, &["A-1"]), column("M2", false, &[])]));
    let card = first_of(app, "MilestoneCard");
    press(app, card.0 + card.2 / 2.0, zone_y);
    let before = first_x();
    pointer_to(app, right - 10.0, zone_y);
    ticks(20);
    pointer_to(app, left + 10.0, zone_y);
    ticks(20);
    assert_eq!(first_x(), before, "nothing scrolls when all columns fit");
    release(app, left + 10.0, zone_y);
}

/// Broken YAML tickets stay on the board with a flag, and unreadable files show in the banner.
fn board_broken_and_unreadable(app: &AppWindow) {
    use slint::Model;

    app.set_view(0);
    app.set_board_all(true);

    let title = "\"enter\" closes the \"New Backlog Item\" dialog";
    let mut broken = board_ticket("SB-034", "OPEN", Some("M1"));
    broken.frontmatter.title = title.into();
    broken.path = std::path::PathBuf::from("backlog/items/SB-034.md");
    broken.parse_error = Some("did not find expected key at line 3 column 16".into());

    let ok = board_ticket("A-1", "OPEN", Some("M1"));
    populate_board(app, &[ok, broken], std::path::Path::new("/nonexistent/milestones.yaml"));

    let open = app.get_tickets_open();
    assert_eq!(open.row_count(), 2);
    let flagged = (0..open.row_count())
        .map(|i| open.row_data(i).unwrap())
        .find(|t| t.id.as_str() == "SB-034")
        .expect("broken ticket stays in OPEN");
    assert!(flagged.broken);
    assert_eq!(flagged.title.as_str(), title);
    assert_eq!(flagged.file.as_str(), "SB-034.md");
    assert!(flagged.error.contains("line 3 column 16"));

    app.set_unreadable_files(slint::ModelRc::new(slint::VecModel::from(vec![UnreadableData {
        name: "A-004.md".into(),
        error: "no frontmatter".into(),
    }])));
    assert_eq!(app.get_unreadable_files().row_count(), 1);
    let u = app.get_unreadable_files().row_data(0).unwrap();
    assert_eq!(u.name.as_str(), "A-004.md");
    assert_eq!(u.error.as_str(), "no frontmatter");

    app.set_repair_message("SB-034.md cannot be parsed".into());
    app.set_repair_visible(true);
    assert!(app.get_repair_visible());
    app.set_repair_visible(false);
    assert!(!app.get_repair_visible());
}

fn ready_ids(app: &AppWindow) -> Vec<String> {
    use slint::Model;
    let model = app.get_tickets_ready();
    (0..model.row_count()).map(|i| model.row_data(i).unwrap().id.to_string()).collect()
}

/// A change made outside the app reaches the board; an unchanged read repaints
/// nothing; and while a card is pressed or dragged or a dialog is open the reload
/// waits and is applied afterwards (SB-028).
fn board_outside_reload(app: &AppWindow) {
    const TICKET: &str = "---\nid: T-1\ntitle: One\nstatus: READY\ntype: feature\npriority: must\nmilestone: M1\ndependencies: []\n---\nBody\n";
    let ticket = |id: &str, status: &str| TICKET.replace("T-1", id).replace("READY", status);

    app.set_view(0);
    app.set_board_all(true);
    let root = std::env::temp_dir().join(format!("qctrl-ui-outside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let items = root.join("backlog").join("items");
    std::fs::create_dir_all(&items).unwrap();
    let milestones = root.join("backlog").join("milestones.yaml");
    std::fs::write(items.join("T-1.md"), ticket("T-1", "READY")).unwrap();

    let tickets: Arc<Mutex<Vec<Ticket>>> = Arc::new(Mutex::new(Vec::new()));
    reload(app, &items, &tickets, &milestones);
    assert_eq!(ready_ids(app), ["T-1"]);
    let ctx = OutsideReload {
        app: app.as_weak(),
        items_dir: items.clone(),
        milestones_path: milestones.clone(),
        tickets: tickets.clone(),
    };

    // A ticket edited and a ticket added outside the app: one reload shows both.
    std::fs::write(items.join("T-1.md"), ticket("T-1", "IN_PROGRESS")).unwrap();
    std::fs::write(items.join("T-2.md"), ticket("T-2", "READY")).unwrap();
    reload_after_outside_change(ctx.clone());
    assert_eq!(ready_ids(app), ["T-2"]);
    assert_eq!(rows(app.get_tickets_in_progress()), 1);

    // Nothing differs from what is shown: the board is not repainted. A marker
    // model stands in for the board, and it survives.
    app.set_tickets_ready(slint::ModelRc::new(slint::VecModel::from(Vec::<TicketData>::new())));
    reload_after_outside_change(ctx.clone());
    assert!(ready_ids(app).is_empty(), "an unchanged read must not repaint");
    assert!(!DEFERRED.with(|d| d.get()));

    // A ticket removed from items/ disappears.
    std::fs::remove_file(items.join("T-2.md")).unwrap();
    reload_after_outside_change(ctx.clone());
    assert!(ready_ids(app).is_empty());
    assert_eq!(rows(app.get_tickets_in_progress()), 1);
    app.set_tickets_ready(slint::ModelRc::new(slint::VecModel::from(Vec::<TicketData>::new())));
    std::fs::write(items.join("T-2.md"), ticket("T-2", "READY")).unwrap();
    reload_after_outside_change(ctx.clone());
    assert_eq!(ready_ids(app), ["T-2"]);

    // The milestone file: closing M1 outside the app updates the milestones view.
    use slint::Model;
    assert_eq!(app.get_milestones().row_count(), 1);
    assert!(!app.get_milestones().row_data(0).unwrap().closed);
    std::fs::write(&milestones, "milestones:\n  - name: \"M1\"\n    closed: true\n").unwrap();
    reload_after_outside_change(ctx.clone());
    assert!(app.get_milestones().row_data(0).unwrap().closed);

    // While the user is busy the reload waits. It is applied once they are done,
    // however many changes came in the meantime.
    let busy_states: [(&str, Box<dyn Fn(&AppWindow, bool)>); 5] = [
        ("dragging", Box::new(|a, on| a.set_drag_id(if on { "T-2".into() } else { "".into() }))),
        ("pressing a card", Box::new(|a, on| a.set_press_id(if on { "T-2".into() } else { "".into() }))),
        ("dialog open", Box::new(|a, on| a.set_dialog_visible(on))),
        ("repair question open", Box::new(|a, on| a.set_repair_visible(on))),
        ("close-milestone question open", Box::new(|a, on| a.set_confirm_close_visible(on))),
    ];
    for (name, set_busy) in busy_states.iter() {
        std::fs::write(items.join("T-2.md"), ticket("T-2", "READY")).unwrap();
        std::fs::remove_file(items.join("T-3.md")).ok();
        reload_after_outside_change(ctx.clone());
        assert_eq!(ready_ids(app), ["T-2"], "{name}: start from a settled board");

        set_busy(app, true);
        std::fs::write(items.join("T-3.md"), ticket("T-3", "READY")).unwrap();
        reload_after_outside_change(ctx.clone());
        assert_eq!(ready_ids(app), ["T-2"], "{name}: the board is untouched while busy");
        assert!(DEFERRED.with(|d| d.get()), "{name}: the reload is waiting");
        std::fs::write(items.join("T-3.md"), ticket("T-3", "OPEN")).unwrap();
        reload_after_outside_change(ctx.clone());
        ticks(40); // 640 ms: the recheck runs more than once and finds the user still busy
        assert_eq!(ready_ids(app), ["T-2"], "{name}: still waiting");

        set_busy(app, false);
        ticks(20);
        assert_eq!(rows(app.get_tickets_open()), 1, "{name}: applied after the interaction, with the latest files");
        assert!(!DEFERRED.with(|d| d.get()), "{name}: nothing waits any more");
    }

    let _ = std::fs::remove_dir_all(&root);
}
