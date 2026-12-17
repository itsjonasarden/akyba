# Privacy

Akyba is a Mac app and an iPhone app for running coding agents. It has no accounts, no analytics,
no ads and no tracking, and its makers collect nothing about you.

## What stays on your devices

- **Your code, terminals, conversations and files** stay on your Mac. The iPhone app shows them by
  talking to your Mac directly, over your own network or your own Tailscale. They are not sent to
  us or to anyone else.
- **Files you send from the phone** go straight to your Mac, into Akyba's cache there
  (`~/Library/Caches/Akyba/uploads`), and are removed when their pane closes, or after a week.
- **Settings** (on the Mac and the phone) are stored on that device.
- **The pairing between your phone and your Mac** is a token kept in each device's Keychain.

## Tailscale

When you connect your devices (Settings → Devices), you sign in to your own Tailscale account, and
Tailscale knows which devices are on it, as it does for any other. The Mac app sends Tailscale no logs:
the part of its library that would isn't built in, and what it notes stays in a file on your Mac that
only you can read, without the sign-in link.

## Notifications

When an agent needs you and the iPhone app isn't open, your Mac sends a notification through
Akyba's push relay and Apple's push service. The relay only sees which phone to reach and the kind
of event ("needs you", "your turn"); the words of the notification are sealed on your Mac with a key
only your phone has (AES-256-GCM), so neither the relay nor Apple can read them. The relay keeps no
history.

## The agents you run

Claude Code, Codex, Antigravity and any other agent you start run on your Mac under your own
accounts with their makers, and follow those makers' privacy terms. Akyba doesn't send them
anything on its own.

## Camera and local network

The iPhone app uses the camera only to scan the code your Mac shows when you add it, and the local
network only to find your Macs. Neither is recorded or sent anywhere.

## Contact and deletion

There is nothing to delete on our side, because nothing is stored there. To remove everything
from a device, remove the app; to unpair a phone, use Remove in either app.

Questions: open an issue at https://github.com/itsjonasarden/akyba/issues.
