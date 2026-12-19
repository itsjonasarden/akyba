---
name: phone-crashes
description: Find why the iPhone app crashed - pull crash logs from a connected iPhone (and App Store Connect or Xcode's Organizer when available), group them by signature, symbolicate the app's frames with the matching dSYM, and say per cause which builds have it and whether main still does. Read-only on the device.
---

# Find the phone's crashes

## 1. Collect the logs

Into a temp folder of your own, never the repository: crash logs can hold the names of a person's
Macs, repos and panes.

- **A connected iPhone** (paired, unlocked):

  ```sh
  xcrun devicectl list devices
  xcrun devicectl device info files --device <id> --domain-type systemCrashLogs
  xcrun devicectl device copy from --device <id> --domain-type systemCrashLogs \
    --source / --destination "$dir/device"
  ```

  Keep the app's own (`Akyba-*.ips`, and the widgets' and notifications' extensions), and
  `JetsamEvent` reports that name it (memory). Delete nothing on the device.

- **App Store Connect** (TestFlight → Crashes) and **Xcode's Organizer** (Crashes), when there's
  access: they hold crashes from other people's phones. Driving App Store Connect in the browser is
  read-only here.

## 2. Group them

An `.ips` file is a line of JSON, then the report's JSON. For each: the app version and build
(`app_version`, `build_version`), the OS, the exception type and codes, the termination reason, and
the crashed thread's top frames. Crashes with the same exception and the same top frames of the app's
own code are one cause.

## 3. Symbolicate

- Each report names the app's binary image with its UUID and load address. Find the dSYM whose UUID
  matches: `dwarfdump --uuid <dSYM>`, in the archive for that build
  (`~/Library/Developer/Xcode/Archives`, by version and build) or one Xcode downloaded.
- `atos -arch arm64 -o <dSYM>/Contents/Resources/DWARF/Akyba -l <load address> <addresses>` gives
  the file, function and line of each frame of the app's.
- No dSYM for that build: rebuild the exact commit as a Release archive, only when a build is
  allowed (the Mac's load limits), and check its UUID matches before trusting a line. A rebuild whose
  UUID differs can't symbolicate that report: say so.

## 4. The cause

For each group: what crashed (the line, and why, from the code at that build's commit), which builds
have it (every version and build in the group), and whether `main` still does: read today's code at
that place, and say whether a commit since fixed it (`git log -L` on the function). Don't call it
fixed without that commit.

## 5. Report

A table per cause: signature, count, builds, the symbolicated top frames, the cause in a sentence,
and "on main: yes / no, fixed in <commit>". Then the fix proposed for each still on main, with a test
that would have caught it (`.claude/rules/testing.md`). Crash logs and their paths stay out of
commits, docs and screenshots. Clean up the temp folder when done.
