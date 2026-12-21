import ActivityKit
import Foundation
import UIKit
import UserNotifications

/// Registers this phone for pushes with Akyba's relay, and hands the handles to each Mac: for
/// notifications, for the Live Activity running now, and for starting one while the app is closed.
@MainActor @Observable
final class PushRegistrar {
    private enum Constants {
        /// Akyba's relay, on Cloudflare (relay/). `-akybaRelayURL` points a test at another one
        /// (on this Mac: `node relay/dev.mjs`, http://127.0.0.1:8787).
        static let relayKey = "akybaRelayURL"
        static let relayURL = URL(string: "https://akyba-relay.akyba.workers.dev")
        /// Which APNs the phone's token belongs to. It follows how the app was signed, not how it
        /// was compiled: a build installed from Xcode (even a Release one) gets sandbox tokens,
        /// while TestFlight and the App Store get production ones. Only a development-signed app
        /// carries a provisioning profile, which says so.
        static let environment: String = {
            guard let url = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
                  let data = try? Data(contentsOf: url),
                  let text = String(data: data, encoding: .isoLatin1)
            else { return "production" }
            let squeezed = text.replacingOccurrences(of: "\\s", with: "", options: .regularExpression)
            return squeezed.contains("<key>aps-environment</key><string>development</string>") ? "sandbox" : "production"
        }()
    }

    /// The handles as the relay gave them, to send to Macs as they connect.
    private(set) var device: String?
    private(set) var activityStart: String?
    @ObservationIgnored private var sessions: [MacSession] = []
    @ObservationIgnored private var watchingStart = false

    private var relay: URL? {
        UserDefaults.standard.string(forKey: Constants.relayKey).flatMap(URL.init(string:)) ?? Constants.relayURL
    }

