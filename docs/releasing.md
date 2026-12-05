# Releasing Q-CTRL

How a release is made. The operator does every step: agents don't tag, push or publish.

The build is automated by `.github/workflows/release.yml` (naming and platform decisions are in [ADR-0002](adrs/0002-distribution-standalone-binary.md)). The release notes are written by hand, from [release-notes/next.md](release-notes/next.md).

## Before you tag

1. `main` has everything for the release, and its checks are green.
2. Open [release-notes/next.md](release-notes/next.md). Check that each item is still true, remove known limits that have since been fixed, and set the version on the "Release:" line.
3. Optional dry run: from the Actions tab, run the Release workflow by hand on the branch or on `main`. It builds and tests both binaries and attaches them to the run, and publishes nothing.

## Make the release

1. Tag the commit and push the tag:
   ```bash
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```
   A tag with a suffix, such as `vX.Y.Z-rc1`, becomes a pre-release.
2. The workflow builds `qctrl-macos-aarch64` and `qctrl-linux-x86_64`, then creates a **draft** release with both attached and with auto-generated notes.
3. On GitHub, open the draft and replace the generated notes with the hand-written ones: a short summary, the "Highlights" and "Known limits" sections from `release-notes/next.md`, and a link to the install steps in the README. Remove the ticket-ID comments if they show.
4. Publish the release. Leave "pre-release" unticked unless the tag has a suffix.
5. Check that the release is published and not a draft, and that both binaries are attached.

## After you publish

1. Reset `release-notes/next.md` to the empty template: keep the intro, empty "Highlights", and keep only the known limits that still apply to the next release (the macOS Gatekeeper line stays until the binary is signed).
2. Commit the reset (for example `docs: reset the release notes after vX.Y.Z`) and push `main`.

## Adding to the next release's notes

Whenever a ticket changes something a user of the downloaded binary would notice or must know, add one line to `release-notes/next.md` under "Highlights" (a change) or "Known limits" (a limitation we accept instead of fixing). The technical-writer role does this as part of its docs step. When a ticket fixes a known limit, remove its line in the same commit.
