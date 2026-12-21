---
name: release
description: The whole release of Akyba, the Mac app and/or the iPhone app, as one checklist that stops for an explicit yes at every outward step - what changed, docs, pictures, pnpm release with release-check, the App Store and TestFlight, the website, and the cleanup after. Started only by a person.
argument-hint: '<version> [mac|iphone|both]'
disable-model-invocation: true
---

# Release

A release goes out to everyone who installed Akyba, so it starts only when the maintainer has said
"release <version>" in words, and every step that leaves this Mac waits for their yes: publishing,
pushing, uploading, submitting, clicking in App Store Connect. Before each, say exactly what will
happen; then wait.

## 0. Before starting

- The maintainer asked for this release, in words, and said which: the Mac, the iPhone, or both.
- The Mac has room: 12 GB free on disk (`df -h`), no other heavy build running, nobody presenting
  or in a meeting. A release builds twice (Apple Silicon and Intel) and archives the phone app.
- `main` is clean and pushed (`git status`, `git fetch`, `HEAD` equals `origin/main`).
  `scripts/release.sh` runs only on a branch named `main`; from a worktree, follow its message.

## Before the Mac app: a day in Akyba Test

Before a release of the Mac app, the maintainer works for a day in Akyba Test, a second app built from
the commit being released (AGENTS.md, "Building the app"). Installing it is theirs to do or to say yes
to; it never replaces Akyba.app.

- `pnpm test-app --install`, or built elsewhere, `pnpm test-app --from <folder> --install`.
- Ask what the day turned up. A bug found is fixed and tried again there before going on; a skipped day
  is said in the report.

## 1. What changed

`git log $(git describe --tags --abbrev=0)..HEAD` and the diff, sorted into what people can see
(features, fixes, the look, the phone) and what they can't. That list is the base of the notes and
of everything below.

## 2. Docs

- Run [docs-check](../docs-check/SKILL.md) over the range, and bring every doc it lists up to date:
  the README, `docs/features.md`, `settings.md`, `shortcuts.md`, `agents.md`.
- Write `docs/releases/<version>.md` for people: what's new and what's fixed, in Akyba's words, no
  commit subjects. `release.sh` refuses without it, and refuses new features with untouched docs.

## 3. Pictures

From the change list, decide which pictures are stale: `docs/images`, the README's
`agents.gif`, the social preview, the disk image's background, the App Store's iPhone and iPad
sets, the website's pictures. Remake each with [see-akyba](../see-akyba/SKILL.md) over the demo set,
from the build being released: dark, `en_US` with the date set, iPad with windowing and Stage
Manager off, never real data. App Store art: check it in App Store Connect's Device Preview, fill
every slot, and get everything ready before pulling a version from review, since its pictures lock
while it waits. Show the pictures to the maintainer; commit them after their yes.

## 4. The Mac

1. Say what will happen, and wait for the yes: `pnpm release <version>` sets the version, commits,
   tags, builds and notarises both disk images, signs both feeds, pushes `main` and the tag, and
   publishes the GitHub release. Installed copies offer it within a day.
2. Run it. A notarisation that fails stops it: tell the maintainer, never release un-notarised.
3. Run [release-check](../release-check/SKILL.md). A release that fails it isn't done.

## 5. The iPhone

1. In `ios/project.yml`, raise `MARKETING_VERSION` (the version people see) and
   `CURRENT_PROJECT_VERSION` (one more than the last build uploaded); `xcodegen`; commit.
2. Archive and export with the team from the project (`DEVELOPMENT_TEAM`) and
   `-skipPackagePluginValidation -skipMacroValidation`. Uploading to App Store Connect waits for the
   yes.
3. In App Store Connect, driven in the browser: say what will be clicked before clicking. What's New
   text (from the release notes), the screenshots from step 3, the build for TestFlight's groups
   with its "What to Test". Check each group's tester count before saying a build reached anyone.
4. TestFlight always comes first: every version is in all of TestFlight's groups, and tried there by
   the maintainer, before it's submitted. A version that is only in the App Store leaves TestFlight's
   testers on the old build.
5. Submit for review only after the yes. A version can't be submitted while an earlier one waits
   in review: if one does, ask whether to pull it (its pictures lock while it waits).

## 6. The website

Its docs pages mirror the repository's (features, shortcuts, settings, privacy, review), so a release
with new features updates them every time. Its home page, pictures and social images change when
what they show or the look changed. It's its own repository; its `main` deploys. Make the changes, show them, push after the yes,
and check the live site.

## 7. After

- Delete branches whose work is on `main`, on GitHub and locally, with their worktrees
  (`git cherry origin/main <branch>` shows what's merged). Ask before removing another session's
  worktree.
- Note the release in the project's notes: the version, what went out, the checks that passed.

## Report

Each step: done, skipped (and why), or waiting for a yes. The release-check table. Anything that
failed, first, in words.