    /// Asks for permission to notify, then registers with Apple; the token arrives in
    /// `registered(token:)`.
    func start() {
        guard relay != nil, !Scripted.asksNothing else { return }
        Task {
            let granted = (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])) ?? false
            if granted {
                UIApplication.shared.registerForRemoteNotifications()
            }
        }
        watchActivityStartTokens()
    }

    /// A Mac connected: it gets every handle there is, and the key.
    func connected(_ session: MacSession) {
        if !sessions.contains(where: { $0 === session }) { sessions.append(session) }
        // With the Live Activity switched off, the Mac gets no handle to start one with.
        session.registerPush(device: device, activity: nil, activityStart: LiveActivitySwitch.isOn ? activityStart : "", key: PushKey.current())
        session.sendNotificationSwitches(.current)
    }

    /// Settings' Live Activity switch changed: each Mac's activity starts or ends here, and the Macs
    /// forget its handles (an empty one is forgotten) or get the one that starts it again.
    func liveActivitySwitchChanged() {
        let on = LiveActivitySwitch.isOn
        for session in sessions {
            session.refreshActivity()
            session.registerPush(device: nil, activity: on ? nil : "", activityStart: on ? activityStart : "", key: nil)
        }
    }

    /// Settings changed a notification switch: every Mac hears it, as the Macs choose what to push.
    func notificationSwitchesChanged() {
        for session in sessions {
            session.sendNotificationSwitches(.current)
        }
    }

    func registered(token: Data) {
        let hex = token.map { String(format: "%02x", $0) }.joined()
        Task {
            guard let handle = await register(hex, kind: "device") else { return }
            device = handle
            for session in sessions {
                session.registerPush(device: handle, activity: nil, activityStart: nil, key: PushKey.current())
            }
        }
    }

    /// The running Live Activity's push token: Macs update it while the app is closed.
    func activityToken(_ token: Data) {
        let hex = token.map { String(format: "%02x", $0) }.joined()
        Task {
            guard let handle = await register(hex, kind: "activity") else { return }
            for session in sessions {
                session.registerPush(device: nil, activity: handle, activityStart: nil, key: nil)
            }
        }
    }

    /// Lets Macs start a Live Activity while the app is closed.
    private func watchActivityStartTokens() {
        guard !watchingStart else { return }
        watchingStart = true
        Task {
            for await token in Activity<AgentsActivity>.pushToStartTokenUpdates {
                let hex = token.map { String(format: "%02x", $0) }.joined()
                guard let handle = await register(hex, kind: "activity-start") else { continue }
                activityStart = handle
                guard LiveActivitySwitch.isOn else { continue }
                for session in sessions {
                    session.registerPush(device: nil, activity: nil, activityStart: handle, key: nil)
                }
            }
        }
    }

    private func register(_ token: String, kind: String) async -> String? {
        guard let relay else { return nil }
        var request = URLRequest(url: relay.appending(path: "register"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "content-type")
        request.httpBody = try? JSONEncoder().encode(["token": token, "environment": Constants.environment, "kind": kind])
        guard let (data, response) = try? await URLSession.shared.data(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200,
              let answer = try? JSONDecoder().decode([String: String].self, from: data) else {
            return nil
        }
        return answer["handle"]
    }
}

/// The phone's notification switches (Settings → Notifications), as kept on the phone. All are on
/// until turned off; the assistants' follows needing you until it's touched, as the Mac has it for a
/// phone without that switch. The Macs push only the kinds switched on: a notification can't be held back
/// once it reaches the phone.
nonisolated struct NotificationSwitches: Equatable {
    static let needsYouKey = "notifyNeedsYou"
    static let yourTurnKey = "notifyYourTurn"
    static let assistantsKey = "notifyAssistants"

    var needsYou: Bool
    var yourTurn: Bool
    var assistants: Bool

    static var current: Self { read(UserDefaults.standard) }

    static func read(_ defaults: UserDefaults) -> Self {
        let needsYou = defaults.object(forKey: needsYouKey) as? Bool ?? true
        return Self(
            needsYou: needsYou,
            yourTurn: defaults.object(forKey: yourTurnKey) as? Bool ?? true,
            assistants: defaults.object(forKey: assistantsKey) as? Bool ?? needsYou
        )
    }
}

/// Where UIKit tells the app about its push token and notification taps.
final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    /// Set by the app once it has made its registrar.
    @MainActor static var registrar: PushRegistrar?
    /// Opens a pane, set by the app once its list of Macs is there; until then a tap waits here.
    @MainActor static var opener: ((PaneRequest) -> Void)? {
        didSet { if let opener, let waiting { self.waiting = nil; opener(waiting) } }
    }
    @MainActor private static var waiting: PaneRequest?

    @MainActor static func open(_ request: PaneRequest) {
        if let opener { opener(request) } else { waiting = request }
    }

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        // An agent that needs you can be answered from the notification: Yes or No, after unlocking;
        // No opens its pane too, to say what instead.
        let yes = UNNotificationAction(identifier: Constants.yes, title: String(localized: "Yes"), options: [.authenticationRequired])
        let no = UNNotificationAction(identifier: Constants.no, title: String(localized: "No"), options: [.authenticationRequired, .destructive, .foreground])
        UNUserNotificationCenter.current().setNotificationCategories([
            UNNotificationCategory(identifier: "akyba.needs-you", actions: [yes, no], intentIdentifiers: [], hiddenPreviewsBodyPlaceholder: String(localized: "An agent needs you")),
            UNNotificationCategory(identifier: "akyba.agent", actions: [], intentIdentifiers: [], hiddenPreviewsBodyPlaceholder: String(localized: "An agent is done")),
        ])
        return true
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        Task { @MainActor in Self.registrar?.registered(token: deviceToken) }
    }

    /// A tap on a notification opens its pane; Yes or No on it answers the agent. The handler is
    /// called on the main thread: UIKit throws when it's called from anywhere else while the app is
    /// in the background, as it is after Yes, and the async form of this method calls it from
    /// wherever its task ended.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let info = response.notification.request.content.userInfo
        let pane = info["pane"] as? String
        let mac = info["mac"] as? String
        let action = response.actionIdentifier
        // UIKit's handler isn't marked Sendable, but it's only called once, on the main actor.
        nonisolated(unsafe) let finished = completionHandler
        Task { @MainActor in
            if let pane { await Self.respond(to: action, pane: pane, mac: mac) }
            finished()
        }
    }

    private static func respond(to action: String, pane: String, mac: String?) async {
        let request = PaneRequest(pane: pane, mac: mac)
        switch action {
        case Constants.yes:
            await Answering.answer(mac: mac ?? "", pane: pane, allow: true)
        case Constants.no:
            // No goes on in the app, in the pane, where the agent asks what to do instead.
            await Answering.answer(mac: mac ?? "", pane: pane, allow: false)
            open(request)
        default:
            open(request)
        }
    }

    private enum Constants {
        static let yes = "yes"
        static let no = "no"
    }

    /// With the app open, its own screens say it; no banner.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        []
    }
}
