# Q-CTRL

A Kanban board front end for the backlog in [Scaffold](https://github.com/ksetlak/scaffold)-based projects.

Q-CTRL reads your backlog directly from Markdown files on disk, lets you drag cards between status columns and reorder them within a column, and writes changes back immediately — no server, no database, no sync.

![Q-CTRL screenshot placeholder](docs/screenshot.png)

---

## What it does

- Reads all tickets from `backlog/items/*.md` at launch
- Displays them on a 7-column Kanban board: **OPEN → READY → ON-HOLD → IN PROGRESS → AWAITING OPERATOR → CANCELED → DONE**
- Drag cards between columns to change status
- Drag cards within a column to reorder them
- Click any card to view and edit its fields (title, priority, type, milestone, body)
- Create new tickets directly from the board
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

See [Scaffold's backlog schema](https://github.com/ksetlak/scaffold/blob/main/backlog/README.md) for the full spec.

---

## Project status

Early-stage and actively developed. The core board, drag-and-drop, and ticket editing all work. Known rough edges are tracked in the [backlog](backlog/items/).

---

## License

MIT — see [LICENSE](LICENSE).  
Copyright (c) 2026 Krzysztof Setlak.
