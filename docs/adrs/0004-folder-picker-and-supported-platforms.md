# ADR-0004: Folder picker and supported platforms

**Status**: ACCEPTED  
**Date**: 2026-12-04  
**Deciders**: Krzysiek Setlak (@ksetlak)

---

## Context

When Q-CTRL is started outside a Scaffold project (for example by double-clicking it, or from a terminal in the wrong folder), it prints a message and exits. SB-024 replaces that with a folder picker shown before any window opens. SB-030 tracked the decision on how the picker works on Linux, and its checks have now been run.

The question forced a second one into the open: what does "no runtime dependencies" in ADR-0001 actually promise? Taken literally, it means "works on any Linux system", which nobody needs. Q-CTRL's users are people building software with AI on mainstream desktops. This ADR states the real support range, so the earlier wording stops overpromising.

### What the checks verified

| Fact | How it was checked |
|------|--------------------|
| The shipped Linux binary needs `libfontconfig.so.1`, `libgcc_s`, `libm`, `libc`, and glibc 2.35 or newer. It lists no X11, Wayland, xkbcommon, or D-Bus library. | `readelf` and `ldd` on the v0.1.0 Linux binary, run on a Linux machine (2026-12-02) |
| On GNOME with Wayland, the portal dialog opens in front, returns the chosen folder, returns nothing on cancel, and doesn't hang. | A small test program using `rfd` 0.18.0, run on a Linux machine (2026-12-02) |
| With the session bus unreachable, `rfd` logs the failure and falls back to `zenity`. With no `zenity` either, it returns nothing in about 2 ms, with no dialog and no hang. A failure looks the same as a cancel. | The same test program with a bad bus address, with and without `zenity` (2026-12-04) |
| On macOS, a bare binary started from Terminal shows the dialog in front, before any event loop exists. Pick and cancel both work. | The same test program on macOS (2026-12-01) |
| `rfd` adds no new required library on Linux, and the Linux CI build needs no new system package. | A manual run of the Release workflow on a throwaway branch with `rfd` linked, on ubuntu-22.04 with the existing package list. Tests and build passed, and the binary needs the same five libraries as v0.1.0. None mentions D-Bus, Wayland, xkb, X11, or GTK. The highest glibc symbol is 2.35 (2026-12-05) |

### Not verified

- KDE Plasma, other desktops, and X11 sessions. The portal is part of both GNOME and KDE, and the source applies the same fallback elsewhere, but only GNOME on Wayland has run.
- A machine where `libdbus` itself is missing.
- Which Linux releases ship glibc older than 2.35. This is from memory and has not been checked.

## Decision

**Show the folder picker through `rfd`, using its XDG desktop portal backend and not its GTK3 backend, and support GNOME, KDE Plasma, and desktops built on them.**

1. **The board never depends on the picker.** Started inside a project, Q-CTRL shows the board and the picker code is not involved. The picker runs only when there is no project in the starting folder, and always before any window opens.
2. **Linux fallback chain.** Portal dialog, then `zenity` if the portal is unreachable, then nothing. When nothing is chosen, whether by cancel or by failure, Q-CTRL exits with status 0 and prints one informational line on stderr. `rfd` can't tell the two cases apart, so neither can Q-CTRL.
3. **macOS** uses the native dialog through the same crate. No `.app` wrapper is added (ADR-0002 stands).
4. **A folder that isn't a project** gets a message view inside the app (a Slint view), and quitting from it exits cleanly. "Choose another folder" opens the native dialog again after that view's event loop has ended. If a manual check on macOS or Linux shows that second dialog or the board window misbehaving, the view is replaced by a native two-button message box from `rfd` (same buttons, same exit codes). That fallback is approved in advance and is built only if the check fails.
5. **Supported range.** The first two lines are what the release notes and README state:
   - **Linux:** GNOME, KDE Plasma, and desktops built on them, on glibc 2.35 or newer, with `fontconfig` installed. Fontconfig is part of every GNOME and KDE desktop. Only GNOME was run. KDE is expected to work and has not been run, which the operator accepted for v0.2.
   - **macOS:** the versions the release is tested on.
   - **Everything else** (minimal window managers, containers, very old distributions) is best-effort. It gets no tests, no workarounds, and no fallback folder browser inside the app. If Q-CTRL can't start there, the terminal message is the only support.
6. **Wording correction.** "No runtime dependencies" in ADR-0001 and "no system libraries beyond what the OS ships" in ADR-0003 are replaced by the supported range above. The product doesn't change, only what the ADRs promise.
7. **A CI guard keeps the Linux requirements honest.** The Linux release build fails if the binary's list of needed libraries differs from the five verified here (`fontconfig`, `libgcc_s`, `libm`, `libc`, and the loader), or if its highest glibc symbol is above 2.35. A red build means a change added a requirement. Someone then decides on purpose, as the dependency rule in `AGENTS.md` asks, and updates the list in the same change. The guard is built as part of the picker slice (SB-024, slice 3), since that is where the list last changed.

