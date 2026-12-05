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
    app.window().set_size(slint::LogicalSize::new(1400.0, 800.0));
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

    // (label, release x, release y, expected column under the cursor, expected move)
    let drops: [(&str, f32, f32, i32, bool); 9] = [
        ("own column", 120.0, 375.0, 0, false),
        ("another open milestone", 430.0, 375.0, 1, true),
        ("top of another open milestone", 430.0, 120.0, 1, true),
        ("closed milestone", 740.0, 375.0, 2, false),
        ("gap between columns", 325.0, 375.0, -1, false),
        ("past the last column", 1100.0, 375.0, -1, false),
        ("left of the first column", 10.0, 375.0, -1, false),
        ("header area", 430.0, 30.0, -1, false),
        ("below the milestones area", 430.0, 799.0, -1, false),
    ];
    for (label, x, y, column_index, moved) in drops {
        let before = moves.borrow().len();
        win.dispatch_event(WindowEvent::PointerMoved { position: at(120.0, 375.0) });
        win.dispatch_event(WindowEvent::PointerPressed { position: at(120.0, 375.0), button: PointerEventButton::Left });
        win.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
        assert_eq!(app.get_ms_hover_index(), column_index, "{label}: column under the cursor");
        win.dispatch_event(WindowEvent::PointerReleased { position: at(x, y), button: PointerEventButton::Left });
        assert_eq!(moves.borrow().len() > before, moved, "{label}: move requested");
    }
    assert_eq!(moves.borrow().as_slice(), &[("A-4".to_string(), "M2".to_string()), ("A-4".to_string(), "M2".to_string())]);
}
