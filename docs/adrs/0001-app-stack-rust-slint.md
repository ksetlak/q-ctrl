# ADR-0001: App stack — Rust + Slint

**Status**: ACCEPTED  
**Date**: 2026-07-31  
**Deciders**: Krzysiek Setlak (@ksetlak)

---

## Context

The Scaffold framework needs a native GUI application to manage backlog items visually — a Kanban board that reads and writes Markdown files with YAML frontmatter. The app must:

- Run on macOS and Linux (primary targets).
- Ship as a single binary that needs nothing installed beyond what a mainstream desktop already has. ADR-0004 states the supported range.
- Be entirely AI-written, since the operator has no prior Rust or GUI experience.
- Parse and write Markdown frontmatter as its data layer.
- Feel native on both platforms (system title bar, file dialogs, dark/light mode).

The choice of language and UI framework is the foundational decision that all other implementation decisions follow from.

## Decision

**Rust** as the implementation language, **Slint** as the UI framework, using Slint's default winit backend.

## Alternatives Considered

| Alternative | Pros | Cons | Why Rejected |
|-------------|------|------|--------------|
| **Rust + Slint (chosen)** | Single binary, no runtime; cross-platform; Slint's own renderer; strong frontmatter crates (`gray_matter`); large AI training corpus for Rust | New language and framework for the operator; Slint's Rust API is less documented than its C++ API | *Selected* |
| **Rust + egui** | Immediate-mode, simple mental model, very well AI-trained | Software renderer by default — does not feel native; less polished on macOS | Rejected — native feel is a stated requirement |
| **Go + Fyne** | Single binary, cross-platform, simpler than Rust | Smaller AI training corpus for Fyne; less control over native rendering; GC pauses | Rejected — Rust has stronger crate ecosystem for this use case |
| **Python + PyQt / Tkinter** | Fast to prototype, large AI corpus | Not a single binary without heavy bundling (PyInstaller etc.); dependency management fragile | Rejected — single binary is a hard requirement |
| **Electron / Tauri** | Web frontend skills transfer; rich UI ecosystem | Electron: ships a browser (heavy); Tauri: Rust backend but WebView frontend — loses native feel and adds complexity | Rejected — overkill, not native |
| **Swift + SwiftUI** | Best native macOS experience | macOS only; no Linux path | Rejected — Linux is a primary target |

## Consequences

### Positive

- Single binary: user downloads one file, runs it. No `npm install`, no Python venv, and nothing to install on a supported desktop (the Linux binary needs `fontconfig` and glibc 2.35 or newer, which GNOME and KDE desktops have; see ADR-0004).
- Rust's ownership model and type system mean the AI is forced to be explicit about state — harder to write subtle data-corruption bugs against Markdown files.
- Slint runs on its winit backend on both platforms (`Cargo.lock` has no GTK or Qt crates). Slint draws its own widgets, so rendering is not delegated to the OS, and native file dialogs are not included. Whether that still satisfies the "feel native" requirement is not reassessed here; see SB-024 and SB-029.
- `gray_matter` and `serde_yaml` crates handle frontmatter parsing; well-maintained and cross-platform.
- `notify` crate provides filesystem watching on both platforms with a unified API.

### Negative

- Rust compile times are slow — iterating on UI layout is slower than a web stack.
- Slint's AI training corpus is smaller than React or Qt; the AI may need to reference Slint docs more frequently.
- No operator ability to debug or fix Rust compilation errors without AI assistance — the app is entirely AI-dependent for maintenance.

### Mitigations

- Keep the codebase as small and modular as possible. Fewer lines = fewer things to break.
- Pin dependency versions explicitly in `Cargo.lock` (committed) to avoid surprise breakage.
- If Slint proves limiting, `egui` is a viable fallback for a non-native-feel version; the data layer (frontmatter parsing) would be unchanged.

## Open Questions

- None. Decision is final.

## Related Decisions

- ADR-0002: Distribution — standalone binary. It took the number first reserved here for a frontmatter parsing ADR, which was never written.
- ADR-0003: Filesystem watching strategy (DRAFT).
- ADR-0004: Folder picker and supported platforms (DRAFT). It replaces the "no runtime dependencies" wording with a supported range.

---

## Changelog

| Date | Author | Change | Version |
|------|--------|--------|---------|
| 2026-07-31 | Krzysiek | Initial — ACCEPTED | 1.0 |
| 2026-11-27 | Krzysiek | Updated Related Decisions: ADR-0002 is now the distribution ADR, and ADR-0003 is a draft. The decision itself is unchanged. | 1.1 |
| 2026-11-27 | Krzysiek | Corrected the Slint backend claim: it is winit, not GTK or CoreGraphics, and Slint draws its own widgets. The decision to use Rust and Slint is unchanged. | 1.2 |
| 2026-12-04 | Krzysiek | Replaced "no runtime dependencies" with wording that matches the measured Linux binary (needs `fontconfig` and glibc 2.35 or newer) and pointed to ADR-0004 for the supported range. The decision is unchanged. | 1.3 |
