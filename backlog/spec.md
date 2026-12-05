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
- **Board switch:** the board header has a switch, "Current milestone" or "All tasks". It starts on "Current milestone", which shows only that milestone's tickets (tickets without a milestone are hidden). With no current milestone the board shows all tasks. The choice isn't saved between launches. A new ticket keeps the milestone set in the create dialog (no post-create override from the board switch).
- **Board drops:** a card dropped on the board must land inside a column. A drop in a gap, outside the columns or outside the window changes nothing.

### Filesystem

App watches `backlog/items/` and `backlog/archive/` for changes and hot-reloads. Fall back to manual refresh if this proves problematic.

### UI style

Native backend (CoreGraphics on macOS, GTK on Linux). System title bar, native file dialogs, native fonts. Follows system dark/light mode by default, user-configurable.

### Configuration

User preferences (e.g. theme) stored at `~/.config/scaffold-app/config.toml`. Whenever a preference is written, the app shows a discreet, tasteful notification: "Configuration saved to `~/.config/scaffold-app/config.toml`" — so users stay aware of what's being written to their home directory and can find and clean it up later.

### New ticket creation and editing

"+ New Item" and opening a card share one ticket dialog. The fields are title, status, priority, type, milestone, dependencies, ADR/PRD/doc references (behind a "More" section), and the body. Creating shows the next ID and a Create button; editing shows the existing ID and Save. Create seeds every field from `_template.md` so nothing is written that the person has not seen. The new file is placed at the bottom of the column for the status chosen in the dialog. The create ID is frozen when the dialog opens; if that file already exists at confirm, Create stays open with an error and the proposed ID is refreshed. Creating or saving with `type: security` warns and blocks submit until `backlog/private/{ID}.md` exists. On create with `type: security`, the tracked stub always gets the neutral title `Confidential security ticket` and the fixed stub body from `backlog/README.md` (dialog title/body are not written into `items/`). A dependency ID that is not an existing ticket shows a warning but does not block submit. An empty title disables Create/Save; a failed write keeps the dialog open with its content and shows the error.

### Frontmatter writing (titles and fields)

Dialogs never write typed text straight into a file. One function (`yaml_scalar`) turns a value into the text after `key: `. It writes the value plain only when reading that line back with `serde_yaml` yields exactly the same text (as a string). Otherwise it wraps the value in single quotes and doubles every single quote inside. Line breaks become spaces (a title is one line). List fields (`dependencies`, `references.adrs` / `prds` / `docs`) go through the same value-writing path: a list is rewritten only when its decoded items change, and the file's flow (`[a, b]`) or block (`- item`) style is kept for non-empty lists. Clearing a list writes flow `[]` even when the file used block style, so the value stays a YAML sequence. A missing nested reference key is left missing when the dialog value is empty; it is inserted only when set non-empty. Create and edit paths, and every field they write (`title`, `status`, `priority`, `type`, `milestone`, and those lists), go through this. So a title such as `"enter" closes the "New Backlog Item" dialog` is stored as `title: '"enter" closes the "New Backlog Item" dialog'` and shows on the board exactly as typed. A value that needs no quoting stays plain; editing a ticket without changing a field leaves that field's line unchanged, byte for byte. A missing frontmatter key is added when the dialog sets a value for it.

### Frontmatter splitting

The open and close `---` markers are whole delimiter lines only (`---` with optional trailing newline/CRLF). A `---` sequence inside a title or body does not end the frontmatter.

### Next ticket ID

`next_ticket_id` takes the highest number from either a ticket's `id` field or its file name (`SB-034.md`) in `backlog/items/`, `backlog/archive/`, and `backlog/private/`. A file that cannot be parsed still keeps its number taken, so Create never proposes an ID that already exists as a file.

### Broken and unreadable ticket files

No `.md` file in `backlog/items/` is skipped silently. Each problem file is reported once per load (not once per internal read).

- **Broken YAML, but `id` and `status` readable:** a fallback reader takes those lines (and `title`, `priority`, other simple fields, and list fields when they can be read) as plain text. The title is everything after `title:`, trimmed, so a leading quotation mark displays as written. The card stays in its status column with a red border and a "! Broken YAML" mark. Opening it shows the file name and the parse error, and notes that saving will offer a repair first.
- **Unreadable (`id` or `status` missing, no frontmatter, or the file cannot be read):** the file is not a board card. A banner above the board lists each such file by name with its error.

### Title-line repair

Editing or moving a flagged (broken) card first offers to repair its title line. Confirming rewrites only that line through `yaml_scalar` (using the raw text after `title:`), leaving every other byte of the file untouched, then retries the pending action. Declining changes nothing. The app never writes into a broken file without that step. Repair is limited to the title line; other parse errors are out of scope.

---

## Open Questions

_None currently open._
