# What each agent can show, and how a conversation shows it

Claude Code, Codex and Antigravity each draw screens of their own besides their answers: menus,
prompts, pickers. In a pane showing its conversation, Akyba reads each one from the agent's screen
(`akyba_core::agents::choices`) and what its hooks said (`akyba_core::agents::waiting`), and shows it one of three
ways, the same for all three agents:

- **Choice card**: under the conversation, the agent's own answers in its words, one per row, picked
  with a click or ↑, ↓ and Return.
- **Screen in place**: the agent's screen itself, live, inside the conversation, taking keys and
  clicks once clicked into; it folds into a one-line step when the agent moves on.
- **Step** or **nothing**: shown as a line among the steps, or not asked at all.

`akyba_core::agents::conversation::ask_for` decides; each row has a test there with the screen as the
agent draws it (`tests::screens`). Rows marked _not captured_ are read the same way as the others but
haven't been checked against that agent's real screen yet.

| Screen                                  | Agents                                                                | How Akyba knows                                                       | How the conversation shows it                               |
| --------------------------------------- | --------------------------------------------------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------- |
| Permission to run a tool or edit a file | Claude Code, Codex, Antigravity                                       | Its hook says it waits for a permission; the answers are on screen    | Choice card with its answers (Yes and No if none read)      |
| A question the agent asks               | Claude Code, Codex, Antigravity                                       | Its hook, or a selector with a cursor on screen                       | Choice card; one without answers is answered in the box     |
| Trust this folder                       | Claude Code, Codex; Antigravity _not captured_                        | A numbered or unnumbered selector with "Enter to confirm"             | Choice card                                                 |
| Pick a model (`/model`)                 | Claude Code, Codex (then its reasoning level), Antigravity            | A selector on screen while the agent waits for a message              | Choice card                                                 |
| Pick a session (`/resume`)              | Claude Code, Codex; Antigravity _not captured_                        | An unnumbered list with a cursor and "Enter to select"                | Choice card                                                 |
| Log in: pick a method                   | Claude Code, Codex (Sign in with ChatGPT); Antigravity _not captured_ | A numbered selector                                                   | Choice card                                                 |
| Log in: a page or code to paste         | Claude Code, Codex, Antigravity                                       | It needs you and nothing on screen can be read as answers             | Screen in place                                             |
| Update available                        | Codex; Claude Code updates itself; Antigravity _not captured_         | A numbered selector                                                   | Choice card                                                 |
| Plan limit reached                      | Claude Code (what to do now); Codex, Antigravity in words             | A selector; the plan's limits strip over the pane says when it resets | Choice card, under the pane's limit strip                   |
| Plan mode, auto-accept                  | Claude Code (Shift-Tab cycles it); Codex's approval modes             | Its footer line, never a selector                                     | Nothing asked; Shift-Tab in the empty message box cycles it |
| A failed turn                           | Claude Code, Codex, Antigravity                                       | Its hook says the turn failed                                         | Card with what went wrong and Try again                     |
| A numbered list in an answer            | Claude Code, Codex, Antigravity                                       | No selector cursor on it                                              | Part of the answer, never a question                        |
| Any other menu with a cursor            | Claude Code, Codex, Antigravity                                       | A selector with a cursor                                              | Choice card                                                 |
| A full-screen view nothing can read     | Claude Code, Codex, Antigravity                                       | It needs you and nothing on screen can be read as answers             | Screen in place                                             |

`pnpm agents-test` checks the ones an agent can be driven into without spending a login or a limit:
`permission` and `picker` (a `/model` picker, closed on the model already in use). Trusting the
test's folder happens in `start`.
