# Release notes for the next release

Release: v1.0.0

This file collects what belongs in the hand-written notes of the next GitHub release. Add to it as tickets land (the technical writer does this when a ticket changes something a user would notice). When you publish the release, paste the sections below into the draft, then reset this file to the empty template. The steps are in [docs/releasing.md](../releasing.md).

Write for people who download the binary: one plain sentence per item, no internals. A ticket ID goes in an HTML comment after the item, so the line can be removed once the ticket is fixed.

## Highlights

- A Milestones view groups tickets by milestone, shows progress, lets you drag tickets between milestones, and close or reopen a milestone when nothing is left to do. The board header shows the current milestone, and a switch limits the board to that milestone or shows everything. <!-- SB-012 -->
- Started outside a project folder, Q-CTRL now opens a native folder dialog on macOS and Linux. Choosing a folder that isn't a project shows a message and lets you pick again or quit. <!-- SB-024 -->
- Creating and editing use the same ticket dialog, with title, status, priority, type, milestone, dependencies, ADR/PRD/doc references, and body. <!-- SB-019 -->
- The edit dialog has a Status drop-down; choosing a different status moves the card to that column at the bottom, the same as a drag. <!-- SB-020 -->
- In the New Backlog Item dialog, pressing Enter in the title field creates the ticket when Create is enabled. <!-- SB-034 -->
- Cards only start dragging after you move the pointer a little from where you pressed; a plain click still opens the edit dialog. If the system aborts the press, nothing opens and nothing is written. <!-- SB-016 -->
- While dragging a card, hold near the top or bottom of a column to scroll its list so you can drop farther than the visible area. <!-- SB-033 -->
- While dragging a card, holding the pointer near the left or right edge of the board or Milestones view scrolls horizontally so you can drop on off-screen columns. <!-- SB-022 -->
- Dropping a card on or next to its own slot leaves it where it is, and a true no-op does not rewrite ticket files. <!-- SB-023 -->
- Ticket titles with quotes and other special characters are stored as valid YAML; a file that still cannot be parsed stays visible and flagged. <!-- SB-035 -->
- The default window opens wide enough to show all seven board columns. <!-- SB-013 -->
- The board follows the files: when an agent, a script, or an editor changes, adds, or removes a ticket file, or changes `backlog/milestones.yaml`, the board updates within about 2 seconds, with no restart. If you are dragging a card or have a dialog open, the update waits until you are done. <!-- SB-028 -->

## Known limits

- On macOS, the binary is unsigned, so Gatekeeper blocks a file downloaded in a browser. Run `xattr -d com.apple.quarantine qctrl-macos-aarch64` once to remove the download flag. A file fetched with `curl` doesn't have it. <!-- ADR-0002 -->
- On macOS, if you start Q-CTRL by double-clicking the binary in Finder, the folder dialog opens without focus. Click its title bar once and it works. Starting from Terminal doesn't have this (tracked in SB-038). <!-- SB-038: remove this line when fixed -->
- No Windows binary is published yet.
