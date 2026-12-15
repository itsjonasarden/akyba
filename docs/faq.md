# FAQ

**Is Akyba an IDE?** No. It's where the agents run, with enough of an editor to read and fix what
they touch. Keep your own editor for the rest.

**Does it change my Claude Code or Codex setup?** No. Akyba loads its small plugin only for the
`claude` sessions started inside it, and runs the Codex sessions it starts with a profile of its own
beside your config (see [Claude Code, Codex and Antigravity](agents.md)). The Claude status line in Settings is
the one thing that reaches other terminals, and only if you turn it on.

**Which agents does it work with?** Claude Code and Codex, each fully: states, approvals, resume,
sessions, limits. Antigravity too: states, approvals, resume and its conversation on the phone
(see [what each gives](agents.md)). Any other program runs in its terminals too, without the
signals.

**What leaves my Mac?** Akyba has no server and collects nothing. It asks GitHub for new
versions and, through your own `gh`, for pull requests; Claude Code for your plan's usage (Codex's it
reads from Codex's own files); and your issue tracker (ClickUp, GitHub, Jira or Linear) only if you connect it; a
token stays in a file only you can read. Your iPhone, iPad and other Macs reach it only once you press Connect in Settings → Devices,
through Tailscale on your own account, never through a server of ours, and each only after you allow it.

**Can I trust the download?** Akyba is signed with a Developer ID and notarised by Apple, and its
updates are signed too, so an installed Akyba only accepts versions published here.

**Can I see the setup or the tour again?** Help → Getting started and Help → Take the tour.

**Is it free?** Yes, under the MIT licence. The agents need your own Claude or ChatGPT plan.

**Windows or Linux?** No, Akyba is made for macOS.
