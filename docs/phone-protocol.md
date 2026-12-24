# The phone protocol

How Akyba for iPhone talks to Akyba on the Mac. The source of truth is the Rust code,
`crates/akyba-core/src/phone/protocol.rs` (messages) and `pairing.rs` (who may connect); this page
says the same in one place, for whoever writes a client. A change to one changes the other.

## Connecting

One WebSocket per phone, at `/socket` on the Mac's Akyba (port 7377). It runs over Tailscale, which
encrypts it; nothing else reaches it. While Akyba's own Tailscale is being built, it listens on the
Mac's loopback only, for the iPhone simulator.

- **Text frames** are JSON objects with a `type`, in `snake_case`.
- **Binary frames** are a pane's terminal bytes: one byte giving the length of the pane's id, the id
  (UTF-8), then the bytes. The same shape both ways: output from the Mac, typing from the phone.
- Messages a side doesn't know are ignored, so a newer app can talk to an older Akyba.
- Akyba pings a quiet connection every 25 seconds. A phone that falls too far behind is let go; it
  reconnects and starts again.
- Akyba answers a phone's ping with a pong, and says so in `welcome` (`"pong": true`), so a phone
  can take a ping left unanswered for a few seconds as a connection that's gone. Older Akybas
  leave `pong` out and drop pings: to them, only a ping that fails means the connection is gone.

## Finding a Mac

While its phone server is on and Akyba's tailnet is running, a Mac advertises `_akyba._tcp` on
Bonjour, on the local network only (not loopback, not VPN or Tailscale interfaces). The instance
name is the Mac's name, the port 7377, and the TXT record `host=` the tailnet name to connect to;
the address Bonjour resolves is never used. It says goodbye when the server or the tailnet stops,
and when Akyba quits. The QR code in Settings → Devices holds the same as a link:
`akyba://add?host=<tailnet name>&port=7377&name=<Mac's name>&code=<pairing code>`, percent-encoded.

## Pairing

Until a phone shows a good token, Akyba hears only `hello` and `pair`, and answers anything else
with `unpaired`. Binary frames are ignored.