The exact `rfd` feature list is set in the implementation (SB-024, slice 3) and recorded there. The rule is fixed here: the `gtk3` feature stays off.

## Alternatives Considered

| Alternative | Pros | Cons | Why Rejected |
|-------------|------|------|--------------|
| **`rfd` with the XDG portal backend (chosen)** | Native dialog on macOS and on GNOME and KDE; no GTK libraries; failure and cancel both return quickly; tested on GNOME | A failure looks like a cancel; KDE and X11 untested; adds the `rfd` crate | *Selected* |
| **`rfd` with the GTK3 backend** | Works without a portal service | Would add GTK3 to the build and, as the architect read the `rfd` source, probably to the libraries needed at start. A machine without GTK3 might then fail to launch at all, which breaks the rule that the board never depends on the picker. Not built or measured | Rejected: puts the start-up path at risk to cover an edge case outside the supported range |
| **A folder browser drawn in Slint** | No new crate; identical everywhere | Not a native dialog (SB-024 asks for one); real UI work to build and maintain | Rejected: you decided it isn't needed as a safety net, because users launching from a terminal can read the message |
| **Shelling out to `zenity` or `kdialog`** | No crate | Works only where one is installed; no macOS equivalent | Rejected as the main route. `zenity` stays as the fallback inside `rfd` |
| **No picker (today's behaviour)** | No new code | Double-clicking the binary outside a project shows nothing useful | Rejected: it's the problem SB-024 exists to solve |

## Consequences

### Positive

- Double-clicking or launching Q-CTRL from anywhere offers a native dialog on macOS, GNOME, and KDE.
- The start-up path gains no new required Linux library. The picker's libraries load only when it runs.
- The ADRs now match what the Linux binary needs, as measured.

### Negative

- Linux releases older than glibc 2.35 can't run the shipped binary.
- On Linux a failed dialog and a cancel look the same, so a broken environment produces a quiet exit with one terminal line.
- KDE and X11 rest on the source reading until someone runs them.
- One new crate with its dependencies (check 1 found 3 new lock entries; the Linux count isn't measured).
- On macOS, when Q-CTRL is started by double-clicking the binary in Finder, the folder dialog opens without focus. Clicks on folders are ignored until its title bar is clicked once. Started from Terminal, it takes clicks straight away. Two fixes were tried and only the Terminal case was fixed. Accepted as a known limit; a real fix is tracked in SB-038.

### Mitigations

- The README and each release's notes state the supported range, including `fontconfig` and glibc 2.35 or newer.
- Check 2 passed: the Linux CI build with `rfd` needed no new system package, and the binary's required libraries didn't change. If a later change adds a package or grows the list, the CI guard (Decision 7) fails the build and the work goes back to the operator.
- The README tells macOS users what to do about the Finder case: click the dialog's title bar once. The release notes list it under known limits.
- A KDE test can be added whenever a KDE machine is available. It would be an addition, not a blocker.

## Open Questions

- None.

## Related Decisions

- ADR-0001: App stack. Its "no runtime dependencies" wording is corrected by this ADR (v1.3).
- ADR-0002: Distribution. Still a bare binary with no `.app` wrapper.
- ADR-0003: Filesystem watching strategy (DRAFT). Its "no system libraries" constraint is corrected to match this ADR.
- SB-024: the folder picker. SB-030: the decision ticket. SB-029: the documentation review where "feels native" is reassessed.

---

## Changelog

| Date | Author | Change | Version |
|------|--------|--------|---------|
| 2026-12-04 | Krzysiek (draft prepared with AI assistance) | Initial draft | 1.0 |
| 2026-12-05 | Krzysiek (draft prepared with AI assistance) | Check 2 passed: the Linux CI build with `rfd` needs no new system package and no new required library. Moved from prediction to verified, and closed the open question | 1.1 |
| 2026-12-05 | Krzysiek (draft prepared with AI assistance) | Closed the remaining open questions: KDE is expected to work and not run, accepted for v0.2. A CI guard on the Linux required-library list is decided (Decision 7) | 1.2 |
| 2026-12-05 | Krzysiek | Accepted by the operator | 1.3 |
| 2026-12-05 | Krzysiek | Decision 4: approved in advance a native two-button message box as the fallback if the retry path fails a manual check | 1.4 |
| 2026-12-05 | Krzysiek | Consequences: the macOS Finder double-click focus limitation is recorded (tracked in SB-038); decisions unchanged | 1.5 |
