import SwiftUI

/// The phone's settings: how it looks, what it tells you, and the Macs it knows.
struct SettingsScreen: View {
    @Environment(MacList.self) private var macs
    @Environment(Menus.self) private var menus
    @Environment(\.theme) private var theme
    @AppStorage("appearance") private var appearance = Appearance.system.rawValue
    @AppStorage(NotificationSwitches.needsYouKey) private var notifyNeedsYou = true
    @AppStorage(NotificationSwitches.yourTurnKey) private var notifyYourTurn = true
    @AppStorage(NotificationSwitches.assistantsKey) private var notifyAssistants = NotificationSwitches.current.assistants
    @AppStorage(LiveActivitySwitch.key) private var liveActivity = true
    @AppStorage(PersonaSounds.key) private var assistantSounds = true
    @AppStorage("tourDone") private var tourDone = false
    @AppStorage(StepSummary.shownKey) private var toolSteps = StepSummary.Shown.collapsed.rawValue
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: Spacing.chip) {
            Header(title: String(localized: "Settings"))
            ScrollView {
                VStack(spacing: Spacing.between) {
                    SectionLabel(text: String(localized: "Look"))
                    VStack(spacing: Spacing.chip) {
                        SettingRow(title: String(localized: "Appearance")) {
                            Dropdown(label: String(localized: "Appearance"), values: Appearance.allCases.map(\.rawValue), name: { Appearance(rawValue: $0)?.name ?? "" }, selection: $appearance)
                        }
                        SettingRow(title: String(localized: "Show tool steps"), detail: String(localized: "Between two answers: one line that sums them up, or each step.")) {
                            Dropdown(label: String(localized: "Show tool steps"), values: StepSummary.Shown.allCases.map(\.rawValue), name: { StepSummary.Shown(rawValue: $0)?.name ?? "" }, selection: $toolSteps)
                        }
                    }

                    SectionLabel(text: String(localized: "Notifications")).padding(.top, Spacing.edge)
                    VStack(spacing: Spacing.chip) {
                        SettingRow(title: String(localized: "When an agent needs you")) { Switch(label: String(localized: "When an agent needs you"), isOn: $notifyNeedsYou) }
                        SettingRow(title: String(localized: "When it's your turn")) { Switch(label: String(localized: "When it's your turn"), isOn: $notifyYourTurn) }
                        // Only with a Mac that has assistants.
                        if macs.macs.contains(where: { !(macs.session(for: $0).assistants.rows ?? []).isEmpty }) {
                            SettingRow(title: String(localized: "News from assistants")) { Switch(label: String(localized: "News from assistants"), isOn: $notifyAssistants) }
                            SettingRow(title: String(localized: "Assistant sounds"), detail: String(localized: "Each one's own, on its news and when you pick it up.")) {
                                Switch(label: String(localized: "Assistant sounds"), isOn: $assistantSounds)
                            }
                        }
                        SettingRow(title: String(localized: "Live Activity")) { Switch(label: String(localized: "Live Activity"), isOn: $liveActivity) }
                    }

                    if !macs.macs.isEmpty {
                        SectionLabel(text: String(localized: "Macs")).padding(.top, Spacing.edge)
                        VStack(spacing: Spacing.chip) {
                            ForEach(Array(macs.macs.enumerated()), id: \.element.id) { index, mac in
                                                                SettingRow(title: mac.name, detail: mac.isDemo ? String(localized: "Demo") : mac.address) {
                                    Button(String(localized: "Remove")) {
                                        menus.confirm(String(localized: "Remove \(mac.name)?"), words: String(localized: "\(ThisDevice.capitalized) forgets it. To come back, \(mac.name) has to allow \(ThisDevice.name) again."), action: String(localized: "Remove")) {
                                            macs.remove(mac)
                                        }
                                    }
                                    .buttonStyle(.akybaCompact)
                                }
                            }
                        }
                    }

                    SectionLabel(text: String(localized: "Help")).padding(.top, Spacing.edge)
                    VStack(spacing: Spacing.chip) {
                        // Back to the Macs, where the list opens the first one and the tour starts on it.
                        Button { tourDone = false; dismiss() } label: {
                            SettingRow(title: String(localized: "Take the tour")) {
                                RowChevron(size: IconSize.inline)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(RowStyle())
                        if !macs.macs.contains(where: \.isDemo) {
                            // Akyba with made-up agents, for a look without a Mac at hand.
                            Button { macs.addDemo(); dismiss() } label: {
                                SettingRow(title: String(localized: "Try the demo Mac")) {
                                    RowChevron(size: IconSize.inline)
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(RowStyle())
                        }
                    }

                    SectionLabel(text: String(localized: "About")).padding(.top, Spacing.edge)
                    VStack(spacing: Spacing.chip) {
                        LinkRow(title: String(localized: "Help and support"), url: Self.support)
                        LinkRow(title: String(localized: "Privacy policy"), url: Self.privacyPolicy)
                        SettingRow(title: String(localized: "Version"), detail: nil) {
                            Text(verbatim: Self.version).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                        }
                    }
                }
                .padding(.horizontal, Spacing.edge)
                .padding(.top, Spacing.between)
                .padding(.bottom, Spacing.group)
            }
        }
        .akybaScreen(readable: true)
        // The Macs choose what to push, so each hears a switch as it changes.
        .onChange(of: notifyNeedsYou) { before, _ in
            // Untouched, the assistants' switch followed this one: from now on it stays as it was shown.
            if UserDefaults.standard.object(forKey: NotificationSwitches.assistantsKey) == nil { notifyAssistants = before }
            AppDelegate.registrar?.notificationSwitchesChanged()
        }
        .onChange(of: notifyAssistants) { AppDelegate.registrar?.notificationSwitchesChanged() }
        .onChange(of: notifyYourTurn) { AppDelegate.registrar?.notificationSwitchesChanged() }
        .onChange(of: liveActivity) { AppDelegate.registrar?.liveActivitySwitchChanged() }
        .onChange(of: assistantSounds) { _, on in Task.detached(priority: .utility) { AssistantSounds.change { $0.on = on } } }
    }

    /// Where to get help.
    static let support = URL(string: "https://akyba.dev/support")!

    /// Akyba's privacy policy, kept with its source.
    static let privacyPolicy = URL(string: "https://akyba.dev/privacy")!

    /// "1.0.0 (3)": the version people see, and the build.
    static var version: String {
        let info = Bundle.main.infoDictionary
        let short = info?["CFBundleShortVersionString"] as? String ?? ""
        let build = info?["CFBundleVersion"] as? String ?? ""
        return build.isEmpty ? short : "\(short) (\(build))"
    }
}

/// A setting's row that opens a page on the web.
private struct LinkRow: View {
    @Environment(\.theme) private var theme
    @Environment(\.openURL) private var openURL
    let title: String
    let url: URL

    var body: some View {
        Button { openURL(url) } label: {
            SettingRow(title: title) {
                AkybaIcon(name: "external-link", size: IconSize.inline).foregroundStyle(theme.palette.inkFaint.color)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(.isLink)
    }
}

/// Light, dark, or as the phone is.
enum Appearance: String, CaseIterable, Identifiable {
    case system
    case light
    case dark

    var id: String { rawValue }

    var name: String {
        switch self {
        case .system: String(localized: "System")
        case .light: String(localized: "Light")
        case .dark: String(localized: "Dark")
        }
    }

    var scheme: ColorScheme? {
        switch self {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}