| Phone sends                     | Akyba answers                                                                 |
| ------------------------------- | ----------------------------------------------------------------------------- |
| `{"type":"hello","token"}`      | `welcome` then `panes`, or `unpaired` when the token isn't known              |
| `{"type":"pair","name"}`        | asks the person at the Mac; then `paired` + `welcome` + `panes`, or `refused` |
| `{"type":"pair","name","code"}` | with the Mac's pairing code: `paired` + `welcome` + `panes` at once           |
| `{"type":"pair","name","kind"}` | the same, from another Mac (`kind`: `mac`); see [Machines](#machines)         |

- `code` is optional: the pairing code Settings → Devices shows, in its QR code. It's 16 base32
  characters, works for 10 minutes and for one phone, and lives only in the Mac's memory. A matching
  code is the same as the person clicking Allow. A wrong or expired one is ignored and the Mac asks
  as usual; the phone isn't told the code was wrong.
- `paired` carries `token` (64 hex characters). Keep it in the Keychain and send it in `hello`
  every time. The Mac keeps only its hash.
- `welcome` carries `mac`, the Mac's name, and `machine`, which Mac it is (see
  [Machines](#machines)); older Akybas leave `machine` out. `move_group` is `true` when the Mac
  takes `move_group` (see [Groups](#groups)); older Akybas leave it out, and then groups can't be
  put in another order.
- One phone asks at a time; another asking meanwhile gets `failed`.
- Removing the phone on the Mac closes its connection; its token then gets `unpaired`. A linked Mac
  that gets it asks again only when the person there says so.

## The panes

`panes` comes after `welcome`, after `list`, and again whenever anything in it changes:

```json
{
  "type": "panes",
  "repos": [
    {
      "id": "/code/acme-web",
      "name": "acme-web",
      "groups": [{ "id": "/code/acme-web/.akyba-group-1", "name": "Sign-in" }],
      "pull_requests": true
    }
  ],
  "panes": [
    {
      "id": "4294967297-2",
      "repo": "/code/acme-web",
      "name": "ABC-123",
      "state": "needs_you",
      "agent": "claude",
      "group": "/code/acme-web/.akyba-group-1",
      "waiting": { "kind": "permission", "text": "Bash: pnpm db:migrate" },
      "details": {
        "ticket": {
          "key": "ABC-123",
          "title": "…",
          "status": "in progress",
          "status_color": "#4194f6",
          "url": "…"
        },
        "pull_request": {
          "number": 42,
          "title": "…",
          "url": "…",
          "state": "open",
          "checks": "failed",
          "failed": ["test"],
          "preview": { "name": "pr-42", "url": "https://pr-42.acme.dev" }
        },
        "checks": [{ "name": "lint", "state": "passed" }],
        "review_comments": 2
      }
    }
  ],
  "agents": ["claude", "codex"],
  "default_agent": "claude"
}
```

- `agents`: the agents this Mac can start (installed and signed in), in the order its own menus
  offer them; the phone offers only these.
- `default_agent`: the one a new agent is unless asked otherwise (Settings → Agents, "New agents
  start"; else the first one ready).
- A repo's `groups` are its groups of panes in the Mac's order, without its Ungrouped; left out
  when it has none. A pane's `group` is the id of the one it's in, left out in Ungrouped. See
  [Groups](#groups). `pull_requests` says whether the Mac can list the repo's pull requests (`gh`
  is signed in); see [Pull requests](#pull-requests).
- `state`: `shell`, `idle`, `working`, `needs_you`, `your_turn` or `error`.
- `agent`: `claude`, `codex` or `null`. `waiting` is `null` unless the agent waits; its `kind` is
  `permission`, `question`, `done` or `failed`.
- In `details`, each part is left out when there's none. `pull_request.state` is `open`, `draft`,
  `merged` or `closed`; `checks` (on the pull request and each run) is `passed`, `running` or
  `failed`; a preview has a `url` once it deployed. The check runs are those the Mac's pane header
  shows: they go when the agent changes files or the next check starts, a passed one also once
  someone types in the pane.

## A pane, live

| Phone sends                          | What happens                                                                                                                                                                                                  |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `attach` `{pane, cols, rows}`        | the pane takes the phone's size; `attached`, then the screen, then live output                                                                                                                                |
| `resize` `{pane, cols, rows}`        | the pane takes the new size (turned, keyboard shown, back in front)                                                                                                                                           |
| `release` `{pane}`                   | the phone went to the background: the pane has the Mac's size again                                                                                                                                           |
| `detach` `{pane}`                    | no more output; the Mac's size again                                                                                                                                                                          |
| binary frame                         | typed into a pane the phone has attached                                                                                                                                                                      |
| `paste` `{pane, text, submit?, id?}` | pasted, as a bracketed paste when the program asked for one; with `submit`, Return after it. Into a pane the phone has open or whose conversation it follows; with `id`, the Mac says what came of it (below) |

- `attached` carries `cols`, `rows` and `yours`, then one binary frame that draws the whole
  screen and scrollback (it starts with a reset), then output as it comes.
- `resized` `{pane, cols, rows, yours}` says the terminal changed size; output after it is drawn at
  the new size. `yours` is false once the pane isn't sized for this phone any more.
- `closed` `{pane}`: the pane closed, or never was.
- **Who sets the size:** a phone with a pane open and in front sets it, even while someone types at
  the Mac. Send `release` when the app leaves the front and `resize` when it comes back.

### What came of a message

Return in a terminal says nothing of where the words went: an agent showing a question takes them
as its answer, Claude Code showing one of its subagents gives them to that subagent, and a
connection that dropped delivers nothing. So a message (`paste` with `submit`) to an agent showing
a permission, or a question with answers to pick (`waiting.kind` `permission`, or `question` with
`choices`), isn't typed at all: an older phone gets `failed`, one that sent an `id` gets `asking`.
A question without answers on its screen is answered in words, so a message goes to it. A linked
Mac's message box follows its messages the same way, and reads `delivery` back.

When `welcome` says `"delivery": true`, a phone may give a message an `id` of its own
(`{"type":"paste","pane","text","submit":true,"id":"m1"}`). The Mac watches the agent's own
conversation from just before it types, and says what came of it:

```json
{ "type": "delivery", "id": "m1", "pane": "4294967297-2", "state": "delivered" }
```

| `state`     | What it means                                                                                    |
| ----------- | ------------------------------------------------------------------------------------------------ |
| `delivered` | the agent took it: it's a "you" turn in its conversation                                         |
| `queued`    | the agent works and has it in its queue (Claude Code writes its queue down); `delivered` follows |
| `waiting`   | the agent works and keeps typed messages to itself until it takes them (Codex, Antigravity)      |
| `lost`      | typed, but the agent never wrote it down                                                         |
| `elsewhere` | one of the agent's subagents got it: the pane on the Mac shows that subagent                     |
| `asking`    | not typed: the agent shows a question its keys would answer                                      |
| `typed`     | typed where nothing can say more: a shell, or an agent whose conversation can't be found         |

`queued` and `waiting` are followed by what came of it; the others are the last word. A message
without an `id` (an older phone) is typed as before and nothing is said back. An older Akyba leaves
`delivery` out of `welcome`, and its phone can only say a message was sent.

## Doing things

| Phone sends                          | What happens                                                                                                                 |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| `answer` `{pane, allow}`             | allows or refuses the agent's permission, with the agent's own keys                                                          |
| `choose` `{pane, key}`               | picks one of the answers the agent shows (`waiting.choices`), by its key                                                     |
| `fix_ci` `{pane}`                    | sends the pull request's failed checks to the pane's agent                                                                   |
| `send_review_comments` `{pane}`      | sends the open review comments to the pane's agent                                                                           |
| `send_check_failure` `{pane, check}` | sends a failed check run to the pane's agent                                                                                 |
| `run_check` `{pane, check?}`         | runs a check in the pane's checkout by its name, or all of them without one; it shows in `checks`                            |
| `new_pane` `{repo, agent}`           | opens a pane in that repo (`agent`: `claude`, `codex` or `null` for a shell); `opened` `{pane}`                              |
| `close_pane` `{pane}`                | closes the pane, its program stopped; ask the person first. `closed` `{pane}` follows                                        |
| `start_named` `{repo, name, agent?}` | starts work named by hand, as New agent does with a typed name: its own worktree, set up, the agent in it; `opened` `{pane}` |

## Pushes

While the app isn't open, the Mac reaches the phone through Akyba's relay (`relay/`) and Apple.

| Phone sends                                                                                        | What happens                                                                                                                                                                                                                                                                                                                                               |
| -------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `register_push` `{device?, activity?, activity_start?, key?, needs_you?, your_turn?, assistants?}` | the relay's handles and the push key, kept for the phone; a field left out stays, an empty one is forgotten. `needs_you`, `your_turn` and `assistants` are the phone's notification switches (on until sent off): the Mac pushes only those kinds, a failed turn with `needs_you`, an assistant's news with `needs_you` until the phone sends `assistants` |
| `away`                                                                                             | the app went to the background: push to it from now on                                                                                                                                                                                                                                                                                                     |
| `here`                                                                                             | the app is in front again                                                                                                                                                                                                                                                                                                                                  |

- A handle comes from the relay's `POST /register` `{token, environment, kind}` (`kind`: `device`,
  `activity` or `activity-start`); it's the push token sealed with the relay's secret.
- `key`: 32 random bytes, base64, the same for every Mac. Notifications carry `sealed`: the
  words (`{pane, kind, title, body, sound?}`) sealed with it, AES-256-GCM, nonce + ciphertext + tag in
  base64 (CryptoKit's `SealedBox(combined:)`). What Apple shows otherwise is only "An agent needs
  you." (or is done, or failed). `pane` and `kind` are in the clear.
- `sound`, only in an assistant's: its character's sound, `akyba-<persona>-<event>.caf`, with
  `needs-you` for something that can't wait or an action held for the person, `brief-ready` for a
  digest and `notification` for the rest; left out when the Mac's assistant sounds are off (for
  everyone, or for that assistant) or it's in quiet hours. `aps.sound` stays `default`, so the relay
  and Apple never learn the character. The phone's notification extension plays it when the phone's
  Assistant sounds switch is on; for an assistant's push without one, its character's `notification`.
- A notification goes once per pane until the pane is seen (`attach`, `chat` with `follow`,
  `paste`, `answer` or `choose` for it, or shown on the Mac), and once more when a finished pane then
  needs you or fails; none while the person is at the Mac. The Mac sends the relay `collapse`, the
  pane's id, beside `handle` and `payload`, and the relay passes it to Apple as `apns-collapse-id`,
  so a pane's newest notification replaces its earlier one.
- The Live Activity's `content-state` is `{needsYou, working, yourTurn, focus: {paneID, name, text,
needsYou}}`, sent at once when something newly needs you, else at most every 10 seconds.

`waiting.choices` is the list of answers the agent shows on its screen while it asks (a permission or a question), each `{key, label}` in its own words and order, as Claude Code and Codex number them; `choose` with its key picks it, the way a person would (moving the cursor there and pressing Return when the list has one). A list without numbers (Claude Code asking whether to trust a folder) has keys `pick:1`, `pick:2`…; send them back as they are. Without choices, `answer` allows or refuses.

Anything that can't be done gets `failed` `{message}`, in words to show the person ("It isn't
asking for permission any more.").

## A pane's changes

| Phone sends                                      | Akyba answers               |
| ------------------------------------------------ | --------------------------- |
| `{"type":"changes","pane","scope"}`              | `changes`, or `failed`      |
| `{"type":"diff","pane","path","scope","commit"}` | `diff`, or `failed`         |
| `{"type":"resolve_conflicts","pane"}`            | `failed` only when it can't |

`scope` is `uncommitted` (the default) or `branch` (everything since the branch left its base), the
Changes tab's two views, or one of the review's turn scopes, `last_turn` and `since_last_looked` (see
[A pane's review](#a-panes-review)). Both are read from the checkout the pane's agent works in:
its folder's, or the worktree the agent went to. `diff` with `commit` (a hash from a review's
`commits`) is the file's change in that one commit, whatever the `scope`, and its answer carries
the same `commit`; it's left out otherwise.

```json
{
  "type": "changes",
  "pane": "4294967297-2",
  "scope": "uncommitted",
  "branch": "abc-123-fix-login",
  "files": [
    {
      "path": "src/lists/filter.ts",
      "state": "modified",
      "added": 12,
      "removed": 3
    },
    {
      "path": "src/new-name.ts",
      "state": "renamed",
      "from": "src/old-name.ts",
      "added": 1,
      "removed": 1
    },
    {
      "path": "assets/logo.png",
      "state": "modified",
      "added": 0,
      "removed": 0,
      "binary": true
    }
  ],
  "truncated": false
}
```

While a merge, rebase, cherry-pick or revert has stopped on conflicts, `changes` also carries
`"conflicts": {"operation": "merge", "said": "A merge of main into abc-244 stopped on them.", "files": ["src/a.ts"]}`
(`operation` is left out when git left the files conflicted without one). `resolve_conflicts`
asks the agent working in the pane's checkout, or a new one there, to resolve them keeping both
sides' intent, run the tests and continue, as the Mac's Resolve does; Akyba never continues or
aborts the operation itself.

- `state`: `added`, `modified`, `deleted`, `renamed` or `untracked`. `from` only on `renamed`;
  `binary` only when true. At most 500 files; `truncated` says there were more.

```json
{
  "type": "diff",
  "pane": "4294967297-2",
  "path": "src/lists/filter.ts",
  "scope": "uncommitted",
  "hunks": [
    {
      "header": "@@ -10,6 +10,9 @@ export function filter(",
      "lines": [
        {
          "kind": "context",
          "old": 10,
          "new": 10,
          "text": "  const rows = load();"
        },
        { "kind": "removed", "old": 11, "new": null, "text": "  return rows;" },
        {
          "kind": "added",
          "old": null,
          "new": 11,
          "text": "  return rows.filter(keep);"
        }
      ]
    }
  ],
  "binary": false,
  "truncated": false
}
```

- At most 2,000 lines or 256 KB, cut at a hunk; `truncated` when it was. A line is at most 1,000
  characters, cut with "…".

## A pane's review

The pane's branch read as a review, the way the Mac's Review page reads it, from the same saved
state: a comment written on the phone is in the Mac's To send, and a file ticked on the Mac is ticked
here. It works the same whichever agent the pane runs.

| Phone sends                                                               | Akyba answers                                |
| ------------------------------------------------------------------------- | -------------------------------------------- |
| `{"type":"review","pane","scope","commit"}`                               | `review`, or `failed`                        |
| `{"type":"review_comment","pane","path","line","removed","text","scope"}` | `review`, or `failed`                        |
| `{"type":"review_remove","pane","id","scope"}`                            | `review`                                     |
| `{"type":"review_mark","pane","path","reviewed","scope"}`                 | `review`                                     |
| `{"type":"review_finding","pane","id","action","reason","scope"}`         | `review`, or `failed`                        |
| `{"type":"review_send","pane","scope"}`                                   | `review` at once, and again once it's pasted |

- `scope`: `branch` (the default here: everything since the branch left its base), `uncommitted`,
  `last_turn` (what the author agent's last turn changed) or `since_last_looked` (since the review was
  last marked looked at). The turn scopes are empty until the branch has turns. A file's diff is
  `diff` with the same `scope`. Each change is answered with the review at the `scope` it names.
- `review` with `commit` answers with that one commit's `files` (and `left` and `total` counted
  over them) and the same `commit`, as when a commit is picked on the Mac; everything else is the
  branch's. A file's diff in it is `diff` with that `commit`.
- `review_comment` puts a comment in To send, on line `line` of `path` (one-based, on the old
  side when `removed`), or on the whole file without `line`. Empty words are refused.
- `review_mark` ticks a file as reviewed (`reviewed: false` unticks it). A tick is for the file as it
  is: when the agent changes it again, it comes back unticked.
- `review_finding`: `action` is `send` (into To send, as a comment on its line) or `dismiss` (for
  good: a later review that finds the same thing doesn't bring it back), with an optional `reason`.
- `review_send` sends To send to the pane's agent as one message. A busy agent keeps it waiting
  (`waiting`), and it's pasted once the agent is idle (`sent`); sending again meanwhile sends
  nothing twice. An agent that asks something waits too: pasted keys would answer it.

```json
{
  "type": "review",
  "pane": "4294967297-2",
  "scope": "branch",
  "branch": "abc-123-retry-uploads",
  "base": "main",
  "pull_request": 166,
  "files": [
    {
      "path": "src/upload.ts",
      "kind": "code",
      "status": "modified",
      "added": 4,
      "removed": 1,
      "reviewed": false
    },
    {
      "path": "tests/upload.test.ts",
      "kind": "test",
      "status": "added",
      "added": 18,
      "removed": 0,
      "reviewed": false
    }
  ],
  "left": 5,
  "total": 5,
  "turns": [
    {
      "number": 1,
      "agent": "claude",
      "ended": 1798000000,
      "asked": "Retry failed uploads",
      "files": 2
    }
  ],
  "commits": [
    {
      "hash": "4e1d2a9c7b3f8e6d5a4c3b2a1f0e9d8c7b6a5f4e",
      "subject": "Bump the lock file",
      "time": 1798000900,
      "files": 1,
      "added": 1,
      "removed": 1
    }
  ],
  "comments": [
    {
      "id": "c1",
      "author": "you",
      "anchor": "lines",
      "path": "src/upload.ts",
      "line": 5,
      "end": 5,
      "text": "Wait a little longer each time.",
      "delivery": "queued"
    },
    {
      "id": "c2",
      "author": "you",
      "anchor": "file",
      "path": "tests/upload.test.ts",
      "text": "Test the third failure too.",
      "delivery": "waiting",
      "to": "codex"
    }
  ],
  "findings": [
    {
      "id": "f3a9",
      "agent": "codex",
      "path": "src/upload.ts",
      "line": 7,
      "severity": "high",
      "confidence": "proven",
      "headline": "A failed upload is never reported",
      "scenario": "send() throws three times; the error is swallowed.",
      "state": "open"
    }
  ],
  "last_looked": 1
}
```

- `kind`: `code`, `test`, `generated` or `lockfile`. Only code counts in `left` (lines of code not
  ticked) and `total`; the rest is folded away as tests and generated files.
- `status`: `added`, `modified`, `deleted` or `moved` (with `from`).
- `turns` are the author agent's turns kept on the branch. `commits` are the commits past the base
  that none of them made, oldest first: every commit on a branch whose work wasn't done in Akyba's
  panes, else those done by hand or before Akyba saw the branch. Each has its `hash`, the first line
  of its message (`subject`), when it was committed (`time`, seconds since 1970), and how many
  `files` it changed with the lines `added` and `removed`. The phone lists turns under Turns and
  commits under Commits, and a commit opens its files.
- A comment's `author` is `you`, `github` or `finding`, with `by` the GitHub login or the
  agent whose review found it. `anchor` is `lines` (`path`, `line`, `end`, `removed` only when
  true), `file` (`path`), `commit` (`commit`), `turn` (`turn`) or `note`. `delivery` is `queued`
  (in To send), `waiting` (sent to an agent still busy), `sent` or `addressed` (a later turn
  changed its lines); `to` is the agent a `waiting` or `sent` comment is for. To send lists
  `waiting` comments under their own Waiting group ("Waits until Codex finishes"), never with the
  sent ones.
- A finding's `severity` is `high`, `medium` or `low`; `confidence` `proven` or `worth_checking`;
  `state` `open`, `queued` (in To send) or `dismissed`, with the `reason` given.
- `pull_request` and `last_looked` are left out when there's none.

## A pane's conversation

`{"type":"conversation","pane","before"}` asks for a page: `before` is `null` for the newest, or
the `earlier` of the last page to go back.

```json
{
  "type": "conversation",
  "pane": "4294967297-2",
  "agent": "claude",
  "turns": [
    {
      "id": "u1",
      "who": "you",
      "text": "Fix the failing filter test",
      "at": 1797724700
    },
    {
      "id": "a1-1",
      "who": "tool",
      "text": "Read: src/lists/filter.ts",
      "at": 1797724702
    },
    {
      "id": "a4-0",
      "who": "agent",
      "text": "The test expected the old order.",
      "at": 1797724720
    }
  ],
  "earlier": "u1",
  "truncated_turns": []
}
```

- `who`: `you`, `agent` or `tool`. `text` is what every phone reads (an older one only this):
  what you said, the agent's answer in Markdown, or a tool call on one line, its name and what it
  works on. The agent's thinking is left out.
- 40 turns a page, oldest first. `id` is stable for the session, so pages can be joined and live
  updates replace a turn. `session` says which of the pane's sessions the page is from (left out
  before there is one, and by older Akybas): after `/clear` or a resume the pane is in another, whose
  ids start over, so a page from another session takes the place of what the phone has instead of
  joining it. An agent's answer is kept whole up to 32 KB; other texts are at most
  4,000 characters. The ones cut are in `truncated_turns`.
- Read from Claude Code's transcript or Codex's rollout. A pane with no agent session yet gets no
  turns.

What a turn may also carry, besides `id`, `who`, `text` and `at`:

```json
{ "id": "u1", "who": "you", "text": "Make the badge match this", "at": 1797724700,
  "images": [{ "name": "Image #1" }] }
{ "id": "a1-0", "who": "tool", "text": "Bash: pnpm test badge", "at": null,
  "tool": "Bash", "kind": "command", "title": "Bash: pnpm test badge", "command": "pnpm test badge",
  "status": "error", "output": "FAIL src/badge.test.ts\n  expected blue" }
{ "id": "a2-0", "who": "tool", "text": "Edit: src/badge.tsx", "at": null,
  "tool": "Edit", "kind": "edit", "title": "Edit: src/badge.tsx", "path": "src/badge.tsx",
  "added": 2, "removed": 1, "status": "ok" }
{ "id": "a3-0", "who": "tool", "text": "ClickUp: get_task", "at": null,
  "tool": "mcp__claude_ai_ClickUp__clickup_get_task", "kind": "mcp", "server": "ClickUp",
  "title": "ClickUp: get_task", "status": "ok" }
```

- `images` (you): the pictures given with the prompt, by the name the agent shows them under.
- `tool` and the rest (a tool call): `tool` is `Read`, `Edit`, `Write`, `Bash`, `Grep`, `Glob`,
  `WebFetch`, `WebSearch`, `Task` or another tool's own name. Codex's calls use the same names:
  a shell command is `Bash`, a patch an `Edit` (a `Write` when it only adds files). `title` is
  the one line; `path` the file it works on; `command` a command in full (up to 2,000
  characters); `added` and `removed` an edit's lines; `status` `running` until its result is in,
  then `ok` or `error`; `output` the first 20 lines of a command's output, or of a failure; `diff` an
  edit's lines (`Edit`, `Write`), at most 40, each `{"kind": "context"|"added"|"removed", "text"}`:
  Claude's old lines then its new ones, Codex's patch hunks with their context.
  Fields with nothing to say are left out.
- `kind` says what a call did, the same for every agent: `read`, `edit`, `write`, `command`,
  `search`, `web_search`, `fetch`, `agent`, `plan`, `mcp` or `other`; `server`, for an MCP
  tool's call (Claude Code's and Codex's `mcp__<server>__<tool>`, Antigravity's `call_mcp_tool`),
  names its server as people know it. The phone sums up the calls between two of the agent's answers
  from these on one line ("Read 5 files, ran 3 commands, used ClickUp 2 times · 1 failed"), as the
  Mac does. An older Mac sends neither: the phone reads the kind from `tool`, and a newer kind it
  doesn't know is `other`.

## Dev servers

A pane in `panes` gains `servers` while it runs dev servers and Akyba's tailnet runs:

```json
"servers": [{ "port": 5173, "url": "http://akyba-sams-macbook.acme.ts.net:5173" }]
```

- A server is a TCP port listening on loopback or on every address, opened by a process under the
  pane's shell, looked for every 3 seconds. One bound to a LAN address isn't offered, nor Akyba's
  own port.
- Akyba's tailnet node listens on the same port and passes each connection to `127.0.0.1:port`,
  only while a pane still serves on it: when the port closes or the pane goes, it leaves `servers`
  and connections to it are closed at once. Nothing while the phone server or the tailnet is off.
- The phone rewrites `localhost:port` and `127.0.0.1:port` links in the conversation to `url`.

## Pictures in the conversation

A turn's `images` lists the pictures in it, without their bytes: those given with a prompt, and on a
tool's turn those the tool showed the agent (an image it read, a screenshot):

```json
"images": [{ "id": "u1/0", "name": "Image #1", "mime": "image/png" }]
```

`{"type":"image","pane","id"}` asks for one; the answer is
`{"type":"image","pane","id","mime","data"}` with the bytes in base64, read from the transcript (or
the file a Codex prompt attached), or `{"type":"image","pane","id","error"}` with `not_found` or
`too_big` (over 20 MB).

## Sending a file

```json
{
  "type": "upload",
  "pane": "1-2",
  "upload": "u1",
  "name": "design notes.pdf",
  "mime": "application/pdf",
  "size": 1234567,
  "insert": "none"
}
```

- Any file. Photos an agent can attach (PNG, JPEG, GIF, WebP, HEIC, HEIF, AVIF, TIFF) up to 30 MB,
  videos (`video/*`) up to 500 MB, anything else up to 100 MB (a bigger photo goes as a file). Past
  that it's refused in words: "That's too big to send: files up to 100 MB." `upload` is the phone's
  own id.
- `insert`: `none` (what the phone sends) keeps it until a message names it (below); `attach` pastes
  a photo's absolute path into the pane at once, which Claude Code and Codex attach as an image;
  `path` pastes its absolute path as text.
- The Mac answers `{"type":"upload_ready","upload":"u1"}`. Then the phone sends the file as binary
  frames whose id is `up:u1`, in order, up to 256 KB each (the phone sends 64 KB, so typing gets
  through between them), and `{"type":"upload_done","upload":"u1","sha256":"<hex>"}`.
- It goes into Akyba's cache on the Mac,
  `~/Library/Caches/Akyba/uploads/<pane>/<yyyymmdd-hhmmss>-<upload>/<name>`, under its own name
  (only made safe for a path; one with no extension gets its type's), never into the project.
  A pane's uploads are removed when it closes, and any upload after a week. HEIC, AVIF and TIFF
  photos become JPEGs, which both agents attach.
- `{"type":"uploaded","upload":"u1","path":"/Users/…/Library/Caches/Akyba/uploads/…","attached":1}`
  when it's there (and pasted, unless `none`); `{"type":"upload_failed","upload":"u1","message":"…"}`
  when it's refused, more than `size` arrives, or the checksum differs. Nothing is left behind then.

- `{"type":"paste","pane","text","submit":true,"uploads":["u2","u1"]}` sends the message with the
  uploads kept for it, in that order: each photo's absolute path as a paste of its own (attached),
  every other file's absolute path as text, then `text`, then Return.
- A video's path is pasted as text: neither agent looks inside a video. When ffmpeg is on the Mac,
  four stills from through it (JPEGs at most 1280 wide, in `<name>-frames/`) are pasted after it, for
  the agent to attach. Without ffmpeg it's the path alone; Akyba never installs it.
- `{"type":"upload_cancel","upload":"u1"}`, or the connection closing, stops one on its way and
  removes what came. `{"type":"upload_remove","upload":"u1"}` removes one kept for a message.

## Opening a file

A file the conversation names (a step's `path`, a path in code, a link) opens with
`{"type":"file","pane","path"}`. `path` is relative to the pane's worktree, or absolute.

```json
{ "type": "file", "pane": "4294967297-2", "path": "src/badge.tsx",
  "mime": "text/plain", "size": 23, "data": "ZXhwb3J0IGNvbnN0IEJhZGdlID0gMTs=" }
{ "type": "file", "pane": "4294967297-2", "path": "../secrets.txt", "error": "not_allowed" }
```

- Only files inside the pane's worktree, or at an absolute path its conversation names as written.
  The path is resolved through links first, and one with `..` in it isn't opened, so neither
  reaches past those.
- `data` is the file in base64, at most 20 MB. `mime` is by the extension (`image/png`,
  `application/pdf`, `text/markdown`…), else `text/plain` for UTF-8 and
  `application/octet-stream` for the rest.
- `error`: `not_found` (or a folder), `not_allowed`, `too_big`.

A file too big to send whole (a video, up to 2 GB) is read in ranges: `{"type":"file","pane","path",
"offset":0,"length":4194304}` answers with `offset` added, `data` holding that range (at most 4 MB) and
`size` the whole file's; ask from `offset + data's length` until `size`. A range starting past the end
gets `out_of_range`.

## Slash commands

`{"type":"commands","pane"}` answers with what the pane's agent takes, for the phone to offer and type
into the pane:

```json
{
  "type": "commands",
  "pane": "4294967297-2",
  "agent": "claude",
  "commands": [
    {
      "name": "/compact",
      "description": "Free up context by summarizing the conversation so far",
      "source": "builtin"
    },
    {
      "name": "/start",
      "description": "Start work on a ticket",
      "source": "project"
    }
  ]
}
```

- `source`: `builtin`, `project` (the repo's `.claude/commands` and skills), `user` (yours) or `plugin`.
- Claude Code's come from Claude Code itself, asked in the pane's folder (its SDK's `initialize`,
  answered without a model call): every command it would take there, skills and plugins included.
  Its full-screen dialogs (resume, permissions…) aren't commands it reports.
- Codex's are its built-ins, in the order its own list shows them.
- A pane without an agent gets none, with `agent` `null`.

## Tickets

A repo in the pane list says which tracker its tickets come from, when one is connected:
`"repos": [{ "id": "/code/acme-web", "name": "acme-web", "tracker": "Linear" }]` (`"your trackers"` with
several). Without `tracker`, the repo has no tickets to offer.

`{"type":"tickets","repo":"/code/acme-web"}` lists them as the repo's Tickets panel does, with its
filters (not its search), in its order:

```json
{
  "type": "tickets",
  "repo": "/code/acme-web",
  "tracker": "Linear",
  "loading": false,
  "tickets": [
    {
      "key": "ABC-123",
      "title": "Fix the login redirect",
      "status": "in progress",
      "status_color": "#5f55ee",
      "url": "https://…",
      "tracker": "Linear",
      "pane": "1-2"
    }
  ]
}
```

- `status_color` is the tracker's `#rrggbb`; a tracker without one says `stage` instead (`to_do`,
  `doing`, `done`), for the phone to colour as Akyba does. The panel groups them by `status`, in
  the order the statuses first come.
- `pane`: the pane already working on the ticket, to open instead of starting another.
- `tracker` is `null` and `tickets` empty when no tracker is connected. `error` is the tracker's own
  words when reading failed (an expired token).
- The answer comes at once from what the Mac has, and the Mac reads the tickets again: a second
  answer follows when that changes them, with `loading` false once it's done.

`{"type":"start_ticket","repo","key":"ABC-123","agent":"claude"}` starts an agent on it as the panel
does: its worktree and branch, the repo's setup, then the repo's command for that agent with the
ticket. `agent` (`claude` or `codex`) is optional: without it, the agent the Mac would start. The
pane goes on that repo's grid; the answer is `opened` with its id, or `failed` ("That ticket isn't
in the list any more.").

## Groups

Panes sit in groups, as in the Mac's sidebar. Each change is answered by the pane list sent again,
or `failed` ("That group or pane isn't there any more.").

- `{"type":"new_group","repo":"/code/acme-web","name":"Sign-in","pane":"1-2"}` makes a group;
  with `pane`, moves that pane into it (a pane's "New group…").
- `{"type":"rename_group","group":"<id>","name":"Accounts"}` renames one.
- `{"type":"delete_group","group":"<id>"}` deletes one: its panes go to Ungrouped, still running.
- `{"type":"move_group","group":"<id>","to":0}` moves one to be its repo's `to`th group, from 0,
  Ungrouped not counted; the others keep their order around it. Only when `welcome` said
  `move_group`.
- `{"type":"move_pane","pane":"1-2","group":"<id>"}` moves a pane into a group of its repo;
  `"group": null` moves it to Ungrouped.
- `new_pane` takes an optional `group` too, to open the pane in it.

A group's id stays the same across restarts of the Mac.

## Pull requests

`{"type":"pull_requests","repo":"/code/acme-web"}` lists the repo's open pull requests, newest
first, as the Mac's Pull requests does:

```json
{
  "type": "pull_requests",
  "repo": "/code/acme-web",
  "items": [
    {
      "number": 168,
      "title": "Flaky login test",
      "author": "riley-acme",
      "branch": "abc-124-flaky-login",
      "draft": false,
      "checks": "passing",
      "updated": 1797000000,
      "pane": "1-2",
      "url": "https://github.com/acme/acme-web/pull/168",
      "body": "Retries the login test once before it fails."
    }
  ]
}
```

- `checks`: `passing`, `failing`, `pending`, or `none` without checks. `updated` is Unix seconds.
- `pane`: the pane already working on it (the Mac's Open), to open instead of starting another.
- `url`: its page on GitHub.
- `body`: its description, whole, left out when it has none; the phone's search looks in it as the
  Mac's does. A Mac from before it sends none, and the search finds by number and title alone.
- With no items, `error` says why (`gh` isn't signed in, GitHub didn't answer).

`{"type":"start_pull_request","repo":"/code/acme-web","number":168,"agent":"claude","group":"<id>"}`
starts an agent on it as the Mac's Start does: its branch in a worktree of its own, a pane named
after it, and the repository's first message for pull requests (Settings → Repositories). `agent`
and `group` are optional. The answer is `opened` with the pane's id, or `failed`.

## Automations

`{"type":"automations"}` lists every automation, as the Mac's Automations does:

```json
{
  "type": "automations",
  "items": [
    {
      "id": "routine-1797000000",
      "name": "Morning dependency check",
      "repo": "/code/acme-web",
      "schedule": "Weekdays at 09:00",
      "agent": "claude",
      "on": true,
      "fresh_worktree": true,
      "next": 1797238800,
      "last": { "due": 1797152400, "state": "missed" }
    }
  ]
}
```

- `repo` is a repo's id from `panes`; `schedule` is in the Mac's words. `on` is false while it's
  paused, and then there's no `next` (Unix seconds).
- `last` is its newest run: `state` `ran` (with `ran`, when it started) or `missed` (Akyba wasn't
  open), and `pane` while the pane it opened is still open.

`{"type":"run_automation","id":"<id>"}` runs one now, as its Run now does: the answer is `opened`
with the pane's id, or `failed`. `{"type":"pause_automation","id":"<id>","on":false}` pauses one
(`true` resumes it), answered by the list sent again.

## Assistants

Assistants are agents that watch your mail, calendar and chat on the Mac, and write to you in a
thread of their own. Everything about one goes through the Mac: the phone shows the threads and
presses the buttons, and the Mac does the rest.

| Sends                                             | Akyba answers                                                                                      |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `assistants`                                      | `assistants` `{items}` at once, and again whenever one changes, until the connection ends          |
| `assistant_thread` `{assistant, before?, follow}` | `assistant_thread` `{assistant, messages, more}`: the newest 50, or the 50 before message `before` |
| `assistant_say` `{assistant, text, reply_to?}`    | its answer comes in the thread; `failed` when it can't be written to                               |
| `assistant_act` `{assistant, card, act, text?}`   | the card's new state comes in the thread; `failed` with why when it can't be done                  |
| `assistant_learned` `{assistant}`                 | `assistant_learned` `{assistant, rules, memory}`                                                   |
| `assistant_rule` `{assistant, rule, op, text?}`   | `assistant_learned` again                                                                          |
| `assistant_setup` `{assistant}`                   | `assistant_setup` `{assistant, jobs, versions, examples, asks_weekly}`                             |
| `assistant_change` `{assistant, op, …}`           | `assistant_setup` again; `failed` with why                                                         |
| `assistant_stop` `{assistant}`                    | nothing; the turn ends, and the thread says so                                                     |

```json
{
  "type": "assistants",
  "items": [
    {
      "id": "asst-1",
      "name": "Spool",
      "persona": "spool",
      "agent": "codex",
      "on": true,
      "working": false,
      "unread": 2,
      "waiting": 1,
      "checked": 1797238800,
      "next_digest": 1797242400,
      "mood": "needs_you"
    }
  ]
}
```

- `waiting` counts the calls and drafts held for you; `problem`, when there is one, is a source's
  last error in words. Times are Unix seconds. `mood` is how its persona looks: `working`,
  `needs_you`, `brief_ready`, `done`, `off_duty` or `sleeping` (missing from an older Mac: `done`).
  While one works, `doing` says at what, in words ("Looking in Tracker…"), for its thread's last line, beside
  a button that sends `assistant_stop`.
- A message is `{id, at, from, text, card?, state?, reply_to?}`: `from` is `you`, `assistant` or
  `akyba` (Akyba itself: a run that failed, a call that expired). Ids only grow.
- A `card` is what can be done about it, by its `kind`: `brief` `{sections: [{source, items}],
muted}`, `urgent` `{source, title, why}`, `draft` `{action, to, text}`, `approval` `{action,
server, tool, arguments, read_only}`, `learned` `{rule, text, memory}`, `reminder` `{reminder,
text}`, `job` `{change, text}`, `connect` `{server, name}` and `telling` `{source, from, links:
[{name, url}], needs_you, also}`. A `reminder` was set, in `akyba`'s
  words, with `undo` until it's `sent` or `undone`. A `job` was set, changed or stopped, in `akyba`'s
  words, with `undo` until it's `undone`, or `dropped` once the job changed again. `connect` asks to
  switch on the server `name` a job needs: `allow` switches it on, with reading allowed and changes asking first,
  and `deny` leaves it off. A `telling` is what a job tells in the assistant's own words, the message's
  `text`: `source` is what it watched, `from` who it's from, `links` where to open it, `needs_you`
  whether it asks something of the person, and `also` what else came with it. `personality` `{before, after, text}` says that it changed its level, with
  `undo`. `commands` `{line, never, text}` says that the command `line` now runs without asking, or never
  when `never`, as the person asked, with `undo`. A command held for a yes is an `approval` of `server`
  `akyba` and `tool` `run_command`, its `arguments` the `command` and the `folder` it runs in. `noticed` `{noticed: [{id, text, why, answer?}]}` asks what to remember: `remember` and
  `refuse` answer the line whose `id` is in `text`, or without `text` every line that waits; `answer` is
  then `kept` or `refused`. A line whose `keeps` is `job` is set as a job, so its yes reads "Do it", and the one
  for all "Yes to all". It needs no reply and isn't counted in `waiting`. A card of a kind the
  phone doesn't know is left out, and its message shown without it.
- `state` is where its buttons left it: `sent`, `dropped`, `allowed`, `denied`, `expired`,
  `undone`, `later` or `failed`. None means they still wait.
- `act` is `send`, `edit` (with the draft's new `text`), `drop`, `allow`, `deny`, `undo`,
  `later`, `remember` or `refuse`; `card` is the message's id. After `edit` the card has the words that were sent.

With `follow` (and no `before`), what's new in the thread comes as `assistant_message`
`{assistant, message}`, a message new or one whose card changed, which replaces the one with its id,
until `follow` is false or the connection ends. Following a thread reads it, as opening it on the
Mac does.

A rule is `{id, text, kind, scope?, at, why, from_message, on}`: `kind` is `mute`, `always_urgent`,
`digest_only` or `style`, and `why` the words of yours it came from. A fact is `{id, date, text,
on}`. `op` is `on`, `off`, `edit` (with `text`) or `delete`, for a rule (`r…`) or a fact (`m…`).

In `assistant_setup` everything reads as it's shown. A job is `{id, what, when, on, paused?, waits_for?,
asked?, can_try, runs}`: `when` is "Weekdays at 09:00", `waits_for` the server it needs switched on, and
`runs` its last five, each `[when, what came of it]`. A version is `{version, when, by, changed, text, jobs}`,
newest first: `text` and `jobs` are pairs `[side, words]` with what's the same (`both`), only in the version
(`then`) or only there now (`now`). `examples` are what it could be asked when nothing was said yet.
`assistant_change`'s `op` is `try`, `pause`, `resume` or `remove` with `job`, `restore` with `version`, or
`ask_weekly` with `on`. What a job says or when it comes changes in words, with `assistant_say`. What comes of
`try` is in the thread.

When a reminder's time comes, it's a message of the assistant's, with no card.

When an assistant has news or a reminder comes, an absent phone gets a push, once until its thread is read. Its
`register_push` can send `assistants` (a boolean) as its own switch; a phone that doesn't follows
its `needs_you` switch.

## Simulators

`{"type":"simulators"}` lists the iOS simulators booted on the Mac:

```json
{
  "type": "simulators",
  "control": true,
  "simulators": [
    {
      "udid": "AAAA-1111",
      "name": "iPhone 17 Pro",
      "runtime": "iOS 26.3",
      "width": 402,
      "height": 874,
      "scale": 3,
      "pane": "4294967297-3"
    }
  ]
}
```

- `width` and `height` are the screen in points; `scale` the pixels to a point. They come from the
  simulator's device type in Xcode.
- `pane`: the pane whose agent may use it (its id), or `null` when no pane has it.
- `control`: whether the phone can touch it: Akyba's own simulator helper, which needs Xcode and
  nothing else, is there. Without it the simulator is to watch only.

`{"type":"sim","udid","watch":true,"width":900}` sends its screen: binary frames whose id is
`sim:<udid>` and whose bytes are a JPEG, `width` pixels wide at most. One at once, then each time the
screen changes, at most 15 a second (about 4 a second as it reads them now). Read from the simulator
itself with `xcrun simctl io`, never from the Mac's screen; nothing needs allowing. `watch:false`, or
the connection closing, stops them. A simulator that isn't booted gets `failed`.

Touching a simulator, in its points (`width` × `height` from `simulators`), needs `control`:

```json
{ "type": "sim_input", "udid": "AAAA-1111", "action": "tap", "x": 200, "y": 400 }
{ "type": "sim_input", "udid": "AAAA-1111", "action": "swipe", "x": 200, "y": 700, "x2": 200, "y2": 200, "duration": 0.3 }
{ "type": "sim_input", "udid": "AAAA-1111", "action": "touch", "x": 50, "y": 60, "phase": "down" }
{ "type": "sim_input", "udid": "AAAA-1111", "action": "button", "button": "home" }
{ "type": "sim_input", "udid": "AAAA-1111", "action": "type", "text": "hello" }
```

- `button`: `home`, `lock`, `side-button` or `siri`. `duration` is in seconds, at most 10; `phase` is
  `down` or `up`. A point off the screen is refused.
- The Mac passes them to its simulator helper (`akyba-sim`, one for each simulator, kept open),
  the same one the agents' simulator tools use. Text a US keyboard can't type is pasted. Nothing
  comes back when it worked; when it didn't, `failed` with why.

While a phone watches a simulator, an agent's taps and swipes on it come as they land, in its
points, for the phone to draw as they fade:

```json
{ "type": "sim_touch", "udid": "AAAA-1111", "kind": "tap", "x": 201, "y": 406, "by": "agent" }
{ "type": "sim_touch", "udid": "AAAA-1111", "kind": "swipe", "x": 200, "y": 700, "x2": 200, "y2": 300, "by": "agent" }
```

## Following a conversation

`{"type":"chat","pane","follow":true}` follows a pane's conversation live:

1. At once, the newest page, as for `conversation` but with `"type":"chat"`.
2. Then, whenever the session's file changes (it's looked at every half second), the turns that
   are new or changed: `{"type":"chat_update","pane","turns":[…]}`, oldest first. A turn whose id
   the phone has replaces it, a tool call going from `running` to `ok` for one; the rest come
   after.

`{"type":"chat","pane","follow":false}`, detaching the pane, or the connection closing stops it.
Following a pane whose agent hasn't started yet works: the page is empty, and turns come once
there's a session. Earlier pages are still asked for with `conversation` and `before`. Answering
and writing stay as they are: `choose` and `answer` for what `waiting` offers, `paste` to write.

### Every pane's conversation

So any pane opens at once, a phone can follow the conversations of panes it doesn't have open, when
`welcome` says `"chats": true`:

```json
{
  "type": "chats",
  "follow": true,
  "panes": [
    { "pane": "4294967297-2", "since": "a4-0", "session": "0b1c2d3e" },
    { "pane": "4294967297-3" }
  ]
}
```

1. For each pane, in the order given (the first few at once, the next a moment later), what the
   phone lacks: with `since`, the turn it has the conversation up to, and `session`, the session
   that turn is from (as the page it came in said), a `chat_update` with the turns after it (none
   when nothing's new), and `model`, `context` and `agents`. Without both, when the pane is in
   another session now, or when the conversation has no such turn or more than a page after it, the
   newest page as `chat`, with its `session`.
2. Then, as for a followed pane, a `chat_update` with the turns that are new or changed, looked
   for every second, and only when the file's size or time changed. While the phone follows the
   same pane with `chat`, that sends them instead. When the pane moves to another session, its
   newest page comes as `chat` again, with the new `session`; a followed pane's does too.

- A phone sends as `since` its newest turn, or the one before the oldest tool call it has still
  `running`, so that call's result comes too. A pane with no session yet waits for one.
- Sent again, `chats` adds the panes it names (a pane that came since); a pane that closes stops by
  itself. `{"type":"chats","follow":false}`, or the connection closing, stops them all.
- Older Akybas leave `chats` out of `welcome` and ignore the message; ask each pane's newest page
  with `conversation` there.

## Model, context and subagents

A Claude Code pane's model and how full its context is, as its status line shows them
("Opus 5.5 · 10%"), come in the pane list and on its chat stream:

```json
{ "id": "1-2", "name": "ABC-123", "model": "Opus 5.5", "context": 10 }
```

- `model` is the model's display name; `context` the context used, in whole percent (0–100). Each is
  left out when unknown, and both for Codex.
- They come from what Akyba's status line kept for the session (it's turned on in Settings); without
  it, the model is the transcript's last answer's (`claude-opus-5-5` → `Opus 5.5`) and `context` is
  left out. The pane list looks every 3 seconds.

`chat` carries `model`, `context` and `agents`, the subagents the conversation started; `chat_update`
carries each of them, whole, when it changed (`agents` replaces the list):

```json
"agents": [{ "id": "a7f", "type": "Explore", "description": "Find the badge", "status": "running",
             "steps": 1, "last": "Grep: Badge", "at": 1797100205 }]
```

- `status`: `running`, `ok` or `error` (the call that started it failed). `steps` counts its tool
  calls; `last` is its latest tool line or words, on one line; `at` its latest step's time. Running
  ones come first, then the newest. Finished ones stay.
- The `Task` turn that started a subagent has `"agent": "a7f"`.
- `{"type":"conversation","pane","agent":"a7f","before"?}` answers with that subagent's own
  conversation, a page like any other, with `"agent_id": "a7f"`. It's read from the session's
  `subagents/agent-a7f.jsonl`; an id that isn't one gets no turns.

## Machines

Another Mac's Akyba links to this one as a client of this same protocol: everything above works
for it as for a phone, over the same tailnet. It pairs with `kind`, and asks for stats while it shows
them. Phones may ask for stats too, to list several Macs.

`pair` takes `kind`: `phone` (the default) or `mac`. The Mac keeps it with the device and lists a
linked Mac apart from phones; nothing else changes. A linked Mac never sends `register_push`.

`welcome` says which Mac this is:

```json
{
  "type": "welcome",
  "mac": "Studio",
  "machine": {
    "id": "a1b2c3d4e5f60718",
    "model": "Mac mini",
    "os": "macOS 26.1"
  }
}
```

- A linked Mac answers `welcome` with `{"type":"machine","id","host"}`: its own id, so a Mac that's
  both linked to and allowed in is shown once, and its name on the tailnet, left out when it isn't on
  one, so a Mac that's only allowed in isn't offered a second time. It says them only there, never
  while asking to be let in; an Akyba before 0.7 doesn't say them, and passes over them.
- `id` is random, made once and kept in Akyba's data folder: two Macs called the same are still two.
  `model` and `os` are left out when unknown.

`{"type":"stats","watch":true}` asks for the Mac's stats: one at once, then every 2 seconds while
they move and every 10 while they don't. `watch:false`, or the connection closing, stops them.

```json
{
  "type": "stats",
  "cpu": 23,
  "cores": 10,
  "gpu": 31,
  "memory": {
    "used": 12400000000,
    "total": 32000000000,
    "pressure": "normal",
    "swap": { "used": 1400000000, "total": 2000000000 }
  },
  "network": { "in": 182000, "out": 40000 },
  "disk": { "free": 210000000000, "total": 1000000000000 },
  "disk_io": { "read": 2400000, "write": 512000 },
  "thermal": "nominal",
  "battery": {
    "percent": 84,
    "charging": true,
    "on_power": true,
    "minutes": 90
  },
  "uptime": 864000,
  "readings": [
    { "label": "CPU", "detail": "10 cores", "value": "23%", "meter": 23.0 },
    { "label": "GPU", "value": "31%", "meter": 31.0 },
    {
      "label": "Memory",
      "detail": "1.4 GB swap",
      "value": "12.4 GB of 32 GB",
      "meter": 38.8
    },
    {
      "label": "Disk",
      "detail": "210 GB free",
      "value": "1 TB",
      "meter": 79.0
    },
    { "label": "Disk activity", "value": "Read 2.4 MB/s   Write 512 KB/s" },
    { "label": "Network", "value": "↓ 182 KB/s   ↑ 40 KB/s" },
    {
      "label": "Battery",
      "detail": "Charging, 1 h 30 min to full",
      "value": "84%"
    },
    { "label": "Heat", "value": "Normal" }
  ]
}
```

- `cpu`: in use across all `cores`, in whole percent. `memory` in bytes, `used` as Activity Monitor's
  Memory Used. `network`: bytes a second in and out over every interface but loopback, since the
  last one. `disk`: the startup disk in bytes; `free` leaves out space macOS could purge.
  `uptime` in seconds.
- `gpu`: the busiest GPU's use, in whole percent. `memory.pressure` is the system's memory
  pressure, `normal`, `warn` or `critical`; `memory.swap` the swap in use of what macOS has set
  aside, left out while there's none. `disk_io`: bytes a second read from and written to every disk,
  since the last one.
- `battery` only on a Mac with one: `percent`, `charging`, `on_power` (plugged in, charging or
  not), and `minutes` to full while charging or to empty on battery, left out when macOS doesn't
  know yet.
- `readings` has every row the Mac will ever have from the first message on: one whose reading
  hasn't come yet says `–`, and a rate that needs two looks keeps the last known.
- `thermal` is macOS's thermal state: `nominal`, `fair`, `serious` (the Mac slows itself down) or
  `critical`. Exact temperatures need an administrator and aren't sent.
- A part that couldn't be read is left out.
- `readings` are the Mac's card in words, in the order it shows them: a `label`, a small `detail`
  (left out when empty), the `value`, a `meter` from 0 to 100 for a reading drawn with one, and a
  `level`, `warn` (orange) or `alarm` (red), left out when normal. A phone or Mac shows them as
  they come, so a reading a newer Mac adds shows without an update; a level it doesn't know shows
  as normal. A Mac too old to send them leaves them out, and they're worded from the numbers.

## A repo's files

Another Mac's Akyba shows this Mac's repos as its own (Machines): their trees, their files in its
editor, and their changes to stage or revert. A `root` is a repo's id from `panes`, or the folder
of one of that repo's panes (a worktree); every `path` and `dir` is relative to it. Paths are
resolved on this Mac, links included, and anything that leaves the root, or reaches into `.git`, is
refused. Only a device that was allowed (a Mac or a phone) is heard, the same trust as typing into
a terminal.

| Sends                                                | Akyba answers                                                                                                                                                                 |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `list_files` `{root, dir}`                           | `files` `{root, dir, entries, truncated}`: folders first, by name; each `{name, kind, state?, ignored?}`                                                                      |
| `read_file` `{root, path}`                           | `file_text` `{root, path, text, version}`, or `failed` (too big, not text, not there)                                                                                         |
| `write_file` `{root, path, text, version?, format?}` | `file_written` `{root, path, version, text?}`, or `failed` when the file changed since `version`                                                                              |
| `watch_files` `{root, watch}`                        | while watched, `files_changed` `{root, paths}` a moment after files change                                                                                                    |
| `file_op` `{root, op, path, to?}`                    | makes a file or folder, renames one, or moves one to the Trash; `failed` when it can't; watchers hear of it                                                                   |
| `stage` `{root, paths, on}`                          | stages (`on`) or unstages files (paths from the repository's top), then `git_state`                                                                                           |
| `revert` `{root, paths}`                             | throws away their uncommitted changes (ask the person first), then `git_state`                                                                                                |
| `git_state` `{root, branch?}`                        | `git_state` `{root, patch, changes, commits_past_base, branch_patch?, conflicts?}`; again by itself when watched files change                                                 |
| `hunk` `{root, op, patch}`                           | stages (`stage`), undoes (`revert`) or puts back (`reapply`) the one change `patch` holds, then `git_state`; `failed` first when git can't apply it because the file moved on |

- `kind` is `file` or `dir`; `state` is `added`, `modified`, `deleted`, `untracked` or `conflicted`
  (a folder: `modified` when something inside it changed); `ignored` when git ignores it. At most
  2,000 entries, `truncated` when there were more.
- `version` is the SHA-256 of the file's bytes, in hex. A save carries the version it was read at
  (none for a new file); if the file moved on since, nothing is written and `failed` says "It
  changed since you opened it", so an agent's edit is never overwritten.
- A file is opened as text up to 2 MB. With `format`, the repo's own formatter runs on the saved
  file, as format-on-save does here, and `text` comes back when it changed it.
- `op` is `new_file`, `new_folder`, `rename` (`to`: the new name, in the same folder) or `delete`.
- `git_state` is what the Mac's own Changes list reads, with `branch`, the branch checked out: `patch` the uncommitted unified diff,
  `changes` git's list (`{path, untracked, staged}`, `staged` being `no`, `partly` or `yes`),
  `commits_past_base` how far the branch is past its base, `branch_patch` the branch's whole diff
  when `branch` was asked, and `conflicts` (`{operation, said, files}`) while a merge or rebase is
  stopped on them, and `asked`: what the agents working there were asked that changed each file
  (`{path: [{prompt, at}]}`). Each patch is at most 4 MB, cut at a file, with `patch_truncated` or
  `branch_truncated` when it was.

## Another Mac's automations

A linked Mac shows this Mac's automations in its Automations, under this Mac's name, and edits
them as its own.

| Sends                            | Akyba answers                                                                             |
| -------------------------------- | ----------------------------------------------------------------------------------------- |
| `automation_book`                | `automation_book` `{book, described, open}`: every automation and its newest 20 runs each |
| `save_automation` `{automation}` | adds it, or replaces the one with its id; then `automation_book`                          |
| `delete_automation` `{id}`       | deletes it and its runs; then `automation_book`                                           |

`book` and `automation` are the Mac's own JSON, as it keeps them in `routines.json`
(`{routines: [{id, name, folder, prompt, schedule, on, agent, fresh_worktree?, account?}], runs,
checked}`), schedule included, so both Macs read it the same way. `described` is each automation's schedule in
the Mac's own words, by its id: a Mac that can't read a newer schedule's shape shows that,
read-only, and never saves the automation back. A schedule with a window is kept as
`{days, every, between: [from, until]}`, with no `at`, so a Mac from before windows reads it as such
a newer shape rather than as one that runs until midnight. `open` is the pane each one's last run still has
open, by its id. `run_automation` and
`pause_automation` work as for the phone.

## Another Mac's assistants

A linked Mac reads this Mac's assistants as the phone does, and gets `assistant_news`
`{assistant, kind, title, body}` as well, when one says something that can't wait (`urgent`, or
`action` for a call or a draft held for you), to notify with. It also edits them, and can have
one move to it.

| Sends                                                                           | Akyba answers                                                                                        |
| ------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `assistant_book`                                                                | `assistant_book` `{items: [{assistant, instructions, personality, length}], servers}`                |
| `save_assistant` `{assistant, instructions?, by_words?, personality?, length?}` | saves it, or makes it when it has no `id`; then `assistant_book`                                     |
| `delete_assistant` `{id}`                                                       | deletes it and everything it has; then `assistant_book`                                              |
| `fetch_assistant` `{id}`                                                        | the assistant, in `assistant_part`s                                                                  |
| `assistant_part` `{transfer, part, parts, data}`                                | once the last is here, `assistant_arrived` `{transfer}` or `assistant_refused` `{transfer, message}` |

`by_words` says that `instructions` are the person's words for the assistant to take in now, once, when they
press Save or Create, never as they type: it sets its jobs up from them and answers in its thread, and
a new one does nothing else. Without it they're only kept, and a new one has the digest and status in
`assistant`, as from a phone or Mac before jobs. What such a device doesn't know of a job (its words, the
server it waits for, a pause) is kept beside the settings, so what it saves loses none of it.

The phone uses the first two: it shows a summary of the settings, and pauses an assistant or has it
go on by saving the `assistant` it was just sent with `on` changed, every other field as it came
and without `instructions`, which then stay as they are.

`assistant` is the Mac's own JSON, as it keeps it in `assistant.json`, and `servers` the MCP
servers its agents have, each by the name an assistant's `servers` gives it, so both Macs read them
the same way.

`personality` is `{level, own?}`: `subtle`, `balanced`, `expressive` or `own`, and the person's text for
`own`, which stays when they go back to a level. Without it, how the assistant talks stays as it is.
`length` is `{level, own?}` the same way: `normal`, `short`, `shortest` or `own`, and the person's
words on length for `own`. Without it, how long its messages are stays as it is; a Mac from before
it sends none, which is `normal`.

An assistant moves whole: its thread, rules, memory, jobs, reminders, held actions and logs, but not its sessions,
which stay with the agent on the Mac it leaves (the new one is told the thread so far). It goes as
JSON in parts of at most 512 KB before base64, `data`, numbered from 0, in order. The Mac it
leaves pauses it, lets the turn under way finish, and deletes it only on `assistant_arrived`; on
`assistant_refused` it goes on there. When neither comes within three minutes it stays there,
paused, and says so in its thread, since it may be running on the other Mac. Either side sends the
parts: the Mac that has it, or the one that asked with `fetch_assistant`.

## Another Mac's usage

`{"type":"usage","watch":true}` asks for this Mac's plans: `usage` `{plans}` comes at once and
again whenever they change, until `watch` is false or the connection ends. Each plan is
`{agent, account, name?, also?, limits: [{label, percent, resets_at?}]}`: `account` is `main` for the
agent's own login, `name` tells accounts apart when there are several, `also` lists the ids of the
other accounts with the same login (left out when there are none, and by older Macs), `percent` is
0–100 and `resets_at` Unix seconds. The iPhone doesn't ask for it.

## Accounts

`panes` carries `accounts` when an agent has more than one on the Mac: by the agent's name, each
`{id, name, default?}`. `new_pane`, `start_named`, `start_ticket` and `start_pull_request` take
`account`, one of those ids, to start on it; without one, the agent starts on the Mac's default.
Each pane in `panes` carries `account` `{id, name}`, the account its agent runs on, when that agent
has more than one on the Mac; with one, it's left out.

When a pane's agent stopped at its account's limit, the pane carries `limit`
`{from, limit, resets?, to: [{id, name, new?}]}`: the account that ran out ("Work"), which limit in
words ("5-hour limit"), when it starts again, to follow "It resets" ("Friday at 02:00"), and who can
carry on: the agent's other accounts, then other agents, whose `id` is `codex/main`. `new` is true
for one that starts a new conversation and reads the folder's changes. `to` is empty when nobody can.
`{"type":"continue_on","pane":"3","account":"d4e5f6"}` carries on in a new pane with one of those
ids, as the Mac's Continue in does; the old pane stays as it was. Past 90% of a limit, and past 95%,
the pane carries `near_limit` instead, the same with `used`, the whole percent used.
`{"type":"limit_not_now","pane":"3"}` puts either away, as the Mac's Not now does.

At the limit itself, the Mac may go on in another account by itself, in the same pane: its `account`
changes. Until somebody at the Mac has seen that, the pane carries a `limit` with nobody in `to` whose
words say it: `from` "Main" and `limit` "weekly limit. Continued in Work", which reads "Main hit its
weekly limit. Continued in Work." as a phone puts them together; `limit_not_now` takes it away. Phones
that aren't here get one push for all the panes that moved together, of the kind `failed`, its sealed
title and words saying the same; its pane is the first of them.

## Best of N

`{"type":"start_attempts","repo":"/code/acme-api","task":"Add retries","agents":["claude","codex"]}`
starts an attempt at the task for each agent named, each in a worktree of its own, as the Mac's
Best of N does. `attempts` `{repo}` answers `attempts` `{repo, groups}`: each group's `stem` and its
attempts (`[number, {path, branch, main, missing}]`), and what each changed since they began
(`outcomes`: `{files: [{path, added, removed}], commits}`, in the same order).
`keep_attempt` `{repo, stem, number}` keeps that attempt and archives its group's others.
