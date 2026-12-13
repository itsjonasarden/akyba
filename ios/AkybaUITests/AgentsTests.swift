import XCTest

/// The phone's half of `pnpm agents-test --phone`: the same scenarios as the Mac's runner, done
/// through the app's screens against a spike Akyba the runner started. It reads the port, the repo
/// and the agent from the environment (`AKYBA_TEST_PORT`, `AKYBA_TEST_AGENT`, given to the test
/// runner as `TEST_RUNNER_…`) and prints one line per scenario for the runner's table:
/// `AGENTS-TEST <agent> <scenario> pass|fail|unsupported <why>`. A failure in one scenario doesn't
/// stop the rest.
final class AgentsTests: XCTestCase {
    private var app: XCUIApplication!
    private var agent = "claude"
    private var failed = false

    override func setUp() {
        continueAfterFailure = true
        let env = ProcessInfo.processInfo.environment
        agent = env["AKYBA_TEST_AGENT"] ?? "claude"
        app = XCUIApplication()
        app.launchArguments = ["-akybaAddMac", "[::1]:\(env["AKYBA_TEST_PORT"] ?? "7377")", "-akybaOpenMac", "YES", "-akybaDefaultAgent", agent]
        app.launch()
    }

    func testScenarios() {
        run("start") { try start() }
        run("idle") { try wait(for: app.textFields["composer"], seconds: 90, "the message box") }
        run("reply") {
            try send("Reply with only the word READY")
            try waitForText("READY", seconds: 180)
        }
        run("permission") {
            try send("Create hello.txt containing exactly: hi")
            let answer = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'answer-'")).firstMatch
            guard answer.waitForExistence(timeout: 120) else { throw Skip.unsupported("no permission question came; the agent may write without asking") }
            answer.tap()
            try waitForText("hello.txt", seconds: 120)
        }
        run("message") {
            try send("Run the shell command: sleep 15, then reply DONE")
            sleep(4)
            try send("Also include the word BANANA")
            try waitForText("Also include the word BANANA", seconds: 60)
            try waitForText("BANANA", seconds: 180, inAgentWords: true)
        }
        run("conversation") {
            try waitForText("hello.txt", seconds: 10)
            guard app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'Write' OR label BEGINSWITH 'Edit' OR label BEGINSWITH 'Bash'")).firstMatch.exists else {
                throw Failure("no tool step in the conversation")
            }
        }
        run("subagent") {
            if agent == "codex" { throw Skip.unsupported("Codex starts no subagents") }
            try send("Use a subagent to count the files in src and reply with the number")
            try wait(for: app.buttons["subagent"], seconds: 240, "a subagent card")
            app.buttons["subagent"].firstMatch.tap()
            sleep(3)
            app.swipeDown(velocity: .fast)
        }
        run("picture") { throw Skip.unsupported("the photo picker and drag and drop can't be driven by UI tests; the Mac runner sends the picture") }
        run("ticket") {
            app.buttons["Back"].firstMatch.tap()
            let plus = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'New in'")).firstMatch
            try wait(for: plus, seconds: 30, "a repo's +")
            plus.tap()
            app.buttons["From a ticket"].tap()
            let ticket = app.buttons.containing(NSPredicate(format: "label CONTAINS 'ABC-224'")).firstMatch
            try wait(for: ticket, seconds: 30, "ticket ABC-224")
            ticket.tap()
            try wait(for: app.textFields["composer"], seconds: 90, "the ticket's new pane")
        }
    }

    // MARK: Steps

    private func start() throws {
        let plus = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'New in'")).firstMatch
        try wait(for: plus, seconds: 60, "a repo's +")
        plus.tap()
        let row = app.buttons["New agent"]
        try wait(for: row, seconds: 10, "New agent in the + menu")
        row.tap()
        // A trust question first, when the agent asks one for a folder it hasn't seen.
        let trust = app.buttons["answer-1"]
        if trust.waitForExistence(timeout: 20) { trust.tap() }
    }

    private func send(_ text: String) throws {
        let box = app.textFields["composer"]
        try wait(for: box, seconds: 30, "the message box")
        box.tap()
        box.typeText(text)
        app.buttons["send"].tap()
    }

    private func wait(for element: XCUIElement, seconds: Double, _ what: String) throws {
        guard element.firstMatch.waitForExistence(timeout: seconds) else { throw Failure("no \(what) after \(Int(seconds)) s") }
    }

    private func waitForText(_ text: String, seconds: Double, inAgentWords: Bool = false) throws {
        let found = app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", text))
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if found.count > (inAgentWords ? 1 : 0) { return }
            sleep(2)
        }
        throw Failure("“\(text)” didn't show in \(Int(seconds)) s")
    }

    // MARK: Results

    private struct Failure: Error { let why: String; init(_ why: String) { self.why = why } }
    private enum Skip: Error { case unsupported(String) }

    private func run(_ scenario: String, _ body: () throws -> Void) {
        do {
            try body()
            print("AGENTS-TEST \(agent) \(scenario) pass")
        } catch Skip.unsupported(let why) {
            print("AGENTS-TEST \(agent) \(scenario) unsupported \(why)")
        } catch let failure as Failure {
            print("AGENTS-TEST \(agent) \(scenario) fail \(failure.why)")
            add(XCTAttachment(screenshot: app.screenshot()))
            XCTFail("\(scenario): \(failure.why)")
        } catch {
            print("AGENTS-TEST \(agent) \(scenario) fail \(error)")
            XCTFail("\(scenario): \(error)")
        }
    }
}
