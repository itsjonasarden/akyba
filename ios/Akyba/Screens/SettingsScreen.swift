import SwiftUI

/// The phone's settings: how it looks, what it tells you, and the Macs it knows.
struct SettingsScreen: View {
    @Environment(MacList.self) private var macs
    @Environment(Menus.self) private var menus
    @Environment(\.theme) private var theme
    @AppStorage("appearance") private var appearance = Appearance.system.rawValue
    @AppStorage(NotificationSwitches.needsYouKey) private var notifyNeedsYou = true
    @AppStorage(NotificationSwitches.yourTurnKey) private var notifyYourTurn = true
    @AppStorage(LiveActivitySwitch.key) private var liveActivity = true
    @AppStorage("tourDone") private var tourDone = false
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
                    }

                    SectionLabel(text: String(localized: "Notifications")).padding(.top, Spacing.edge)
                    VStack(spacing: Spacing.chip) {
                        SettingRow(title: String(localized: "When an agent needs you")) { Switch(label: String(localized: "When an agent needs you"), isOn: $notifyNeedsYou) }
                        SettingRow(title: String(localized: "When it's your turn")) { Switch(label: String(localized: "When it's your turn"), isOn: $notifyYourTurn) }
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
        .onChange(of: notifyNeedsYou) { AppDelegate.registrar?.notificationSwitchesChanged() }
        .onChange(of: notifyYourTurn) { AppDelegate.registrar?.notificationSwitchesChanged() }
        .onChange(of: liveActivity) { AppDelegate.registrar?.liveActivitySwitchChanged() }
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

/// A setting, as the playground's setting row: its own slab, a step lighter than the screen (white in
/// light mode, where things go lighter as they rise), rows 4 apart with no line between them.
private struct SettingRow<Control: View>: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    let title: String
    var detail: String?
    @ViewBuilder var control: Control

    var body: some View {
        // Its control under the words at the sizes where they'd break mid-word beside it.
        let row = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .trailing, spacing: Spacing.between)) : AnyLayout(HStackLayout(spacing: Spacing.row))
        row {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).textStyle(.body).foregroundStyle(theme.palette.ink.color)
                if let detail {
                    Text(detail).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                }
            }
            // 8 over and under its words, so two lines or large text keep the room the Mac's row has.
            .padding(.vertical, Spacing.between)
            .frame(maxWidth: .infinity, alignment: .leading)
            control
        }
        // The Mac's setting row: at least 44, padded 8 and 12, its control on the middle line. A
        // switch's touch area is 44 itself, so it takes no padding of its own.
        .padding(.horizontal, Spacing.row)
        .frame(minHeight: Size.row)
        .background(Fill.slab, in: Rectangle())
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