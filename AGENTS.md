# Agent Guide

This is the canonical agent instruction file for this repository. All AI tools should read this file. If your tool uses a different entry point, point it here. See `SETUP.md` for how.

## Repository orientation

- `AGENTS.md` — this file; rules and working guidance for AI agents
- `README.md` — project overview, repository layout, developer setup
- `backlog/README.md` — backlog schema, statuses, agent workflow
- `backlog/items/` — one file per open backlog item; `backlog/archive/` for ones closed and archived
- `docs/adrs/` — Architecture Decision Records (index: `docs/adrs/README.md`)
- `docs/prds/` — Product Requirements Documents (index: `docs/prds/README.md`)
- `.agents/` — role-specific agent definitions, skills, and execution modes (index: `.agents/README.md`)
- `.copier-answers.yml` — project properties chosen at creation (ticket ID prefix and number width). Managed by Copier; never edit by hand
- `scaffold.yaml` — Scaffold settings that can change during the project (subagent support)

When exploring a documentation subfolder, read its `README.md` as an index before opening individual files.

## Working style

- Make small, reviewable changes. Avoid broad refactors unless they directly unblock the current task.
- When requirements are unclear, stop and ask the operator. Do not make assumptions on product or architecture decisions.
- Record all significant product and architecture decisions as PRDs or ADRs in `docs/`.
- Update `README.md` and relevant docs when adding commands, services, environment variables, or changing project structure.

## Backlog delivery

Use the `pickup` skill (`.agents/skills/pickup/`) to work on backlog items. See `backlog/README.md` for the full workflow, ticket schema, and status rules.

## Configuration

Scaffold's configuration lives in two files. Read them when a task depends on them. Neither is project documentation.

- `.copier-answers.yml` holds the ticket ID prefix (`project_key`) and number width (`ticket_id_digits`). Never edit it by hand. Copier manages it.
- `scaffold.yaml` holds settings the operator may change at any time, such as whether subagents are available.

## Dependency checks

Before adding any new dependency, verify it is appropriate for this project's constraints and document the decision if it represents an architectural shift.

## Key project rules

- **Language**: Rust. All application code is Rust. No exceptions.
- **UI framework**: Slint. All UI is defined in `.slint` files. No alternative UI frameworks.
- **App source lives in `qctrl/`** (standard Cargo workspace at the repo root). The compiled binary lands at the repo root as `qctrl-app` (`qctrl-app.exe` on Windows), for both debug and release builds. Only the binaries published on GitHub Releases are named `qctrl-macos-aarch64`, `qctrl-linux-x86_64`, and `qctrl.exe`.
- **Binary is never committed**. It is built locally via `just build` / `just release`, or downloaded from GitHub Releases.
- **Project root**: the folder the app is started from (the working directory), as in `git`, if it has `backlog/items/`. Otherwise it is the folder the user picks in the dialog shown before any window opens. All file paths (`backlog/items/`, `backlog/archive/`, etc.) are resolved relative to it, never relative to the binary's location. See ADR-0002 and ADR-0004.
- **No database**. All state is read from and written to Markdown files with YAML frontmatter in `backlog/items/` and `backlog/archive/`. Do not introduce SQLite or any other storage layer without an ADR.
- **User config** goes to `~/.config/qctrl/config.toml`. Never write config into the repo directory.
- Before adding any dependency, check that it compiles on both macOS and Linux. Prefer crates with no system library dependencies unless unavoidable. The Linux requirements are listed in ADR-0004, and the Linux release build checks them.
