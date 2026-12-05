# Scaffold App — Spec

Rust + Slint. Single binary. macOS + Linux primary.

---

## Specification

### Distribution

- Source code lives in `backlog/app/` within the Scaffold repo. Binary not committed.
- Releases published on GitHub.
- Users run the binary from within their project's `backlog/` folder. The app assumes the repo root is one level up (`../`).
- `backlog/app/` establishes a pattern: other mini-apps can live as siblings in `backlog/` in the future.

### Name

`backlog`. Binary invoked as `./backlog` from the `backlog/` folder.

### Scope

- Backlog only, for the foreseeable future.
- Full Kanban board: view, reorder (drag within column), move between columns (status change), edit ticket fields (priority, description, acceptance criteria, notes), create new tickets.
- No agent integration in this version.
- Single user, single project per instance.

### Kanban columns

All statuses rendered as columns on the main board:

`OPEN` · `READY` · `ON-HOLD` · `IN_PROGRESS` · `AWAITING_OPERATOR` · `CANCELED` · `DONE`

- Drag between columns changes `status` in the frontmatter. No rule enforcement — operator is trusted.
- The `DONE` drop zone is split into two surfaces: one sets `status: DONE`, the other sets `status: CANCELED`.
- Column visibility will be configurable in a future version.

### Archive view

Items in `backlog/archive/` shown in a separate view, not part of the main Kanban board.

### Ordering

`order` field (float) in frontmatter. Drag-and-drop within a column writes a new value using midpoint insertion. Rebalance when float precision runs out.

### Milestones

A ticket's `milestone` field names its milestone. A second view, Milestones, shows one column per milestone in a fixed order, and the board header shows the progress of the current milestone. Decision: [ADR-0005](../docs/adrs/0005-milestone-order-and-state.md).

- **Order and state** live in `backlog/milestones.yaml`: a list of names in order, each with an optional `closed: true`. A milestone that tickets use but the file doesn't list follows the listed ones in natural order. A missing or unparseable file means nothing is closed. When something is closed or reopened and the file on disk is unparseable, it is first moved to `milestones_backup.yaml` (or `_1`, `_2`, and so on) so nothing is lost.
- **Done** is status `DONE`. **Canceled** tickets are left out of the view. **Not done** is every other status.
- **Move:** only a not-done ticket can be dragged to another milestone, and only to one that isn't closed. The move rewrites the ticket's `milestone` line and nothing else. The "No milestone" column (tickets with no milestone) accepts no drops.
- **Close:** allowed when no ticket in the milestone is not done (after confirmation). **Reopen** needs no confirmation. Closing and reopening change only `milestones.yaml`.
- **Current milestone:** the first milestone in order that isn't closed. Its progress is the number of done tickets out of done plus not done.
- **Board switch:** the board header has a switch, "Current milestone" or "All tasks". It starts on "Current milestone", which shows only that milestone's tickets (tickets without a milestone are hidden). With no current milestone the board shows all tasks. The choice isn't saved between launches. A ticket created on the board in "Current milestone" mode gets the current milestone.
- **Board drops:** a card dropped on the board must land inside a column. A drop in a gap, outside the columns or outside the window changes nothing.

### Filesystem

App watches `backlog/items/` and `backlog/archive/` for changes and hot-reloads. Fall back to manual refresh if this proves problematic.

### UI style

Native backend (CoreGraphics on macOS, GTK on Linux). System title bar, native file dialogs, native fonts. Follows system dark/light mode by default, user-configurable.

### Configuration

User preferences (e.g. theme) stored at `~/.config/scaffold-app/config.toml`. Whenever a preference is written, the app shows a discreet, tasteful notification: "Configuration saved to `~/.config/scaffold-app/config.toml`" — so users stay aware of what's being written to their home directory and can find and clean it up later.

### New ticket creation

App creates new tickets by copying `_template.md`, assigning the next available ID, and opening the edit view.

---

## Open Questions

_None currently open._
