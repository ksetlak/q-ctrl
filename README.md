# Q-CTRL

A Kanban board front end for the backlog in [Scaffold](https://github.com/ksetlak/scaffold)-based projects.

Q-CTRL reads your backlog directly from Markdown files on disk, lets you drag cards between status columns and reorder them within a column, and writes changes back immediately — no server, no database, no sync.

![Q-CTRL screenshot placeholder](docs/screenshot.png)

---

## What it does

- Reads all tickets from `backlog/items/*.md` at launch, and shows changes made outside the app (by an agent, a script, or an editor) within about 2 seconds, without a restart. The same goes for `backlog/milestones.yaml`. A refresh that arrives while you drag a card or have a dialog open waits until you are done
- Displays them on a 7-column Kanban board: **OPEN → READY → ON-HOLD → IN PROGRESS → AWAITING OPERATOR → CANCELED → DONE**
- Drag cards between columns to change status, or pick a status in the shared ticket dialog
- Drag cards within a column to reorder them
- While dragging, hold the cursor near the top or bottom of a column to scroll its list (mouse-wheel scrolling during a drag is not supported)
- Click any card, or **+ New Item**, to open the same ticket dialog (title, status, priority, type, milestone, dependencies, ADR/PRD/doc references, body)
- Create new tickets from that dialog; they land at the bottom of the status column chosen there
- A **Milestones** view groups tickets by milestone, moves them between milestones by dragging, and closes a milestone when nothing in it is left to do. The board header shows the progress of the current milestone
- All changes write back to the Markdown files immediately — your AI agent sees them on next run

## Who it's for

Q-CTRL is an optional companion to [Scaffold](https://github.com/ksetlak/scaffold), an AI-assisted project template. If you're managing a Scaffold project backlog in plain Markdown and want a visual board on top of it, Q-CTRL is that board.

It does not replace your AI tool or your text editor. It's a thin visual layer over the same files your agent reads and writes.

---

## Installation

Download the latest binary for your platform from the [Releases](../../releases) page:

| Platform | File |
|----------|------|
| macOS (Apple Silicon) | `qctrl-macos-aarch64` |
| Linux (x86_64) | `qctrl-linux-x86_64` |
| Windows (x86_64) | `qctrl.exe` (not published yet) |

Rename the file to `qctrl`, make it executable, and put it in a folder on your PATH, such as `~/.local/bin` or `/usr/local/bin`:

```bash
# macOS (Apple Silicon)
chmod +x qctrl-macos-aarch64
xattr -d com.apple.quarantine qctrl-macos-aarch64
mv qctrl-macos-aarch64 ~/.local/bin/qctrl

# Linux (x86_64)
chmod +x qctrl-linux-x86_64
mv qctrl-linux-x86_64 ~/.local/bin/qctrl
```

On Windows, the file is already named `qctrl.exe`. Put it in a folder on your PATH.

> **macOS note:** The binary is unsigned, so Gatekeeper blocks a file downloaded in a browser with "Apple could not verify…" and offers only Done or Move to Bin. Right-click → Open and System Settings → Privacy & Security → Open Anyway don't get past this on current macOS (tested on macOS 26), because the file is a bare binary and not an app. Run the `xattr` line above once to remove the download flag. It prints an error if the flag isn't there, which is harmless. A file fetched with `curl` doesn't have the flag.

## Usage

Go to the root of your Scaffold project and run it:

```bash
cd my-project
qctrl
```

Q-CTRL uses the folder you start it from as the project root, if that folder has `backlog/items/`. A subfolder of a project doesn't count. Started anywhere else (for example by double-clicking the binary), it opens a folder dialog before any window appears, and uses the folder you choose.

- If the chosen folder has no `backlog/items/`, a small window says so and offers **Choose another folder** or **Quit**.
- If you cancel the dialog, or it can't be shown, Q-CTRL prints `qctrl: no folder chosen, exiting.` and exits with status 0.
- **macOS, started from Finder:** when you double-click the binary in Finder, the folder dialog opens without focus. Click its title bar once and it works. Starting Q-CTRL from Terminal doesn't have this ([ADR-0004](docs/adrs/0004-folder-picker-and-supported-platforms.md)).

Paths always resolve against the project root, never against where the binary sits. A copy of the binary at the project root also works. See [ADR-0004](docs/adrs/0004-folder-picker-and-supported-platforms.md) for the reasoning.

### Milestones

The **Milestones** button in the header switches from the board to a view with one column per milestone, in order from left to right. A milestone is the value of a ticket's `milestone` field.

- Each column shows its progress and two lists: **Not done** (every status except DONE and CANCELED) and **Done**. Canceled tickets are not shown or counted.
- Drag a not-done card to another milestone to change its `milestone` line. Done cards can't be dragged, and nothing can be dropped on a closed milestone or on the "No milestone" column.
- **Close milestone** is available when nothing in the milestone is left to do, and asks for confirmation. **Reopen** brings a closed milestone back at once.
- The board header shows the **current milestone**, the first one in order that isn't closed, with its progress. Click it to open the Milestones view.
- The board has a switch, **Current milestone** or **All tasks**. It starts on "Current milestone", which shows only that milestone's tickets and hides tickets without a milestone. If there is no current milestone, the board shows everything. A new ticket keeps the milestone set in the create dialog (no post-create override from the board switch). The switch isn't remembered between launches.
- On the board, a card must be dropped inside a column. Dropping it in a gap, or outside the columns or the window, does nothing.

The order of the milestones and which ones are closed are stored in `backlog/milestones.yaml`, a list of names in order, each with an optional `closed: true`:

```yaml
milestones:
  - name: "v0.1"
    closed: true
  - name: "v1.0"
```

Edit it by hand to reorder the milestones. A milestone that tickets use but the file doesn't list comes after the listed ones, in natural order (`M2` before `M10`). Without the file, no milestone is closed. Q-CTRL creates the file the first time you close or reopen a milestone. If the file is broken, Q-CTRL ignores it, and when you close or reopen a milestone it first saves the broken file as `milestones_backup.yaml` (or `milestones_backup_1.yaml`, `_2`, and so on) before writing a new one. See [ADR-0005](docs/adrs/0005-milestone-order-and-state.md).

### Supported platforms

- **Linux:** GNOME, KDE Plasma, and desktops built on them, on glibc 2.35 or newer, with `fontconfig` installed. Only GNOME has been run so far. KDE is expected to work.
- **macOS:** the versions each release is tested on. If you start Q-CTRL by double-clicking the binary in Finder, the folder dialog opens without focus: click its title bar once and it works. Starting from Terminal doesn't have this. See [ADR-0004](docs/adrs/0004-folder-picker-and-supported-platforms.md).
- **Everything else** (minimal window managers, containers, very old distributions) is best-effort, with no tests or workarounds.

---

## Building from source

Requires [Rust](https://rustup.rs) and [just](https://github.com/casey/just).

```bash
git clone https://github.com/ksetlak/q-ctrl
cd q-ctrl
just build       # debug build → copies binary to repo root as qctrl-app
just release     # release build → same
just run         # build + launch immediately
```

The compiled binary lands at the repo root as `qctrl-app`. The `-app` suffix keeps it apart from the `qctrl/` source folder, and it only applies here.

On Windows, run `just` from Git Bash. Local builds land as `qctrl-app.exe`. This has not been tested on Windows yet. To use your build with another Scaffold project, copy it to a folder on your PATH as `qctrl`, then run `qctrl` from that project's root.

### Releasing

Releases are built by GitHub Actions when a `v*` tag is pushed, and the release notes are written by hand from [docs/release-notes/next.md](docs/release-notes/next.md). See [docs/releasing.md](docs/releasing.md) for the steps.

---

## Backlog format

Q-CTRL reads standard Scaffold Markdown tickets. Each file in `backlog/items/` must have YAML frontmatter with at least these fields:

```markdown
---
id: MY-001
title: Short imperative title
status: OPEN
priority: must
type: feature
order: 1.0
---

Body text here.
```

Valid `status` values: `OPEN`, `READY`, `ON-HOLD`, `IN_PROGRESS`, `AWAITING_OPERATOR`, `CANCELED`, `DONE`.

Valid `priority` values: `must`, `should`, `could`.

When Q-CTRL writes a title or other scalar field, it quotes the value in YAML when plain text would not round-trip. List fields (`dependencies`, references) keep the file's flow or block style when non-empty, and clearing a list writes `[]`. Cards whose frontmatter is invalid YAML stay on the board with a warning when `id` and `status` can still be read; editing or moving them offers to repair the title line first. Files that cannot be shown as tickets appear in a banner above the board. Details: [backlog/spec.md](backlog/spec.md).

See [Scaffold's backlog schema](https://github.com/ksetlak/scaffold/blob/main/backlog/README.md) for the full spec.

---

## Project status

Early-stage and actively developed. The core board, drag-and-drop, and ticket editing all work. Known rough edges are tracked in the [backlog](backlog/items/).

---

## License

MIT — see [LICENSE](LICENSE).  
Copyright (c) 2026 Krzysztof Setlak.
