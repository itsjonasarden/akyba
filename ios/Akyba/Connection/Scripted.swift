import Foundation

/// What a script asks for at launch, for screenshots of what only a tap, a real Mac or a real limit
/// shows: `-akybaDemoMac YES` adds the demo Mac, `-akybaFakeTickets YES` gives it issues,
/// `-akybaFakeLimit near|hit` has its first pane's account nearly or wholly used up,
/// `-akybaTourStop 3` starts the tour at its third card. `-akybaFakeMac` has the demo Mac wait to be
/// allowed, refuse, drop, stay out of reach, or hold nothing, only repositories, or more than fits
/// (`waiting|refused|offline|unreachable|empty|quiet|many`), `-akybaFakeSimulator YES` runs a
/// simulator on it, `-akybaExpandStep t4` opens that step of its conversation, and
/// `-akybaFakeTailnet starting|login|approval|alone|running|failed` stands in for Tailscale, which
/// then never starts. `-akybaAskNothing YES` leaves out iOS's question about notifications, which no
/// script can answer, `-akybaDraft "words"` writes them in a pane's message box,
/// `-akybaFakeTickets` and `-akybaFakePullRequests loading|empty|failed` have those lists be so (and
/// `-akybaFakePullRequests YES` unfolds them), `-akybaShowPicture YES` opens a picture,
/// `-akybaShowPage <url>` a page, and `-akybaShowNotice YES` says where messages go, as before the first one to a
/// real Mac.
///
/// What opens by itself: `-akybaAddMac host:port` adds that Mac when there is none, `-akybaOpenMac YES`
/// opens the first one and `-akybaOpenPane 1` its second pane, `-akybaOpen settings|addMac` opens a
/// screen, `-akybaShowMenu` a menu or a sheet (`new|more|name|stats|tickets|automations|remove` on a
/// Mac, `pane|switch|limit|agents` in a pane), `-akybaOpenSimulator YES` the Mac's simulator,
/// `-akybaShowCommands YES` a pane's commands, `-akybaShowAttachments YES` attachments of each kind and
/// stage, and `-akybaShowAgent <id>` that subagent's conversation. `-akybaFakeWaiting YES` has a real
/// Mac's first pane ask for a permission, `-akybaFakeChat YES` gives its panes a made-up
/// conversation, and `-akybaDefaultAgent codex` starts that agent from New agent, for the agents test.
///
/// Debug builds only: a release has none. Every switch is read here, through `word`;
/// `scripts/ios-switches.test.mjs` fails when one is read anywhere else.
nonisolated enum Scripted {
    /// How the demo Mac behaves instead of as usual.
    enum Mac: String {
        case waiting, refused, offline, unreachable, empty, quiet, many
    }

    /// Where Tailscale is, instead of asking it.
    enum Tailnet: String {
        case starting, login, approval, alone, running, failed
    }

    /// A list still being read, empty, or that couldn't be read.
    enum Reading: String {
        case loading, empty, failed
    }

    static var demoMac: Bool { word("akybaDemoMac") == "YES" }
    static var asksNothing: Bool { word("akybaAskNothing") == "YES" }
    static var notice: Bool { word("akybaShowNotice") == "YES" }
    static var draft: String? { word("akybaDraft") }
    /// A pane link to follow a few seconds after launch, as a notification's tap does.
    static var link: URL? { word("akybaOpenLink").flatMap(URL.init(string:)) }
    /// How many seconds the demo Mac takes to send a conversation, as a long session's can.
    static var slowChat: Int? { word("akybaSlowChat").flatMap(Int.init) }
    /// How far a repo's last group is lifted towards the top, as a finger carrying it would.
    static var liftsGroup: CGFloat? { word("akybaLiftGroup").flatMap(Double.init).map { CGFloat($0) } }
    static var tickets: Bool { word("akybaFakeTickets") != nil }
    /// How reading the issues and the pull requests goes, instead of well.
    static var ticketsRead: Reading? { word("akybaFakeTickets").flatMap(Reading.init(rawValue:)) }
    static var pullRequestsRead: Reading? { word("akybaFakePullRequests").flatMap(Reading.init(rawValue:)) }
    static var unfoldsPullRequests: Bool { word("akybaFakePullRequests") != nil }
    static var picture: Bool { word("akybaShowPicture") == "YES" }
    static var page: URL? { word("akybaShowPage").flatMap(URL.init(string:)) }
    static var simulator: Bool { word("akybaFakeSimulator") == "YES" }
    static var limit: String? { word("akybaFakeLimit") }
    static var mac: Mac? { word("akybaFakeMac").flatMap(Mac.init(rawValue:)) }
    static var tailnet: Tailnet? { word("akybaFakeTailnet").flatMap(Tailnet.init(rawValue:)) }
    /// The conversation's step that shows its output or its diff from the start.
    static var expandedStep: String? { word("akybaExpandStep") }
    /// The tour's first card, from 0.
    static var tourStop: Int { max((word("akybaTourStop").flatMap(Int.init) ?? 1) - 1, 0) }

    static var addedMac: String? { word("akybaAddMac") }
    static var opensMac: Bool { word("akybaOpenMac") == "YES" }
    static var screen: String? { word("akybaOpen") }
    /// The pane to open, by its place in the list, from 0.
    static var openPane: Int? { word("akybaOpenPane").flatMap(Int.init) }
    static var menu: String? { word("akybaShowMenu") }
    static var opensSimulator: Bool { word("akybaOpenSimulator") == "YES" }
    static var showsCommands: Bool { word("akybaShowCommands") == "YES" }
    static var showsAttachments: Bool { word("akybaShowAttachments") == "YES" }
    static var subagent: String? { word("akybaShowAgent") }
    static var waiting: Bool { word("akybaFakeWaiting") == "YES" }
    static var chat: Bool { word("akybaFakeChat") == "YES" }
    static var defaultAgent: Agent? { word("akybaDefaultAgent").flatMap(Agent.init(rawValue:)) }

    private static func word(_ name: String) -> String? {
        #if DEBUG
        UserDefaults.standard.string(forKey: name)
        #else
        nil
        #endif
    }
}

