# ADR-0005: Milestone order and state live in backlog/milestones.yaml

**Status**: DRAFT  
**Date**: 2026-12-05  
**Deciders**: Krzysiek Setlak (@ksetlak)

---

## Context

Every ticket has a `milestone` field, a free-text name. That is enough to group tickets, but it can't express two things SB-012 needs:

- **Order.** The Milestones view shows milestones in a fixed order, and the board reports on "the current milestone", the first one in that order that isn't finished. Names alone don't give an order (`M10` sorts before `M2` as text, and `v0.1` versus `launch` has no order at all).
- **Closing.** A milestone is closed on purpose, and the operator can reopen it. "All its tickets are done" is a different fact: a milestone can be all done and still open (the operator hasn't decided yet), and a closed one can gain a ticket again when someone edits a file by hand (SB-042).

Neither fact belongs to a single ticket. Q-CTRL's rules also say all state lives in plain files, with no database (`AGENTS.md`), and that agents and people edit those files directly.

## Decision

Store the order and the closed state in one file, `backlog/milestones.yaml`, owned by the milestone feature, next to `backlog/items/`.

```yaml
# Milestones in order, first to last. Managed by Q-CTRL.
milestones:
  - name: "v0.1"
    closed: true
  - name: "v1.0"
```

Rules:

1. **The list is the order.** The first entry is the earliest milestone. `closed: true` marks a closed milestone, and a missing `closed` means open.
2. **Tickets decide which milestones exist.** A milestone that tickets name but the file doesn't list comes after the listed ones, in natural order (digits compared as numbers, so `M2` before `M10`). A name in the file that no ticket uses still gets a column.
3. **A missing file means nothing is closed** and the order is the natural order. Q-CTRL creates the file the first time a milestone is closed or reopened, and then writes every named milestone in its current order.
4. **A file that can't be parsed is treated as missing.** It is reported once in the debug log, and it is replaced the next time a milestone is closed or reopened.
5. **Names are trimmed.** An entry with an empty name, or a name already listed, is ignored.
6. **Names are always written in double quotes**, so `1.0` stays text and doesn't become a number.
7. **The file is written through a temporary file and a rename**, so an interrupted write never leaves half a file.
8. **Closing is allowed only when no ticket in the milestone is left to do** (every ticket DONE or CANCELED, or none at all), and Q-CTRL checks this again when the person confirms. Closing and reopening change only this file, never a ticket.
9. **The current milestone is the first one that isn't closed.** It doesn't matter whether anything is left to do in it.
10. **Moving a ticket changes only its `milestone` line.** Only a ticket that is not done can move, and only to a milestone that isn't closed. Q-CTRL checks both again at the moment of the drop.

## Alternatives Considered

| Alternative | Pros | Cons | Why Rejected |
|-------------|------|------|--------------|
| One file, `backlog/milestones.yaml` (chosen) | One place to read and edit the order. Easy to diff. Missing file works. Closing is a fact with a home. | A second file that tickets don't point to. The file and the tickets can disagree. | *Selected* |
| A field on every ticket (`milestone_order`, `milestone_closed`) | No extra file. | The same fact repeated on many tickets that must always agree. Reordering rewrites many files. Closing an empty milestone has nowhere to be stored. | Rejected |
| One file per milestone (`backlog/milestones/v1.0.md`) | Room for a description and dates. | More files and a new loader for little gain now. Renaming still has to rewrite tickets. | Rejected for now. It can grow out of the chosen design later. |
| Derive "closed" from the tickets (closed when all are done) | Nothing to store. | Not reversible on purpose, no way to hold a finished milestone open, and a finished milestone would flip back and forth as tickets change. | Rejected |
| Store it in `~/.config/qctrl/` | Keeps the repo clean. | State about the project would not travel with the project, and `AGENTS.md` keeps that folder for user preferences. | Rejected |

## Consequences

### Positive

- The Milestones view, the board's progress block and the closing rule all read one small, readable file.
- A person or an agent can reorder milestones with a text editor.
- A project without the file keeps working, and nothing is created until it is needed.

### Negative

- This adds a file to the backlog layout that Scaffold doesn't know about. Q-CTRL creates it on first use, but Scaffold's documentation doesn't mention it yet.
- The file and the tickets can disagree: a ticket may name a milestone that isn't listed, or a ticket in a closed milestone may be set back to OPEN by hand. Both are handled (rules 2 and 8), and SB-042 adds a warning for the second.
- A file replaced after a parse failure loses whatever the broken file held.
- Milestones are only created by naming them in a ticket, and only reordered by editing the file, until SB-043 adds that to the app.
- `backlog/milestones.yaml` is outside `backlog/items/`, so the file watcher (SB-028, ADR-0003) needs one more watch.

### Mitigations

- Every rule about a missing, empty or unknown name has a unit test.
- SB-028 covers the watcher for this file, and SB-043 covers editing milestones in the app.

## Open Questions

- Should Scaffold's template document `backlog/milestones.yaml` and its format, so that other tools and agents know it exists? Not needed for Q-CTRL 1.0.
- ADR-0003, decision 1, says the watcher covers `backlog/items/`. It needs a line for this file when SB-028 is built.

## Related Decisions

- ADR-0001: App stack. It names Slint and the single-binary approach this feature stays within.
- ADR-0003: Filesystem watching strategy. It needs a second watch for this file.
- SB-012: the ticket that implements this.
- SB-028, SB-042, SB-043: file watching, the warning for a not-done ticket in a closed milestone, and editing milestones in the app.

---

## Changelog

| Date | Author | Change | Version |
|------|--------|--------|---------|
| 2026-12-05 | Krzysiek (draft prepared with AI assistance) | Initial draft | 1.0 |
