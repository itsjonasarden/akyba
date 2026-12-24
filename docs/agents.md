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

|                                                     | Claude Code                    | Codex                                         | Antigravity                            |
| --------------------------------------------------- | ------------------------------ | --------------------------------------------- | -------------------------------------- |
| Working, needs you, your turn                       | ✓                              | ✓                                             | ✓                                      |
| What it waits for, answered from the queue          | ✓                              | ✓ (in sessions Akyba starts)                  | ✓ (in sessions Akyba starts)           |
| Resume after a restart                              | `claude --resume …`            | `codex -p akyba --no-alt-screen resume …`     | `agy --conversation …`                 |
| Its conversation on the phone                       | ✓                              | ✓                                             | ✓                                      |
| Search sessions, Best of N, automations             | ✓                              | ✓                                             | ✓                                      |
| Limits at the foot of the sidebar                   | the session, the week, a model | every window the plan has (for Pro, the week) | every quota the plan has (`agy usage`) |
| Status line                                         | Akyba's own, with its share    | Codex's own items                             | –                                      |
| Teach the repository, what the agent is told        | ✓                              | ✓                                             | its `AGENTS.md`                        |
| Which prompt changed a file, in the editor's review | ✓                              | –                                             | –                                      |
| Turns, Last turn and Since I last looked            | ✓                              | ✓                                             | ✓                                      |
| The worktree it works in, for Follow                | ✓, its subagents' too          | ✓                                             | ✓ (from full paths, `cd` and `git -C`) |

What each agent's own screens (menus, prompts, pickers) look like in a conversation, and how Akyba
reads them: [What each agent can show](agent-screens.md).

## Where an agent works

A pane's folder is its shell's, and an agent that makes a git worktree and works there never changes
it. So Akyba reads where the work is from the agent's own session file, as it grows, the same way for all
three: the files it writes, its commits, and the folders its commands run in (`cd`, `git -C`, a build
tool's `--dir`). Two pieces of work in a row in another worktree of the same repository move the pane
there, a commit at once; looking around moves nothing. What each adds:

- **Claude Code**: every line of its session says which folder it's in, so `cd` into a worktree
  counts at once. Its subagents keep session files of their own: their worktrees don't move the
  pane, but Clean up leaves them alone.
- **Codex**: each command says its `workdir`, and each turn its folder. Akyba reads the
  pane's own session only, so Clean up doesn't know the worktrees of its subagents.
- **Antigravity**: its session doesn't say which folder it's in, so a path without its full folder is
  taken from the pane's. Its subagents keep no session of their own, so Clean up doesn't know
  their worktrees either.

What no session says, Akyba can't know: a script that changes folder by itself, or a folder in a variable the
command doesn't set.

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

An assistant runs its agent without a terminal, one turn at a time, each in a folder of the
assistant's own and resuming that assistant's session, so it remembers. It has the MCP servers its
agent has in a pane, signed in as they are there: those in the agent's setup, its plugins' and its
account's. Any model the agent offers can be picked.

What a person sees is the same on all three: each server on or off, its tools in two groups, each
allowed, asked about first or off; a call that needs a yes is held as it was made, and made once, by
Akyba, after the yes. How that's done differs:

|                              | Claude Code                                                                  | Codex                                                 | Antigravity                                                                |
| ---------------------------- | ---------------------------------------------------------------------------- | ----------------------------------------------------- | -------------------------------------------------------------------------- |
| A turn                       | `claude -p`, talked with in `stream-json`                                    | `codex exec --json`                                   | `agy acp`                                                                  |
| Its session, resumed         | `--resume …`, a new one named with `--session-id`                            | `exec … resume …`                                     | `session/resume`                                                           |
| Which servers it has         | asked over its control messages                                              | asked of `codex app-server`                           | `agy mcp list`, `agy plugin list --json`, and the tools it wrote down      |
| Before a call is made        | it asks Akyba (`can_use_tool`)                                               | the call comes to Akyba's gateway                     | it asks Akyba (`session/request_permission`)                               |
| A call you allowed           | made without a model                                                         | made without a model                                  | without a model where the server needs no sign-in, else see below          |
| What tells a tool only reads | the server's own mark                                                        | the server's own mark                                 | the mark where Akyba can read it, else see below                           |
| Its own tools                | off (`--tools ToolSearch`, which only looks up tools)                        | off (`--disable` for each, web search and agents too) | refused by a hook in the assistant's folder                                |
| Your settings                | loaded for the servers; an ask rule beats what they allow, and hooks are off | left out (`--ignore-user-config`)                     | stay; a turn is refused when they let a server's tool run unasked          |
| Triage                       | no tools, servers or settings                                                | no tools, servers or settings                         | plan mode, its servers and commands denied, every tool refused by the hook |
| A structured answer          | `--json-schema`                                                              | `--output-schema`                                     | `--json-schema`                                                            |

Akyba's own tools (post a message, draft a reply, set, list and stop a job or a reminder, learn a rule
or a fact, run a command on the Mac and let one run without asking) are the same on all three, from Akyba's
MCP server, whatever servers the assistant was given. A command never goes through the agent's own shell,
which stays off as the table says: `akyba__run_command` puts it to the person's lists in Akyba, runs what
they allowed itself, as one program and its words, and holds the rest for their yes like any other call.
Akyba keeps a job's or a reminder's time itself, so no agent waits for one, and a job's turn that has
nothing to tell says so with one word all three are told, `NOTHING`, which Akyba keeps back. One that couldn't
look says `FAILED`; when every call to a server failed, Akyba takes `NOTHING` for that too. Stop ends
the agent's process on all three and keeps its session. How an assistant talks comes with its frame, the same
for all three, and each message that starts a turn ends with how its answer is to be written. Once a week it may ask what to remember, from a run without tools as triage is, which reads only
what the person wrote and what Akyba counted.