#if DEBUG
import Synchronization
import UIKit

/// What the demo Mac holds for `-akybaFakeMac many`: long names, a dozen panes in every state, counts
/// of two digits, each question an agent can ask; and the simulator it runs when asked for one.
nonisolated enum ScriptedMac {
    /// Whether the demo Mac already went away once (`-akybaFakeMac offline`): it stays away.
    private static let away = Mutex(false)
    static var wentAway: Bool { away.withLock { $0 } }
    static func goAway() { away.withLock { $0 = true } }

    static var repos: [[String: Any]] { [
        ["id": "/demo/acme-web", "name": "acme-web-storefront-and-customer-portal", "tracker": "Linear", "pull_requests": true, "groups": [
            ["id": "/demo/acme-web/sign-in", "name": "Sign-in, sessions and everything about accounts"],
            ["id": "/demo/acme-web/empty", "name": "Nothing here yet"],
        ]],
        ["id": "/demo/acme-api", "name": "acme-api", "pull_requests": true, "groups": [["id": "/demo/acme-api/jobs", "name": "Background jobs"]]],
        ["id": "/demo/acme-docs", "name": "acme-docs"],
    ] }

    static func panes() -> [[String: Any]] {
        let link = "https://example.com"
        let work: [String: Any] = [
            "ticket": ["key": "ABC-123", "title": "Retry failed uploads", "status": "Waiting for the design review", "status_color": "#4194f6", "url": link],
            "pull_request": ["number": 12166, "title": "Retry failed uploads", "url": link, "state": "open", "checks": "failed", "failed": ["test", "lint"], "preview": ["name": "acme-web", "url": link]],
            "review_comments": 12,
            "checks": [["name": "test", "state": "failed"], ["name": "lint", "state": "failed"]],
        ]
        var panes: [[String: Any]] = [
            pane(1, "Retry failed uploads of photos, videos and large documents", "needs_you", waiting: ["kind": "question", "text": "How should an upload go on when the connection comes back after the app was closed?", "choices": [
                ["key": "1", "label": "From where it stopped, without asking"],
                ["key": "2", "label": "From the start, with a line that says why it starts again"],
                ["key": "3", "label": "Something else"],
            ]], details: work),
            pane(2, "Remember the chosen theme", "needs_you", waiting: ["kind": "question", "text": "Should the theme be remembered per person or per browser?", "choices": [[String: Any]]()]),
            pane(3, "Upgrade to React 19", "error", waiting: ["kind": "failed", "text": "The connection to the model was lost."]),
            pane(4, "Faster search on the start page", "your_turn", waiting: ["kind": "done", "text": "Results show while you type now, also when there are thousands of them."], details: ["review_comments": 3]),
        ]
        for number in 5...15 { panes.append(pane(number, "Task \(number)", "working", group: "/demo/acme-web/sign-in")) }
        panes.append(pane(16, "Nightly clean-up", "idle", repo: "/demo/acme-api", group: "/demo/acme-api/jobs"))
        return panes
    }

    /// An agent's commands, from each place they come from.
    static func commands(in pane: String) -> SlashCommands? {
        let json = #"{"pane":"\#(pane)","commands":[{"name":"/compact","description":"Clear the conversation but keep a summary in context","source":"builtin"},{"name":"/plan","description":"Plan before making changes","source":"builtin"},{"name":"/review","description":"Review a pull request","source":"builtin"},{"name":"/model","description":"Set the model","source":"builtin"},{"name":"/start","description":"Start work on a ticket","source":"project"},{"name":"/ship","description":"Commit, push and open a pull request","source":"user"},{"name":"/standup","description":"(team-notes) Write a standup update","source":"plugin"}]}"#
        return try? JSONDecoder().decode(SlashCommands.self, from: Data(json.utf8))
    }

    /// A made-up phone's screen, plain enough to be nobody's app.
    static var simulator: [String: Any] { ["udid": "demo-sim", "name": "iPhone 17 Pro", "runtime": "iOS 26.3", "width": 402, "height": 874, "pane": "demo-2"] }

    static func simulatorFrame() -> Data? {
        let size = CGSize(width: 402, height: 874)
        return UIGraphicsImageRenderer(size: size).image { context in
            UIColor(white: 0.97, alpha: 1).setFill()
            context.fill(CGRect(origin: .zero, size: size))
            "Uploads".draw(at: CGPoint(x: 20, y: 80), withAttributes: [.font: UIFont.boldSystemFont(ofSize: 34)])
            for row in 0..<9 {
                UIColor.white.setFill()
                context.fill(CGRect(x: 20, y: 140 + row * 72, width: 362, height: 60))
                "Photo \(41 + row)".draw(at: CGPoint(x: 36, y: 160 + row * 72), withAttributes: [.font: UIFont.systemFont(ofSize: 17)])
            }
        }.jpegData(compressionQuality: 0.8)
    }

    private static func pane(_ number: Int, _ name: String, _ state: String, repo: String = "/demo/acme-web", waiting: [String: Any]? = nil, group: String? = nil, details: [String: Any] = [:]) -> [String: Any] {
        var pane: [String: Any] = ["id": "demo-\(number)", "repo": repo, "name": name, "state": state, "agent": number % 3 == 0 ? "codex" : "claude", "waiting": waiting ?? NSNull(), "details": details]
        if let group { pane["group"] = group }
        return pane
    }
}
#endif
