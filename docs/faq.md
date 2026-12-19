# FAQ

**Is Akyba an IDE?** No. It's where the agents run, with enough of an editor to read and fix what
they touch. Keep your own editor for the rest.

**Does it change my Claude Code or Codex setup?** No. Akyba's plugin and Codex profile apply only to
the sessions it starts. **Status line in Claude Code** (Settings → Agents) reaches other terminals, and only if you
turn it on.

**Which agents does it work with?** Claude Code, Codex and Antigravity (see
[what each supports](agents.md)). Any other program runs in a pane as a plain terminal.

**What leaves my Mac?** Akyba has no server and collects nothing. It asks GitHub for new versions
and, through your own `gh`, for pull requests; Claude Code for your plan's usage; and your issue
tracker, if you connect one. Other devices reach this Mac only after you press Connect and allow
them, over Tailscale on your own account.

**Can I trust the download?** Akyba is signed with a Developer ID and notarised by Apple, and its
updates are signed too, so an installed Akyba only accepts versions published here.

**Can I see the setup or the tour again?** Help → Getting started and Help → Take the tour.

**Something's wrong?** Help → Report a problem opens a GitHub issue with your Akyba, macOS and chip
filled in.

**Is it free?** Yes, under the MIT licence. The agents need your own Claude or ChatGPT plan.

**Windows or Linux?** No, Akyba is made for macOS.
