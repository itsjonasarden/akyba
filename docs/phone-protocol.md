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

## Pairing

Until a phone shows a good token, Akyba hears only `hello` and `pair`, and answers anything else
with `unpaired`. Binary frames are ignored.

| Phone sends                | Akyba answers                                                                 |
| -------------------------- | ----------------------------------------------------------------------------- |
| `{"type":"hello","token"}` | `welcome` then `panes`, or `unpaired` when the token isn't known              |
| `{"type":"pair","name"}`   | asks the person at the Mac; then `paired` + `welcome` + `panes`, or `refused` |

- `paired` carries `token` (64 hex characters). Keep it in the Keychain and send it in `hello`
  every time. The Mac keeps only its hash.
- `welcome` carries `mac`, the Mac's name.
- One phone asks at a time; another asking meanwhile gets `failed`.
- Removing the phone on the Mac closes its connection; its token then gets `unpaired`.

## The panes

`panes` comes after `welcome`, after `list`, and again whenever anything in it changes:

```json
{
  "type": "panes",
  "repos": [{ "id": "/code/acme-web", "name": "acme-web" }],
  "panes": [
    {
      "id": "4294967297-2",
      "repo": "/code/acme-web",
      "name": "ABC-123",
      "state": "needs_you",
      "agent": "claude",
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
  ]
}
```

- `state`: `shell`, `idle`, `working`, `needs_you`, `your_turn` or `error`.
- `agent`: `claude`, `codex` or `null`. `waiting` is `null` unless the agent waits; its `kind` is
  `permission`, `question`, `done` or `failed`.
- In `details`, each part is left out when there's none. `pull_request.state` is `open`, `draft`,
  `merged` or `closed`; `checks` (on the pull request and each run) is `passed`, `running` or
  `failed`; a preview has a `url` once it deployed.

## A pane, live

| Phone sends                   | What happens                                                                   |
| ----------------------------- | ------------------------------------------------------------------------------ |
| `attach` `{pane, cols, rows}` | the pane takes the phone's size; `attached`, then the screen, then live output |
| `resize` `{pane, cols, rows}` | the pane takes the new size (turned, keyboard shown, back in front)            |
| `release` `{pane}`            | the phone went to the background: the pane has the Mac's size again            |
| `detach` `{pane}`             | no more output; the Mac's size again                                           |
| binary frame                  | typed into a pane the phone has attached                                       |
| `paste` `{pane, text}`        | pasted, as a bracketed paste when the program asked for one                    |

- `attached` carries `cols`, `rows` and `yours`, then one binary frame that draws the whole
  screen and scrollback (it starts with a reset), then output as it comes.
- `resized` `{pane, cols, rows, yours}` says the terminal changed size; output after it is drawn at
  the new size. `yours` is false once the pane isn't sized for this phone any more.
- `closed` `{pane}`: the pane closed, or never was.
- **Who sets the size:** a phone with a pane open and in front sets it, even while someone types at
  the Mac. Send `release` when the app leaves the front and `resize` when it comes back.

## Doing things

| Phone sends                          | What happens                                                                                    |
| ------------------------------------ | ----------------------------------------------------------------------------------------------- |
| `answer` `{pane, allow}`             | allows or refuses the agent's permission, with the agent's own keys                             |
| `choose` `{pane, key}`               | picks one of the answers the agent shows (`waiting.choices`), by its key                        |
| `fix_ci` `{pane}`                    | sends the pull request's failed checks to the pane's agent                                      |
| `send_review_comments` `{pane}`      | sends the open review comments to the pane's agent                                              |
| `send_check_failure` `{pane, check}` | sends a failed check run to the pane's agent                                                    |
| `new_pane` `{repo, agent}`           | opens a pane in that repo (`agent`: `claude`, `codex` or `null` for a shell); `opened` `{pane}` |

## Pushes

While the app isn't open, the Mac reaches the phone through Akyba's relay (`relay/`) and Apple.

| Phone sends                                                   | What happens                                                                                                |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `register_push` `{device?, activity?, activity_start?, key?}` | the relay's handles and the push key, kept for the phone; a field left out stays, an empty one is forgotten |
| `away`                                                        | the app went to the background: push to it from now on                                                      |
| `here`                                                        | the app is in front again                                                                                   |

- A handle comes from the relay's `POST /register` `{token, environment, kind}` (`kind`: `device`,
  `activity` or `activity-start`); it's the push token sealed with the relay's secret.
- `key`: 32 random bytes, base64, the same for every Mac. Notifications carry `sealed`: the
  words (`{pane, kind, title, body}`) sealed with it, AES-256-GCM, nonce + ciphertext + tag in
  base64 (CryptoKit's `SealedBox(combined:)`). What Apple shows otherwise is only "An agent needs
  you." (or is done, or failed). `pane` and `kind` are in the clear.
- The Live Activity's `content-state` is `{needsYou, working, yourTurn, focus: {paneID, name, text,
needsYou}}`, sent at once when something newly needs you, else at most every 10 seconds.

`waiting.choices` is the list of answers the agent shows on its screen while it asks (a permission or a question), each `{key, label}` in its own words and order, as Claude Code and Codex number them; `choose` with its key types it. Without it, `answer` allows or refuses.

Anything that can't be done gets `failed` `{message}`, in words to show the person ("It isn't
asking for permission any more.").
