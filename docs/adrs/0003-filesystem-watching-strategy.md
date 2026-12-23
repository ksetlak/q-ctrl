# ADR-0003: Filesystem watching strategy

**Status**: DRAFT  
**Date**: 2026-11-27  
**Deciders**: Krzysiek Setlak (@ksetlak)

---

## Context

Ticket files are Q-CTRL's only state. The board loads them once at launch and reloads only after its own actions (new item, reorder, edit). Agents, scripts, and text editors also change these files while the board is open, for example when an agent sets a ticket to `IN_PROGRESS`. The board then shows stale data until the app is restarted. `backlog/spec.md` says the app should watch `backlog/items/` and hot-reload. ADR-0001 names the `notify` crate. SB-028 implements it.

Constraints:

- One binary for macOS and Linux, with no system libraries beyond what ADR-0004's supported range already requires (`fontconfig` and glibc 2.35 or newer on Linux).
- Slint allows UI changes only on its event loop thread.
- Editors often save through a temporary file and a rename. Agents often change several files within a second.
- The app's own writes trigger events too, so the strategy must not loop or flicker.
- Single operator, about 30 ticket files. No scale pressure.

## Decision

Watch the `backlog/items/` directory (non-recursive) and `backlog/milestones.yaml` with the `notify` crate's recommended watcher. Coalesce events in the app with a quiet window of about 300 ms, then reload on Slint's event loop thread. If the watcher can't start, fall back to polling the same files every 2 seconds.

Details:

1. **Watch the directory, not individual files.** Rename-based saves replace the file, which would orphan a per-file watch. The watcher covers `backlog/items/`. A second, non-recursive watch on `backlog/` covers `backlog/milestones.yaml` (ADR-0005), which sits outside `items/`. Events from that watch are filtered to that one file, and events from the `items/` watch to `.md` files directly in it. Reads (access events on Linux) are ignored, so the app's own reload can't start a loop.
2. **Debounce in the app.** A watcher thread sends events over a channel. After the first event, wait until 300 ms pass with no new event, then trigger one reload. A burst of changes produces one refresh.
3. **Hand off to the UI thread.** The reload runs `load_tickets` and repopulates the board via `slint::invoke_from_event_loop`.
4. **No tracking of the app's own writes.** The reload is idempotent. Compare what was just read (tickets, unreadable files, and the milestone list) with what the board shows, and skip the repaint if nothing differs. After an own write the app reloads at once and remembers what it showed, so the watcher's reload a moment later finds nothing new. This avoids loops without a list of "paths we just wrote".
5. **Defer during interaction.** While a card is pressed or dragged, or a dialog or confirmation question is open, record that a reload is pending and apply it when the interaction ends. The pending reload checks every 250 ms and reads the files when it runs, so changes that arrive in the meantime share it.
6. **Tolerate partial files.** A file that fails to parse is logged and shown the way SB-035 shows it (flagged on its card, or listed as unreadable), not dropped. The next event reads it again. A malformed `milestones.yaml` is logged once and treated as missing (ADR-0005).
7. **Fallback polling.** Every 2 seconds, fingerprint the `.md` files in `backlog/items/` and `backlog/milestones.yaml` (name, size, modified time per file). A change triggers the same debounce and reload path. The active mechanism is logged at startup.

## Alternatives Considered

| Alternative | Pros | Cons | Why Rejected |
|-------------|------|------|--------------|
| **`notify` + in-app debounce + polling fallback (chosen)** | Immediate updates; one reload path; few moving parts beyond one crate | Platform event quirks; a thread and a channel to maintain; fallback code that rarely runs | *Selected* |
| `notify` plus `notify-debouncer-mini` or `-full` | Less debounce code to write | Extra dependency; less control over the quiet window and the deferral rule | Rejected for now. Revisit if the in-app debounce proves fiddly |
| Polling only | No watcher dependency; identical on every OS; trivially testable | Up to 2 s latency; wakes the CPU for nothing when idle | Rejected as the primary path. Kept as the fallback |
| Reload on window focus | Tiny, no dependency | Misses changes while the board is visible next to an agent, which is the main use case | Rejected |
| Manual refresh button or shortcut | Simplest; the spec's own fallback | Operator must remember it; stale board is silently wrong | Rejected as the only mechanism. Worth adding later as an extra |

## Consequences

### Positive

- The board matches the files on disk within about a second of any change, from any source.
- Agent progress (status changes) is visible live.
- One reload path serves the watcher, the fallback, and the existing after-action reload.

### Negative

- A new dependency (`notify`), with the packages it brings along (`inotify`, `kqueue`, `mio`, and a newer `libc`). It uses FSEvents on macOS and inotify on Linux, through system calls and system frameworks, so it needs no extra system library. The Linux release build's check of required libraries (ADR-0004) has to stay as it is.
- Threading between the watcher and Slint's event loop.
- Edge cases are inherent to file watching: coalesced events on macOS, inotify watch limits on Linux, and network or synced folders that deliver events late or not at all.
- An edit dialog left open while the file changes elsewhere can end in a last-write-wins overwrite.

### Mitigations

- Idempotent reload and the polling fallback cover missed or duplicate events.
- Log the active mechanism at startup (watcher or polling) so failures are visible.
- Unit-test the debounce and the comparison logic without touching the real filesystem.

## Open Questions

- Should the open edit dialog warn when its ticket changed on disk, or keep last-write-wins?
- Is the polling fallback worth its code, or should a watcher failure just mean "refresh after your own actions only"?
- Do we watch `backlog/archive/`? Only once an archive view exists (SB-041).
- Do we add a manual refresh shortcut alongside?

## Related Decisions

- ADR-0001: App stack. It names `notify`.
- ADR-0004: Folder picker and supported platforms. It sets the supported range this ADR's constraint refers to.
- ADR-0002: Distribution. The single-binary constraint applies to any watcher dependency.
- SB-028: the ticket that implements this.

---

## Changelog

| Date | Author | Change | Version |
|------|--------|--------|---------|
| 2026-11-27 | Krzysiek (draft prepared with AI assistance) | Initial draft | 1.0 |
| 2026-12-04 | Krzysiek (draft prepared with AI assistance) | Corrected the "no system libraries" constraint to point to ADR-0004's supported range. Removed the claim that ADR-0001 reserved this ADR, which ADR-0001 doesn't say. The decision is unchanged. | 1.1 |
| 2026-12-23 | Krzysiek (draft prepared with AI assistance) | SB-028: decision 1 also covers `backlog/milestones.yaml`, with a second, non-recursive watch on `backlog/`, as ADR-0005 asks. Decision 4 compares unreadable files and the milestone list too. Decision 5 says what counts as an interaction. Decision 6 now matches SB-035: a file that fails to parse stays visible instead of keeping its old card. Decision 7 fingerprints the milestone file too. The `notify` dependency is confirmed to need no extra system library. | 1.2 |
