import Foundation

/// What a script asks for at launch, for screenshots of what only a tap, a real Mac or a real limit
/// shows: `-akybaDemoMac YES` adds the demo Mac, `-akybaFakeTickets YES` gives it issues,
/// `-akybaFakeLimit near|hit` has its first pane's account nearly or wholly used up,
/// `-akybaTourStop 3` starts the tour at its third card. `-akybaFakeMac` has the demo Mac wait to be
/// allowed, refuse, drop, stay out of reach, or hold nothing, only repositories, or more than fits
/// (`waiting|refused|offline|unreachable|empty|quiet|many`), `-akybaFakeSimulator YES` runs a
/// simulator on it (`booting`: one whose screen hasn't come yet), `-akybaTypeIntoSimulator YES` opens
/// its screen's field for typing, `-akybaExpandStep t4` opens that step of its conversation, and
/// `-akybaFakeTailnet starting|login|approval|alone|running|failed` stands in for Tailscale, which
/// then never starts. `-akybaAskNothing YES` leaves out iOS's question about notifications, which no
/// script can answer, `-akybaDraft "words"` writes them in a pane's message box (`-akybaSendDraft YES`
/// sends them, and `-akybaFakeDelivery queued|lost|elsewhere|asking` is what the demo Mac says came of it),
/// `-akybaFakeTickets` and `-akybaFakePullRequests loading|empty|failed` have those lists be so (and
/// `-akybaFakePullRequests YES` unfolds them, `-akybaSearchPullRequests text` searches them),
/// `-akybaFakeAssistants older|empty|failed` has the demo Mac's assistants be so,
/// `-akybaShowPicture YES` opens a picture,
/// `-akybaShowPage <url>` a page, and `-akybaShowNotice YES` says where messages go, as before the first one to a
/// real Mac.
///
/// What opens by itself: `-akybaAddMac host:port` adds that Mac when there is none, `-akybaOpenMac YES`
/// opens the first one and `-akybaOpenPane 1` its second pane, `-akybaOpen settings|addMac` opens a
/// screen, `-akybaShowMenu` a menu or a sheet (`new|more|name|stats|tickets|automations|remove` on a
/// Mac, `pane|switch|limit|agents` in a pane), `-akybaOpenSimulator YES` the Mac's simulator,
/// `-akybaOpenAssistant list|<id>` the assistants or one's conversation (`-akybaAssistantPage
/// settings|learned` a page of it, `-akybaEditReply YES` its held reply's words to change, `-akybaShowExactCall YES`
/// its held call as it's sent),
/// `-akybaOpenReview YES` a pane's review (`diff` its first file, `comment` writing on a line, `commit` its first commit's files, `send` To send),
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

    /// A Mac from before assistants, one with none, or one whose source fails.
    enum Assistants: String {
        case older, empty, failed
    }

    static var demoMac: Bool { word("akybaDemoMac") == "YES" }
    static var asksNothing: Bool { word("akybaAskNothing") == "YES" }
    static var notice: Bool { word("akybaShowNotice") == "YES" }
    static var draft: String? { word("akybaDraft") }
    static var sendsDraft: Bool { word("akybaSendDraft") == "YES" }
    /// What the demo Mac says came of a message, instead of delivered.
    static var delivery: String? { word("akybaFakeDelivery") }
    /// A pane link to follow a few seconds after launch, as a notification's tap does.
    static var link: URL? { word("akybaOpenLink").flatMap(URL.init(string:)) }
    /// How many seconds the demo Mac takes to send a conversation, as a long session's can.
    static var slowChat: Int? { word("akybaSlowChat").flatMap(Int.init) }
    /// How far a repo's last group is lifted towards the top, as a finger carrying it would.
    static var liftsGroup: CGFloat? { word("akybaLiftGroup").flatMap(Double.init).map { CGFloat($0) } }
    static var tickets: Bool { word("akybaFakeTickets") != nil }
    /// How reading the issues and the pull requests goes, instead of well.
    static var ticketsRead: Reading? { word("akybaFakeTickets").flatMap(Reading.init(rawValue:)) }
    /// The demo Mac's assistants, instead of as usual.
    static var assistants: Assistants? { word("akybaFakeAssistants").flatMap(Assistants.init(rawValue:)) }
    /// The assistant to open, by its id, or `list`; and what of it: `settings` or `learned`.
    static var opensAssistant: String? { word("akybaOpenAssistant") }
    static var assistantPage: String? { word("akybaAssistantPage") }
    /// In its settings, the job unfolded, by its id; in its versions, the one before now.
    static var unfoldsJob: String? { word("akybaUnfoldJob") }
    /// Its first held reply opens for editing.
    static var editsReply: Bool { word("akybaEditReply") == "YES" }
    /// A held call shows as it's sent.
    static var showsExactCall: Bool { word("akybaShowExactCall") == "YES" }
    static var pullRequestsRead: Reading? { word("akybaFakePullRequests").flatMap(Reading.init(rawValue:)) }
    static var unfoldsPullRequests: Bool { word("akybaFakePullRequests") != nil }
    /// Typed into the pull requests' search.
    static var pullRequestSearch: String? { word("akybaSearchPullRequests") }
    static var picture: Bool { word("akybaShowPicture") == "YES" }
    static var page: URL? { word("akybaShowPage").flatMap(URL.init(string:)) }
    static var simulator: Bool { word("akybaFakeSimulator") != nil }
    /// The demo simulator still starting: listed, with no screen yet.
    static var simulatorBooting: Bool { word("akybaFakeSimulator") == "booting" }
    static var typesIntoSimulator: Bool { word("akybaTypeIntoSimulator") == "YES" }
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
    /// The open pane's review, and what of it: `diff`, `comment` or `send`.
    static var opensReview: String? { word("akybaOpenReview") }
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

    /// A made-up phone's screen: someone's app in progress, the photo uploads an agent is making
    /// retry, drawn here so it's nobody's real app and holds no real photo.
    static var simulator: [String: Any] { ["udid": "demo-sim", "name": "iPhone 17 Pro", "runtime": "iOS 26.3", "width": 402, "height": 874, "pane": "demo-2"] }

    static func simulatorFrame() -> Data? {
        let size = CGSize(width: 402, height: 874)
        return UIGraphicsImageRenderer(size: size).image { renderer in
            DemoUploads(context: renderer.cgContext, size: size).draw()
        }.jpegData(compressionQuality: 0.9)
    }

    private static func pane(_ number: Int, _ name: String, _ state: String, repo: String = "/demo/acme-web", waiting: [String: Any]? = nil, group: String? = nil, details: [String: Any] = [:]) -> [String: Any] {
        var pane: [String: Any] = ["id": "demo-\(number)", "repo": repo, "name": name, "state": state, "agent": number % 3 == 0 ? "codex" : "claude", "waiting": waiting ?? NSNull(), "details": details]
        if let group { pane["group"] = group }
        return pane
    }
}
/// The made-up app on the demo simulator: "Uploads" in an acme photo app, light, as iOS draws its
/// own apps, with photos as gradients, two uploading, one that failed with Retry, and those done.
nonisolated private struct DemoUploads {
    let context: CGContext
    let size: CGSize

    private let ground = UIColor(red: 0.949, green: 0.949, blue: 0.969, alpha: 1)
    private let card = UIColor.white
    private let ink = UIColor(white: 0.07, alpha: 1)
    private let secondary = UIColor(red: 0.235, green: 0.235, blue: 0.263, alpha: 0.6)
    private let separator = UIColor(red: 0.235, green: 0.235, blue: 0.263, alpha: 0.18)
    private let tint = UIColor(red: 0.0, green: 0.478, blue: 1.0, alpha: 1)
    private let red = UIColor(red: 1.0, green: 0.231, blue: 0.188, alpha: 1)
    private let green = UIColor(red: 0.204, green: 0.78, blue: 0.349, alpha: 1)
    private let track = UIColor(red: 0.47, green: 0.47, blue: 0.5, alpha: 0.16)

    /// A photo's colours: sky to ground, and the hill in front.
    private struct Photo {
        let top: UIColor
        let bottom: UIColor
        let hill: UIColor
        let sun: Bool
    }

    private let photos: [Photo] = [
        Photo(top: UIColor(red: 1.0, green: 0.62, blue: 0.42, alpha: 1), bottom: UIColor(red: 0.98, green: 0.36, blue: 0.47, alpha: 1), hill: UIColor(red: 0.45, green: 0.2, blue: 0.4, alpha: 0.85), sun: true),
        Photo(top: UIColor(red: 0.42, green: 0.78, blue: 0.98, alpha: 1), bottom: UIColor(red: 0.2, green: 0.45, blue: 0.85, alpha: 1), hill: UIColor(red: 0.1, green: 0.3, blue: 0.55, alpha: 0.8), sun: false),
        Photo(top: UIColor(red: 0.62, green: 0.86, blue: 0.6, alpha: 1), bottom: UIColor(red: 0.2, green: 0.6, blue: 0.42, alpha: 1), hill: UIColor(red: 0.1, green: 0.38, blue: 0.28, alpha: 0.85), sun: true),
        Photo(top: UIColor(red: 0.78, green: 0.7, blue: 0.98, alpha: 1), bottom: UIColor(red: 0.45, green: 0.36, blue: 0.85, alpha: 1), hill: UIColor(red: 0.26, green: 0.2, blue: 0.55, alpha: 0.8), sun: false),
        Photo(top: UIColor(red: 1.0, green: 0.85, blue: 0.5, alpha: 1), bottom: UIColor(red: 0.96, green: 0.6, blue: 0.25, alpha: 1), hill: UIColor(red: 0.6, green: 0.33, blue: 0.15, alpha: 0.8), sun: true),
        Photo(top: UIColor(red: 0.55, green: 0.9, blue: 0.9, alpha: 1), bottom: UIColor(red: 0.15, green: 0.62, blue: 0.7, alpha: 1), hill: UIColor(red: 0.05, green: 0.38, blue: 0.45, alpha: 0.8), sun: false),
    ]

    func draw() {
        ground.setFill()
        context.fill(CGRect(origin: .zero, size: size))
        statusBar()
        header()
        summary(at: 196)
        section("Uploading", at: 300)
        var y: CGFloat = 326
        y = group(at: y, rows: [
            { self.uploading(at: $0, photo: self.photos[0], name: "IMG_2048.HEIC", done: 0.72, of: "14.2 of 19.6 MB") },
            { self.uploading(at: $0, photo: self.photos[1], name: "IMG_2047.HEIC", done: 0.31, of: "5.8 of 18.9 MB") },
            { self.failed(at: $0, photo: self.photos[3], name: "IMG_2046.MOV") },
        ])
        section("Uploaded today", at: y + 22)
        _ = group(at: y + 48, rows: [
            { self.uploaded(at: $0, photo: self.photos[2], name: "IMG_2045.HEIC", when: "2 min ago") },
            { self.uploaded(at: $0, photo: self.photos[4], name: "IMG_2044.HEIC", when: "4 min ago") },
            { self.uploaded(at: $0, photo: self.photos[5], name: "IMG_2043.HEIC", when: "4 min ago") },
        ])
        tabBar()
    }

    // MARK: Parts

    private func statusBar() {
        text("9:41", at: CGPoint(x: 50, y: 17), font: .systemFont(ofSize: 17, weight: .semibold), color: ink)
        // Signal, Wi-Fi and the battery, as iOS draws them.
        for bar in 0..<4 {
            let height = 4 + CGFloat(bar) * 2.6
            fill(CGRect(x: 292 + CGFloat(bar) * 5, y: 30 - height, width: 3.2, height: height), ink, radius: 1)
        }
        symbol("wifi", at: CGRect(x: 316, y: 17, width: 18, height: 14), color: ink)
        stroke(CGRect(x: 340, y: 18.5, width: 25, height: 12), ink.withAlphaComponent(0.35), radius: 4, width: 1)
        fill(CGRect(x: 342, y: 20.5, width: 21, height: 8), ink, radius: 2.2)
        fill(CGRect(x: 366, y: 22.5, width: 1.6, height: 4), ink.withAlphaComponent(0.4), radius: 0.8)
        // The Dynamic Island.
        fill(CGRect(x: 141, y: 11, width: 120, height: 36), .black, radius: 18)
    }

    private func header() {
        text("Library", at: CGPoint(x: 38, y: 64), font: .systemFont(ofSize: 17), color: tint)
        symbol("chevron.left", at: CGRect(x: 18, y: 64, width: 13, height: 21), color: tint, weight: .semibold)
        text("Select", at: CGPoint(x: 333, y: 64), font: .systemFont(ofSize: 17), color: tint)
        text("Uploads", at: CGPoint(x: 20, y: 98), font: .systemFont(ofSize: 34, weight: .bold), color: ink)
        text("acme photos · 6 in the last hour", at: CGPoint(x: 20, y: 143), font: .systemFont(ofSize: 15), color: secondary)
    }

    /// The whole queue: how far it is, in one bar.
    private func summary(at y: CGFloat) {
        let box = CGRect(x: 16, y: y, width: 370, height: 82)
        fill(box, card, radius: 14)
        symbol("icloud.and.arrow.up.fill", at: CGRect(x: 32, y: y + 17, width: 30, height: 24), color: tint)
        text("2 uploading, 1 failed", at: CGPoint(x: 74, y: y + 14), font: .systemFont(ofSize: 17, weight: .semibold), color: ink)
        text("About a minute left on Wi-Fi", at: CGPoint(x: 74, y: y + 36), font: .systemFont(ofSize: 15), color: secondary)
        progress(CGRect(x: 32, y: y + 64, width: 338, height: 5), done: 0.52)
    }

    private func section(_ title: String, at y: CGFloat) {
        text(title.uppercased(), at: CGPoint(x: 36, y: y), font: .systemFont(ofSize: 13), color: secondary, kern: 0.2)
    }

    /// Rows on one white card, a hairline between them from the text's edge; returns its foot.
    private func group(at y: CGFloat, rows: [(CGFloat) -> Void]) -> CGFloat {
        let height: CGFloat = 72
        fill(CGRect(x: 16, y: y, width: 370, height: height * CGFloat(rows.count)), card, radius: 14)
        for (index, row) in rows.enumerated() {
            let top = y + CGFloat(index) * height
            if index > 0 { fill(CGRect(x: 92, y: top, width: 294, height: 0.5), separator) }
            row(top)
        }
        return y + height * CGFloat(rows.count)
    }

    private func uploading(at y: CGFloat, photo: Photo, name: String, done: CGFloat, of: String) {
        thumbnail(photo, at: CGPoint(x: 28, y: y + 10))
        text(name, at: CGPoint(x: 92, y: y + 12), font: .systemFont(ofSize: 17), color: ink)
        text(of, at: CGPoint(x: 92, y: y + 34), font: .monospacedDigitSystemFont(ofSize: 13, weight: .regular), color: secondary)
        progress(CGRect(x: 92, y: y + 56, width: 240, height: 4), done: done)
        // Pause, as a ring round its button.
        stroke(CGRect(x: 346, y: y + 22, width: 28, height: 28), track, radius: 14, width: 2.5)
        let arc = UIBezierPath(arcCenter: CGPoint(x: 360, y: y + 36), radius: 12.75, startAngle: -.pi / 2, endAngle: -.pi / 2 + 2 * .pi * done, clockwise: true)
        context.setStrokeColor(tint.cgColor)
        context.setLineWidth(2.5)
        context.setLineCap(.round)
        context.addPath(arc.cgPath)
        context.strokePath()
        fill(CGRect(x: 355.5, y: y + 31, width: 3, height: 10), tint, radius: 1)
        fill(CGRect(x: 361.5, y: y + 31, width: 3, height: 10), tint, radius: 1)
    }

    private func failed(at y: CGFloat, photo: Photo, name: String) {
        thumbnail(photo, at: CGPoint(x: 28, y: y + 10))
        // A red mark on the photo's corner.
        fill(CGRect(x: 66, y: y + 6, width: 20, height: 20), card, radius: 10)
        symbol("exclamationmark.circle.fill", at: CGRect(x: 68, y: y + 8, width: 16, height: 16), color: red)
        text(name, at: CGPoint(x: 92, y: y + 14), font: .systemFont(ofSize: 17), color: ink)
        text("Couldn't upload · connection lost", at: CGPoint(x: 92, y: y + 37), font: .systemFont(ofSize: 13), color: red)
        let button = CGRect(x: 304, y: y + 21, width: 70, height: 30)
        fill(button, tint.withAlphaComponent(0.12), radius: 15)
        text("Retry", at: CGPoint(x: button.minX + 16, y: button.minY + 6), font: .systemFont(ofSize: 15, weight: .semibold), color: tint)
    }

    private func uploaded(at y: CGFloat, photo: Photo, name: String, when: String) {
        thumbnail(photo, at: CGPoint(x: 28, y: y + 10))
        text(name, at: CGPoint(x: 92, y: y + 14), font: .systemFont(ofSize: 17), color: ink)
        text("Uploaded \(when)", at: CGPoint(x: 92, y: y + 37), font: .systemFont(ofSize: 13), color: secondary)
        symbol("checkmark.circle.fill", at: CGRect(x: 348, y: y + 24, width: 24, height: 24), color: green)
    }

    /// A photo: its sky, a sun or none, a hill in front, on rounded corners.
    private func thumbnail(_ photo: Photo, at origin: CGPoint) {
        let box = CGRect(origin: origin, size: CGSize(width: 52, height: 52))
        context.saveGState()
        context.addPath(UIBezierPath(roundedRect: box, cornerRadius: 9).cgPath)
        context.clip()
        let colors = [photo.top.cgColor, photo.bottom.cgColor] as CFArray
        if let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0, 1]) {
            context.drawLinearGradient(gradient, start: CGPoint(x: box.minX, y: box.minY), end: CGPoint(x: box.maxX, y: box.maxY), options: [])
        }
        if photo.sun {
            fill(CGRect(x: box.minX + 30, y: box.minY + 9, width: 12, height: 12), UIColor.white.withAlphaComponent(0.85), radius: 6)
        }
        let hill = UIBezierPath()
        hill.move(to: CGPoint(x: box.minX, y: box.maxY))
        hill.addLine(to: CGPoint(x: box.minX, y: box.minY + 36))
        hill.addQuadCurve(to: CGPoint(x: box.minX + 30, y: box.minY + 30), controlPoint: CGPoint(x: box.minX + 14, y: box.minY + 24))
        hill.addQuadCurve(to: CGPoint(x: box.maxX, y: box.minY + 34), controlPoint: CGPoint(x: box.minX + 42, y: box.minY + 34))
        hill.addLine(to: CGPoint(x: box.maxX, y: box.maxY))
        hill.close()
        photo.hill.setFill()
        context.addPath(hill.cgPath)
        context.fillPath()
        context.restoreGState()
    }

    private func progress(_ box: CGRect, done: CGFloat) {
        fill(box, track, radius: box.height / 2)
        fill(CGRect(x: box.minX, y: box.minY, width: box.width * done, height: box.height), tint, radius: box.height / 2)
    }

    private func tabBar() {
        let top: CGFloat = 790
        UIColor(white: 0.98, alpha: 0.94).setFill()
        context.fill(CGRect(x: 0, y: top, width: size.width, height: size.height - top))
        fill(CGRect(x: 0, y: top, width: size.width, height: 0.5), separator)
        let tabs: [(String, String, Bool)] = [("photo.on.rectangle", "Library", false), ("icloud.and.arrow.up.fill", "Uploads", true), ("person.2", "Shared", false), ("gearshape", "Settings", false)]
        for (index, tab) in tabs.enumerated() {
            let center = 50 + CGFloat(index) * 100.7
            let color = tab.2 ? tint : UIColor(white: 0.55, alpha: 1)
            symbol(tab.0, at: CGRect(x: center - 14, y: top + 8, width: 28, height: 24), color: color)
            let label = NSAttributedString(string: tab.1, attributes: [.font: UIFont.systemFont(ofSize: 10, weight: .medium), .foregroundColor: color])
            label.draw(at: CGPoint(x: center - label.size().width / 2, y: top + 36))
        }
        fill(CGRect(x: 134, y: 860, width: 134, height: 5), ink, radius: 2.5)
    }

    // MARK: Drawing

    private func text(_ string: String, at point: CGPoint, font: UIFont, color: UIColor, kern: CGFloat = 0) {
        NSAttributedString(string: string, attributes: [.font: font, .foregroundColor: color, .kern: kern]).draw(at: point)
    }

    private func fill(_ box: CGRect, _ color: UIColor, radius: CGFloat = 0) {
        color.setFill()
        UIBezierPath(roundedRect: box, cornerRadius: radius).fill()
    }

    private func stroke(_ box: CGRect, _ color: UIColor, radius: CGFloat, width: CGFloat) {
        color.setStroke()
        let path = UIBezierPath(roundedRect: box.insetBy(dx: width / 2, dy: width / 2), cornerRadius: radius)
        path.lineWidth = width
        path.stroke()
    }

    /// An SF Symbol fitted into `box`, keeping its proportions.
    private func symbol(_ name: String, at box: CGRect, color: UIColor, weight: UIImage.SymbolWeight = .regular) {
        let configuration = UIImage.SymbolConfiguration(pointSize: box.height, weight: weight)
        guard let image = UIImage(systemName: name, withConfiguration: configuration)?.withTintColor(color, renderingMode: .alwaysOriginal) else { return }
        let scale = min(box.width / image.size.width, box.height / image.size.height)
        let drawn = CGSize(width: image.size.width * scale, height: image.size.height * scale)
        image.draw(in: CGRect(x: box.midX - drawn.width / 2, y: box.midY - drawn.height / 2, width: drawn.width, height: drawn.height))
    }
}
#endif
