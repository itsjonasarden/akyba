import Foundation

/// What the demo Mac's agents work on, one task each, so a pane's conversation, its changes and its
/// question are about the same thing.
nonisolated struct DemoWork: Sendable {
    /// What the person asked before, and the agent's answers: the start of the conversation.
    let earlier: [(asked: String, answer: String)]
    /// What the person asked for.
    let asked: String
    /// What the agent read and searched first.
    let file: String
    let search: String
    let test: String
    /// What it found, and its plan.
    let found: String
    /// The change in `file`, and that file as it is after it.
    let diff: [Conversation.Turn.DiffLine]
    let source: String
    /// The command its tests run with, and how it went the first time.
    let command: String
    let failure: String
    /// What the subagent it started looks for, where, and what it was asked.
    let check: String
    let checkSearch: String
    let checkAsked: String
    /// How it ends, when it's done.
    let done: String

    static func of(_ pane: String) -> DemoWork {
        switch pane {
        case "demo-2": login
        case "demo-3": react
        default: uploads
        }
    }

    static let uploads = DemoWork(
        earlier: [
            ("What happens to an upload when the app is closed?", "It stops. Uploads run in the page, so closing it ends them:\n\n- the file in flight is lost\n- the ones waiting are kept in the list\n- nothing tells the person which ones failed"),
            ("Which tests cover uploads today?", "Two, in `tests/upload.test.ts`: one sends a small file, one a large one. Neither drops the connection, so nothing checks what happens then."),
            ("How do uploads reach the server?", "`upload()` in `src/upload.ts` hands each file to `send()` in `src/connection.ts`, one request per file. Nothing is kept or tried again: a dropped connection loses the file."),
        ],
        asked: "Uploads stop when the connection drops. Can you make them try again, and add a test?",
        file: "src/upload.ts",
        search: "Grep \"send(\" in src",
        test: "tests/upload.test.ts",
        found: "Found it. `upload()` sends the file **once** and gives up when the connection drops:\n\n```ts\nreturn send(file)\n```\n\nThe plan:\n\n1. Try three times in `upload()`.\n2. Then show an error.\n3. Add a test for both.",
        diff: [
            .init(kind: .context, text: "export async function upload(file: File) {"),
            .init(kind: .removed, text: "  return send(file)"),
            .init(kind: .added, text: "  for (let tries = 0; tries < 3; tries++) {"),
            .init(kind: .added, text: "    try { return await send(file) } catch {}"),
            .init(kind: .added, text: "  }"),
            .init(kind: .added, text: "  throw new Error('The upload failed')"),
            .init(kind: .context, text: "}"),
        ],
        source: """
        import { send } from './connection'

        export async function upload(file: File) {
          for (let tries = 0; tries < 3; tries++) {
            try { return await send(file) } catch {}
          }
          throw new Error('The upload failed')
        }

        """,
        command: "pnpm test uploads",
        failure: "FAIL tests/upload.test.ts\n  ✕ shows an error after three tries (4 ms)\n    Expected: 3\n    Received: 2",
        check: "Check other calls for the same problem",
        checkSearch: "Grep \"send(\" in src/profile",
        checkAsked: "Look through src for other calls that give up when the connection drops. Report file and line; don't edit.",
        done: "## Done\n\nAn upload is now tried **three times** before it shows an error. The test covers both, and the suite passes. See [the preview](http://localhost:5173/upload)."
    )

    static let login = DemoWork(
        earlier: [
            ("Where is the session saved after signing in?", "In `src/session.ts`, in two steps:\n\n1. The server answers with a token.\n2. `session.save()` writes it to storage, a moment later.\n\nAnything that reads the page between the two sees no session yet."),
            ("How long does the test suite take on main?", "About four minutes. The browser tests are most of it: **signs in** alone runs for 40 seconds, since it starts a fresh session each time."),
            ("Which tests failed on main this week?", "Only one: **signs in**, in `tests/login.test.ts`. It failed 6 of 31 runs, never twice in a row, so it looks flaky rather than broken."),
        ],
        asked: "The login test fails about one time in five. Can you find out why and fix it?",
        file: "tests/login.test.ts",
        search: "Grep \"page.url()\" in tests",
        test: "src/login.ts",
        found: "Found it. The test looks at the page **before** the session is saved:\n\n```ts\nexpect(page.url()).toBe('/home')\n```\n\nThe plan:\n\n1. Wait for the session in the test.\n2. Run it fifty times.\n3. Look for the same mistake elsewhere.",
        diff: [
            .init(kind: .context, text: "test('signs in', async ({ page }) => {"),
            .init(kind: .removed, text: "  expect(page.url()).toBe('/home')"),
            .init(kind: .added, text: "  await session.saved()"),
            .init(kind: .added, text: "  await page.waitForURL('/home')"),
            .init(kind: .added, text: ""),
            .init(kind: .added, text: "  expect(await session.user()).toBe('sam')"),
            .init(kind: .context, text: "})"),
        ],
        source: """
        import { session } from './session'

        test('signs in', async ({ page }) => {
          await session.saved()
          await page.waitForURL('/home')

          expect(await session.user()).toBe('sam')
        })

        """,
        command: "pnpm test login",
        failure: "FAIL tests/login.test.ts\n  ✕ signs in (2 of 50 runs)\n    Expected: /home\n    Received: /login",
        check: "Check other tests for the same mistake",
        checkSearch: "Grep \"page.url()\" in tests",
        checkAsked: "Look through tests for others that look at the page before the session is saved. Report file and line; don't edit.",
        done: ""
    )

    static let react = DemoWork(
        earlier: [
            ("What uses React most in the app?", "Three places:\n\n- the settings pages, with 24 components\n- the upload list\n- the sign-in form, where `Field` lives\n\nOnly `Field` does anything React 19 changes."),
            ("Which React version are we on?", "React 18.3, with `react-dom` 18.3. The last upgrade was in March; the lockfile pins both."),
            ("What would break if we moved to React 19?", "Little. The app uses no legacy context or string refs. `Field` wraps its input in `forwardRef`, which React 19 no longer needs, and the tests use `@testing-library/react` 16, which supports it."),
        ],
        asked: "Upgrade to React 19, and keep the tests passing.",
        file: "src/Field.tsx",
        search: "Grep \"forwardRef\" in src",
        test: "tests/Field.test.tsx",
        found: "Only `Field` is in the way. In React 19 a `ref` is a **normal prop**:\n\n```tsx\nfunction Field({ ref, ...props })\n```\n\nThe plan:\n\n1. Update `react` and `react-dom`.\n2. Drop `forwardRef` in `Field`.\n3. Run the suite.",
        diff: [
            .init(kind: .context, text: "import type { FieldProps } from './types'"),
            .init(kind: .removed, text: "export const Field = forwardRef(Input)"),
            .init(kind: .added, text: ""),
            .init(kind: .added, text: "export function Field({ ref, ...props }: FieldProps) {"),
            .init(kind: .added, text: "  return <input ref={ref} {...props} />"),
            .init(kind: .added, text: "}"),
        ],
        source: """
        import type { FieldProps } from './types'

        export function Field({ ref, ...props }: FieldProps) {
          return <input ref={ref} {...props} />
        }

        """,
        command: "pnpm test",
        failure: "FAIL tests/Field.test.tsx\n  ✕ takes the cursor when asked (4 ms)\n    Expected: focused\n    Received: null",
        check: "Check other components for forwardRef",
        checkSearch: "Grep \"forwardRef\" in src/settings",
        checkAsked: "Look through src for other components that use forwardRef. Report file and line; don't edit.",
        done: "## Done\n\nReact 19 is in, and **forwardRef** is gone. All 41 tests pass. See [the preview](http://localhost:5173/)."
    )
}

