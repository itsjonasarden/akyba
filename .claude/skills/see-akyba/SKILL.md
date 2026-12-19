---
name: see-akyba
description: The one way to see a change to Akyba - a spike over the demo projects, rendered offscreen in light and dark and cropped at 2x, and the iPhone app in a simulator pointed at that spike. Use for every visual check, before audit-ui, and for the paired Mac and iPhone shots of a shared pattern.
---

# See Akyba

An agent that can't see its change can't tell whether it works. This is how to look, the same way
every time, without touching the screen or keyboard of the person at the Mac, your own running Akyba, or real
work.

## Before anything

- **Is a build allowed?** When the maintainer has said no builds, or the Mac is loaded (AGENTS.md's
  limits: about four agents, one heavy build at a time, 12 GB free), stop and say so. Never work
  round it with an old binary of another branch.
- **Is the person at the Mac presenting or in a meeting?** Then every run has `AKYBA_HIDDEN=1`: no window, Dock icon,
  sound or notification.
- **Never** `screencapture`, never raise or activate a window, never anything that takes the
  keyboard: a run once swallowed someone's typing. The window opens behind theirs, and closes itself.

## The Mac

1. **Choose the cheapest look that's enough.** A component's change: the gallery
   (`AKYBA_GALLERY=1`), which shows every component in every state. A screen or a flow: a spike
   over the demo projects, driven to that screen ([references/areas.md](references/areas.md) says
   how to reach each area). A change to timing or motion: several shots at different
   `AKYBA_SCREENSHOT_AFTER`.
2. **Make the world**, in a temp folder of your own, never `/private/tmp` for anything you need
   after a reboot:

   ```sh
   home=$(mktemp -d "${TMPDIR:-/tmp}/see-akyba.XXXXXX")
   sh scripts/demo/make-project.sh "$home"            # made-up akyba, akyba-phone, akyba-site
   for look in light dark; do
     mkdir -p "$home/user-$look"
     printf '{"appearance": "%s", "onboarding_seen": 999}\n' "$look" > "$home/user-$look/settings.json"
   done
   ```

3. **Build once and keep your own copy.** Worktrees share one target folder (`../akyba-target`),
   and each needs its untracked `.cargo/config.toml` with a codegen-units number of its own. Another
   worktree overwrites `target/debug/akyba` within seconds, so copy it straight away and check the
   copy holds your change:

   ```sh
   nice -n 15 cargo build -p akyba --features capture
   cp target/debug/akyba "$home/akyba" && sh scripts/sign-local.sh "$home/akyba"
   strings "$home/akyba" | grep -q '<a string only your change has>' || echo 'not your build'
   ```

4. **Run it twice, light and dark**, with a made-up `HOME` so nothing asks for the Keychain or
   reads your agents, stand-ins for the tools that could reach your accounts first on its `PATH`,
   and git without the system's credential helper (Xcode's git asks the Keychain). `AKYBA_GH` says
   what `gh` answers; `AKYBA_AGENTS` which agents the Mac has.

   ```sh
   mkdir -p "$home/home" "$home/bin"
   for tool in gh claude codex agy security open; do
     printf '#!/bin/sh\nexit 1\n' > "$home/bin/$tool" && chmod +x "$home/bin/$tool"
   done
   for look in light dark; do
     HOME="$home/home" PATH="$home/bin:$PATH" GIT_CONFIG_NOSYSTEM=1 \
     SHELL="$PWD/scripts/demo/shell.sh" \
     AKYBA_USER_DATA="$home/user-$look" AKYBA_PROJECT="$home/akyba" \
     AKYBA_PANES=4 AKYBA_FAKE_AGENTS=1 AKYBA_FAKE_STATES=working,needs-you,your-turn,shell \
     AKYBA_SCREENSHOT="$home/shot-$look.png" AKYBA_SCREENSHOT_AFTER=5 AKYBA_QUIT_AFTER=7 \
       "$home/akyba"
   done
   ```

   Add the area's variables from `references/areas.md`. The full list is at the top of
   `crates/akyba/src/spike.rs`, the only place they are read.
   Anything that listens (`AKYBA_PHONE=1`) uses `AKYBA_PHONE_ADDRESS=::1` and a free port: your
   own Akyba holds 127.0.0.1:7377 (`lsof -iTCP:7377` to see it).

5. **Crop at 2x and measure.** The frame is twice the window's points. Crop the part you changed
   with some of its surroundings, light and dark side by side, and measure with pixel scans
   (`ffmpeg`, or reading the PNG's pixels), not by eye. Then go through the checklist in
   [ui.md](../../rules/ui.md) and write down the numbers.
6. **Look for real data.** Every shot is checked for anything that isn't made up: a real repo, a
   person's name, a pane's real output. One that has any is deleted, never shown.
7. **Clean up**: delete your binary copy and the temp folder when done; shut down anything you
   booted. A spike that touched `~/.codex/akyba.config.toml` gets its test entry removed.

## The iPhone

- Build with `xcodebuild` as [ios/AGENTS.md](../../../ios/AGENTS.md) says, under the same load rules.
- Boot a simulator with `simctl`, never Simulator.app (it takes the keyboard). Uninstall the app
  before a run, so no token it saved reaches a real Mac.
- Point it at the spike, never at your own running Akyba: run the spike with `AKYBA_PHONE=1
AKYBA_PHONE_ADDRESS=::1 AKYBA_PHONE_PORT=<free> AKYBA_PHONE_ANSWER=allow AKYBA_FAKE_AGENTS=1`,
  and launch the app with `-akybaAddMac '[::1]:<port>' -akybaOpenMac YES` (`-akybaOpenPane 0`
  opens a pane). Launch arguments are all read in `ios/Akyba/Connection/Scripted.swift`.
- Drive it with Akyba's own `akyba-sim` helper (`scripts/akyba-sim.sh` builds it), or the
  simulator MCP when a pane has one. Not AXe.
- Shoot with `xcrun simctl io <device> screenshot`, light and dark (`simctl ui <device>
appearance`). The phone's shots are 3x; say so beside the numbers.
- Shots for the App Store or the docs: the simulator in `en_US` with its date set, dark, and an
  iPad with windowing and Stage Manager off.
- Shut the simulator down after.

## A pattern both draw

The Mac and the iPhone match. A pattern both have is shown as a pair: the Mac's crop and the
phone's, of the same thing in the same state, light and dark, side by side. A difference between
them is a finding unless the design system's "Mac and iPhone" table says why.

## Report

- What you looked at, with which variables, and the paths of the crops.
- The checklist points you checked, with the numbers you measured, and those you couldn't.
- What you didn't run and why (no build allowed, no simulator).