Codex runs a tool you once approved for good without asking anyone, so in an assistant's turn it's
given Akyba's gateway alone, which offers it the servers' tools and calls them through Codex itself.

What an agent can't do, and what Akyba does instead:

- **Antigravity makes no call without a model.** One it has the sign-in for, made after your yes or to
  look at a source, is made by its smallest model, told to make exactly that call; Akyba lets through
  that one, with those arguments, once. It takes about 25,000 tokens, so such a source is looked at
  every 30 minutes unless you choose otherwise, and never more often than every 15.
- **Antigravity doesn't say which tools only read.** Akyba asks a server that needs no sign-in itself,
  and takes the marks of the same server in Claude Code or Codex. For any other, every tool asks
  first, and the screen offers the ones that sound like reading for you to confirm.
- **Antigravity doesn't say that a server's sign-in has lapsed**: it shows as ready until a call fails.
- **Antigravity's own tools can't be turned off.** It searches the web, and reads files in its folder
  and its own, without asking. A `PreToolUse` hook in the assistant's folder refuses all of them but
  a call to a server and the files such a call needs (the server's description of its tools, and an
  answer too long to show). Antigravity runs a tool when its hook breaks, so Akyba also drops the
  answer of a turn in which one ran. The hook names what it lets through, so a tool of a newer
  version is refused too. Without the hook, Antigravity reads files outside its folder, searches the
  web, writes files in the temporary folder, sets timers and starts agents of its own unasked. With
  it, 1.6.1 was refused all of that, signed in too; it has no tool that fetches a URL.
- **Each version of Antigravity is tried before an assistant runs on it**, and again when the hook
  changes: in a throwaway folder and home, a made-up model on this Mac has it write a harmless file,
  once in a turn and once in sorting what's new. It passes only when the file isn't there and the
  model was told the hook's own reason. That takes about a second, no account, no network and no
  tokens. Until a version passes, or when it can't be tried, no assistant runs on it: the thread and
  Connections say so, and Try again in Connections, or writing to the assistant, tries it once more.
  It doesn't see what Google turns on or off for one account; the check of each turn's answer does.
- Antigravity names every server it has to its model, one that's off too;
  calling that one, or reading what its tools do, is refused.
- **Claude Code doesn't say what an account's tools take or are for.** When you open such a server, its
  small model reads their descriptions out, 20 tools at a time, once. They're only shown: no tool has
  its leave from them.
- **Antigravity's turn ends when a call is refused or held**, with only "denied" for a reason. Akyba
  prompts it again with why, and it goes on, up to eight times a turn.
- **Antigravity writes down a server's tools only once it has reached it.** For one it never did, Akyba
  opens a session and asks it nothing, which spends nothing, and waits up to 8 seconds.
