# Privacy

Akyba is a Mac app, and an app for iPhone and iPad, for running coding agents. It has no accounts, no analytics,
no ads and no tracking, and its makers collect nothing about you.

## What stays on your devices

- **Your code, terminals, conversations and files** are on your Mac. The iPhone and iPad app shows
  them by talking to your Mac directly, over your own network or your own Tailscale. Akyba sends
  them to nobody else, and never to us. The agents you run are a different matter: see
  [The agents you run](#the-agents-you-run).
- **Messages and files you send from the phone** go straight to your Mac. Files are kept in Akyba's
  cache there (`~/Library/Caches/Akyba/uploads`), and removed when their pane closes, or after a
  week.
- **Settings** (on the Mac and the phone) are stored on that device.
- **The pairing between your phone and your Mac** is a token kept in each device's Keychain.

## Tailscale

When you connect your devices (Settings → Devices), you sign in to your own Tailscale account, and
Tailscale knows which devices are on it, as it does for any other. The Mac app sends Tailscale no logs:
the part of its library that would isn't built in, and what it notes stays in a file on your Mac that
only you can read, without the sign-in link.

## Notifications

When an agent needs you and the app isn't open on your iPhone or iPad, your Mac sends a notification through
Akyba's push relay and Apple's push service. The relay only sees which phone to reach and the kind
of event ("needs you", "your turn"); the words of the notification are sealed on your Mac with a key
only your phone has (AES-256-GCM), so neither the relay nor Apple can read them. The relay keeps no
history.

## The agents you run

Claude Code, Codex, Antigravity and any other agent you start run on your Mac under your own
accounts with their makers, and follow those makers' privacy terms. To do its work, an agent may send
its provider (Anthropic for Claude Code, OpenAI for Codex, Google for Antigravity) what you write to
it, the files you attach, and what it reads on your Mac. That goes from your Mac, under your account
with that provider; Akyba doesn't send them anything on its own.

The iPhone and iPad app says this once, before the first message or file you send to a Mac, and sends
nothing until you choose Continue. The demo Mac is inside the app and sends nothing anywhere.

## Assistants

An assistant reads the mail, calendar and chat you switch on for it, through the agent it runs on,
under your account with that agent's provider, like anything else you give an agent. Akyba has no
sign-in of its own to those services and never sees the agent's: it asks the agent for its servers and
keeps their names, their tools and what those are for on your Mac. An assistant's thread, what it learned and what it did stay in Akyba's folder
on your Mac; nothing it does changes anything in those services without your yes, unless you've
allowed that tool. A command it runs on your Mac runs as you, only when you allowed it or said yes, and
what it printed goes to the agent's provider like anything else the agent reads. Shared with someone else,
an assistant carries only its settings, instructions and rules: not its thread, what it remembers of you,
your words its rules came from, or the commands it may run.

## Camera and local network

The iPhone and iPad app uses the camera to scan the code your Mac shows when you add it, and to take
photos you attach to a message, which go to your Mac like any other file. It uses the local network
only to find your Macs.

## Contact and deletion

There is nothing to delete on our side, because nothing is stored there. To remove everything
from a device, remove the app; to unpair a phone, use Remove in either app.

Questions: https://akyba.dev/support, or open an issue at https://github.com/itsjonasarden/akyba/issues.
