# Claude Code, Codex and Antigravity

Akyba runs [Claude Code](https://claude.com/claude-code), [Codex](https://developers.openai.com/codex)
and [Antigravity](https://antigravity.google). It finds which of them your Mac has, installed and
logged in (`claude auth status`, `codex login status`, `agy login --status`); Settings → Agents shows
what it found. With only one, Akyba uses it and asks nothing. With more, New agent starts the one
Settings → Agents names, and Best of N and the automation form pick each agent by its mark.

Settings → Agents also says what starts each one: `claude`, `codex` and `agy`, or an alias of your
own (`cdsk`, say). Akyba types what it needs after it (a first message, `--resume …`, Codex's
`-p akyba`, Antigravity's `--settings`), so everything it starts or resumes runs your way.

## What each gives Akyba

|                                              | Claude Code                    | Codex                                         | Antigravity                            |
| -------------------------------------------- | ------------------------------ | --------------------------------------------- | -------------------------------------- |
| Working, needs you, your turn                | ✓                              | ✓                                             | ✓                                      |
| What it waits for, answered from the queue   | ✓                              | ✓ (in sessions Akyba starts)                  | ✓ (in sessions Akyba starts)           |
| Resume after a restart                       | `claude --resume …`            | `codex -p akyba --no-alt-screen resume …`     | `agy --conversation …`                 |
| Its conversation on the phone                | ✓                              | ✓                                             | ✓                                      |
| Search sessions, Best of N, automations      | ✓                              | ✓                                             | ✓                                      |
| Limits at the foot of the sidebar            | the session, the week, a model | every window the plan has (for Pro, the week) | every quota the plan has (`agy usage`) |
| Status line                                  | Akyba's own, with its share    | Codex's own items                             | –                                      |
| Teach the repository, what the agent is told | ✓                              | ✓                                             | its `AGENTS.md`                        |
| Which prompt changed a file, in the review   | ✓                              | –                                             | –                                      |

What each agent's own screens (menus, prompts, pickers) look like in a conversation, and how Akyba
reads them: [What each agent can show](agent-screens.md).

## Claude Code

Akyba doesn't change your Claude Code setup. Every shell it opens gets `AKYBA_SOCKET`,
`AKYBA_PANE_ID` and `CLAUDE_CODE_PLUGIN_DIRS`, so a `claude` started inside Akyba loads the small
plugin in [`plugin/`](../plugin) for that session only. Its hooks tell the pane what the agent is
doing (working, waiting for a permission, done, failed) and do nothing outside Akyba; Claude Code
also reports its state to the terminal itself. Run `claude` in any other terminal and it's exactly as
before. Akyba's status line (Settings, off to begin with) is the one thing that reaches other
terminals, and only if you turn it on.

Sharing `.env` files with worktrees (Settings → General) also links Claude Code's own local files,
which git ignores: `CLAUDE.local.md` and the commands you allowed for good
(`.claude/settings.local.json`). Only Claude's are linked so far; Codex's and Antigravity's local
files stay in the worktree they were made in.

## Codex

Codex reports its state in its terminal title (a turning spinner while it works,
`[ ! ] Action Required` while it waits for you), and Akyba reads that in any pane running `codex`,
whoever typed it.

The Codex sessions Akyba starts run inline (`--no-alt-screen`), as Codex used to: what it said
stays in the pane's scrollback, and the wheel scrolls it. In its full-screen view Codex takes no
mouse, so a pane could only send it arrow keys, which step through earlier prompts.

The Codex sessions Akyba starts run with a profile of Akyba's, `~/.codex/akyba.config.toml`
(`codex -p akyba`), laid over your own `config.toml`, which Akyba never touches. In it Akyba sets
only its own keys, and keeps anything Codex writes there (the folders you trust, for one):

- `[tui] notification_method = "osc9"` and `notification_condition = "always"`: Codex says what it
  waits for (`Approval requested: npm test`) to the terminal, where Akyba reads it.
- `notify`: as each turn ends, Codex runs Akyba's `plugin/bin/codex-notify` with the session's id
  and last answer, which tells Akyba what to resume. If you have a `notify` of your own, Akyba
  leaves it alone and finds the session from Codex's session files instead.
- `[tui] status_line`, only with Status line in Codex turned on in Settings.

Akyba Test (see [AGENTS.md](../AGENTS.md)) writes a profile of its own, `akyba-test`, except on an account it
borrows from the released app, where it uses `akyba`, the one that's there.

Akyba asks Codex for the plan's limits as Codex's `/status` does (`codex app-server`, which starts
no session and spends nothing), and shows every window the plan reports: for some plans the 5-hour
one and the week, for others, Pro among them, only the week. When Codex can't be asked (offline,
say), its limits aren't shown, as Claude's aren't. Akyba reads Codex's sessions in
`~/.codex/sessions` for Search sessions and Teach the repository. It doesn't use Codex's hooks, which
Codex runs only once each is trusted.

## One instruction file for both

Both agents read `AGENTS.md`: Codex always, Claude Code (from 2.1.277) when there's no `CLAUDE.md` or
`CLAUDE.local.md` in the folder or above it. So a repository for both keeps its instructions in `AGENTS.md`
alone; a `CLAUDE.md` beside it stops Claude Code reading it.

## Antigravity

Antigravity says what it's doing through a title command, a script it runs whenever its session
changes, with the session's state as JSON. The Antigravity sessions Akyba starts get one for that
session only, `agy --settings '{…}'`, which Antigravity never saves; your own settings aren't
touched. Akyba's script, `plugin/bin/agy-title`, tells the pane what the session does (working,
waiting for a confirmation, done), its conversation and the model, and names the tab after the
conversation. The same settings draw Antigravity inline (`altScreenMode: never`), so what it said
stays in the pane's scrollback and the wheel scrolls it.

Its conversation, for the phone and Search sessions, is read from
`~/.gemini/antigravity-cli/brain/<conversation>/`. Antigravity doesn't write down the folder a
conversation ran in, so Akyba remembers it for the ones it starts; one it didn't start resumes in
the repository you search from. The plan's limits come from `agy usage --json`, as its own `/usage`.
Its subagents are named in its state but keep no conversation of their own, so the phone shows
none.

## Assistants

An assistant runs its agent without a terminal, one turn at a time: `claude -p`, `codex exec` and
`agy --print`, each in a folder of the assistant's own and resuming that assistant's session, so it
remembers. It acts only through Akyba's gateway, an MCP server (`akyba-mcp --assistant`) that
holds every call that changes something for your yes. Any model the agent offers can be picked.

|                         | Claude Code                                        | Codex                                                | Antigravity                                                     |
| ----------------------- | -------------------------------------------------- | ---------------------------------------------------- | --------------------------------------------------------------- |
| A turn                  | `claude -p --output-format stream-json`            | `codex exec --json`                                  | `agy --output-format stream-json --print=…`                     |
| Its session, resumed    | `--resume …`, a new one named with `--session-id`  | `exec … resume …`                                    | `--conversation …`                                              |
| The gateway             | `--mcp-config` for that run, `--strict-mcp-config` | an `akyba-assistant` profile, `--ignore-user-config` | registered with `agy mcp add`, told the run by its environment  |
| Its own tools           | none (`--tools ""`)                                | a read-only sandbox                                  | sandboxed; triage in plan mode                                  |
| Your settings and hooks | left out (`--setting-sources ""`)                  | left out                                             | its own settings stay: Antigravity has no way to leave them out |
| A structured answer     | `--json-schema`                                    | `--output-schema`                                    | `--json-schema`                                                 |

Antigravity's built-in tools can't be taken away for one run, only sandboxed, so an Antigravity
assistant's turn can read its own folder; it still reaches mail, calendar and chat only through
the gateway. In Akyba Test, assistants run on the accounts borrowed from the released app as panes
do: Akyba writes nothing in their folders, so Codex is told of the gateway in its command (`-c`)
instead of the profile. A session an agent has lost (deleted, or too old) is started again, and told the
thread so far.