- **Codex has a style of its own** (plain and professional, no metaphors), which leaves no room for a character,
  and takes Akyba's frame for one more message of yours. So an assistant's folder has a `.codex/config.toml`,
  trusted for that run alone: `personality = "none"` takes that style out, and `developer_instructions` has the
  rules that never change and how it talks. A session keeps the ones it began with, so the whole frame stays in
  `AGENTS.md`, which Codex reads again each turn, and they say that the newest one holds. Your own
  `~/.codex` isn't touched. 0.142.2, 0.160.0 and 0.179.0 were seen to take it; one that doesn't know a key in a file
  leaves it, and when one refuses a value, Akyba starts it again without `personality`, then without the file.
- **Your own style and rules.** Your output style in Claude Code, and the personality and instructions in Codex's
  settings, aren't an assistant's; nor is `CLAUDE.md`. The rules in `~/.codex/AGENTS.md` and
  `~/.gemini/GEMINI.md` do reach it: neither agent can leave them out for one run and keep your servers or sign-in. Of a style of its own, Claude Code's model is told nothing, and Antigravity's only to be concise.
- **Codex keeps its patch tool**, which its read-only sandbox refuses to let write.
- A server set up for one project (`.mcp.json`, or Claude Code's for one folder) isn't an assistant's:
  it works in no project.

What you set belongs to the agent and account: moved to another, an assistant starts with every server
off, and moved back it has what you set before.

A service an agent doesn't have, and signing in to one it has, is done in the agent, as for a pane:

|         | Claude Code                                      | Codex               | Antigravity                 |
| ------- | ------------------------------------------------ | ------------------- | --------------------------- |
| Add one | a connector of your Claude account, or `/plugin` | `/plugins`          | `agy plugin install <name>` |
| Sign in | `/mcp`                                           | `/mcp login <name>` | `/mcp`                      |

Antigravity's own list of plugins has no Slack (1.6.1), and Slack takes only registered apps, so an
assistant on Antigravity can't use it: run that one on Claude Code or Codex.

`crates/akyba/tests/assistant_clis.rs` proves all this on the installed CLIs, a reminder asked for in one minute, words that become jobs, a job tried, failed and stopped, and the weekly question included, in made-up homes
with a made-up plugin and model, so it needs no account and costs nothing:
`cargo test -p akyba --test assistant_clis -- --ignored --nocapture`. What real models should make of
real requests is in `crates/akyba-core/tests/fixtures/assistants/requests.json`, and what each
character must not lose in `characters.json` beside it. `crates/akyba/tests/assistant_models.rs` tries them on the real
models, among made-up servers: that spends the plan of whoever is signed in, so it's run by hand, on named cases, 15
runs of an agent at most. Antigravity keeps every conversation, so it isn't run there.

In Akyba Test, assistants run on the accounts borrowed from the released app as panes do. Akyba writes
nothing in an account's folder: Codex is told of the gateway in its command (`-c`).

A session an agent has lost (deleted, or too old) is started again, and told the
thread so far.

## Review

The Review page works the same for all three, as the author and as the second reader. Its turns come
from the snapshots Akyba takes around every turn in a pane, whichever agent ran it, so Last turn, Since
I last looked and the Turns tab need nothing from the agent. To send goes to the agent in a pane as
typed text, once it's idle, as a review comment always has.

Ask for a review and the guide run the agent without a terminal, once, read-only, in a worktree of
their own at the branch's head, with the branch's changes in the message and a structured answer:

|                       | Claude Code                                              | Codex                                   | Antigravity                                                 |
| --------------------- | -------------------------------------------------------- | --------------------------------------- | ----------------------------------------------------------- |
| The run               | `claude -p` in `stream-json`                             | `codex exec --json`                     | `agy --print` in `stream-json`                              |
| Read-only             | plan mode, only `Read`, `Grep` and `Glob`                | `-s read-only`, its apps and agents off | plan mode, `--sandbox`, commands and servers denied, a hook |
| Your settings         | left out (`--setting-sources ''`, `--strict-mcp-config`) | left out (`--ignore-user-config`)       | stay                                                        |
| The answer            | `--json-schema`                                          | `--output-schema`                       | `--json-schema`                                             |
| Kept in your sessions | no (`--no-session-persistence`)                          | no (`--ephemeral`)                      | yes: it has no way to leave a session out                   |

- **Antigravity keeps the run as a conversation** in its history; nothing else of it stays.
- **Codex keeps its shell**, which is how it reads files; its read-only sandbox refuses every write.
- None of the three is held to reading inside the worktree; each is told to, and none can write.