nonisolated extension DemoWork {
    /// A pane's conversation, as an agent writes one: with a test still to run when it asks whether
    /// it may (`asking`), at work, or done.
    func conversation(in pane: String, asking: Bool) -> Conversation {
        func turn(_ id: String, _ who: Conversation.Turn.Who, _ text: String, tool: String? = nil, path: String? = nil, added: Int? = nil, removed: Int? = nil, status: Conversation.Turn.Status? = .ok, output: String? = nil) -> Conversation.Turn {
            var turn = Conversation.Turn(id: id, who: who, text: text)
            turn.tool = tool
            turn.title = who == .tool ? text : nil
            turn.path = path
            turn.added = added
            turn.removed = removed
            turn.status = who == .tool ? status : nil
            turn.output = output
            return turn
        }
        var change = turn("t4", .tool, "Edit \(file)", tool: "Edit", path: file, added: 4, removed: 1)
        change.diff = diff
        var subagent = turn("t9", .tool, "Task: \(check)", tool: "Task", status: .running)
        subagent.subagent = "sa1"
        var turns = earlier.enumerated().flatMap { index, pair in
            [turn("u0-\(index)", .you, pair.asked), turn("a0-\(index)", .agent, pair.answer)]
        } + [
            turn("u1", .you, asked),
            turn("t1", .tool, "Read \(file)", tool: "Read", path: file),
            turn("t2", .tool, search, tool: "Grep"),
            turn("t3", .tool, "Read \(test)", tool: "Read", path: test),
            turn("a1", .agent, found),
            change,
            turn("t5", .tool, "Edit \(test)", tool: "Edit", path: test, added: 18, removed: 0),
        ]
        if asking {
            turns += [subagent, turn("a2", .agent, "Both are written. I'd like to run the tests before I go on.")]
        } else {
            turns += [
                turn("t6", .tool, command, tool: "Bash", status: .error, output: failure),
                turn("t7", .tool, "Edit \(file)", tool: "Edit", path: file, added: 1, removed: 1),
                turn("t8", .tool, command, tool: "Bash", status: done.isEmpty ? .running : .ok),
                subagent,
            ]
            if !done.isEmpty { turns.append(turn("a2", .agent, done)) }
        }
        var chat = Conversation(pane: pane, agent: .claude, turns: turns, earlier: nil, truncatedTurns: [])
        chat.agents = [Subagent(id: "sa1", type: "Explore", description: check, status: .running, steps: 7, last: checkSearch)]
        return chat
    }

    /// What its subagent did.
    func subagent(_ id: String, in pane: String) -> Conversation {
        func tool(_ id: String, _ text: String, _ name: String, status: Conversation.Turn.Status = .ok) -> Conversation.Turn {
            var turn = Conversation.Turn(id: id, who: .tool, text: text)
            turn.tool = name
            turn.title = text
            turn.status = status
            return turn
        }
        var page = Conversation(pane: pane, agent: .claude, turns: [
            Conversation.Turn(id: "s0", who: .you, text: checkAsked),
            tool("s1", "Glob src/**/*.ts", "Glob"),
            tool("s2", "Read \(file)", "Read"),
            tool("s3", checkSearch, "Grep", status: .running),
        ], earlier: nil, truncatedTurns: [])
        page.agentID = id
        return page
    }
}
