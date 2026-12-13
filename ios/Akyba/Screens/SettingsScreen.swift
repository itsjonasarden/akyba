import SwiftUI

/// The phone's settings: how it looks, what it tells you, and the Macs it knows.
struct SettingsScreen: View {
    @Environment(\.openURL) private var openURL
    @Environment(MacList.self) private var macs
    @Environment(Menus.self) private var menus
    @Environment(\.theme) private var theme
    @AppStorage("appearance") private var appearance = Appearance.system.rawValue
    @AppStorage("notifyNeedsYou") private var notifyNeedsYou = true
    @AppStorage("notifyYourTurn") private var notifyYourTurn = true
    @AppStorage("liveActivity") private var liveActivity = true
    @AppStorage("tourDone") private var tourDone = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 0) {
            Header(title: String(localized: "Settings"))
            ScrollView {
                VStack(spacing: Spacing.between) {
                    SectionLabel(text: String(localized: "Look"))
                    VStack(spacing: 0) {
                        SettingRow(title: String(localized: "Appearance")) {
                            Dropdown(label: String(localized: "Appearance"), values: Appearance.allCases.map(\.rawValue), name: { Appearance(rawValue: $0)?.name ?? "" }, selection: $appearance)
                        }
                    }
                    .panel()

                    SectionLabel(text: String(localized: "Notifications")).padding(.top, Spacing.edge)
                    VStack(spacing: 0) {
                        SettingRow(title: String(localized: "When an agent needs you")) { Switch(label: String(localized: "When an agent needs you"), isOn: $notifyNeedsYou) }
                        Hairline()
                        SettingRow(title: String(localized: "When it's your turn")) { Switch(label: String(localized: "When it's your turn"), isOn: $notifyYourTurn) }
                        Hairline()
                        SettingRow(title: String(localized: "Live Activity"), detail: String(localized: "While agents work")) { Switch(label: String(localized: "Live Activity"), isOn: $liveActivity) }
                    }
                    .panel()

                    if !macs.macs.isEmpty {
                        SectionLabel(text: String(localized: "Macs")).padding(.top, Spacing.edge)
                        VStack(spacing: 0) {
                            ForEach(Array(macs.macs.enumerated()), id: \.element.id) { index, mac in
                                if index > 0 { Hairline() }
                                SettingRow(title: mac.name, detail: mac.address) {
                                    Button(String(localized: "Remove")) {
                                        menus.confirm(String(localized: "Remove \(mac.name)?"), words: String(localized: "This phone forgets it. To come back, \(mac.name) has to allow it again."), action: String(localized: "Remove")) {
                                            macs.remove(mac)
                                        }
                                    }
                                    .buttonStyle(.akybaCompact)
                                }
                            }
                        }
                        .panel()
                    }

                    SectionLabel(text: String(localized: "Help")).padding(.top, Spacing.edge)
                    VStack(spacing: 0) {
                        // Back to the Macs, where the list opens the first one and the tour starts on it.
                        Button { tourDone = false; dismiss() } label: {
                            SettingRow(title: String(localized: "Take the tour"), detail: String(localized: "Shows on your Mac's screen")) {
                                AkybaIcon(name: "chevron-right", size: IconSize.inline).foregroundStyle(theme.palette.inkFaint.color)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        if !macs.macs.contains(where: \.isDemo) {
                            Hairline()
                            // Akyba with made-up agents, for a look without a Mac at hand.
                            Button { macs.addDemo(); dismiss() } label: {
                                SettingRow(title: String(localized: "Try the demo Mac"), detail: String(localized: "Made-up agents, inside the app")) {
                                    AkybaIcon(name: "chevron-right", size: IconSize.inline).foregroundStyle(theme.palette.inkFaint.color)
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .panel()

                    SectionLabel(text: String(localized: "About")).padding(.top, Spacing.edge)
                    VStack(spacing: 0) {
                        Button { openURL(Self.privacyPolicy) } label: {
                            SettingRow(title: String(localized: "Privacy policy"), detail: String(localized: "Nothing leaves your devices but what your Mac and phone send each other")) {
                                AkybaIcon(name: "external-link", size: IconSize.inline).foregroundStyle(theme.palette.inkFaint.color)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        Hairline()
                        SettingRow(title: String(localized: "Version"), detail: nil) {
                            Text(verbatim: Self.version).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                        }
                    }
                    .panel()
                }
                .padding(.horizontal, Spacing.edge)
                .padding(.top, Spacing.between)
            }
        }
        .akybaScreen(readable: true)
    }

    /// Akyba's privacy policy, kept with its source.
    static let privacyPolicy = URL(string: "https://github.com/itsjonasarden/akyba/blob/main/docs/privacy.md")!

    /// "1.0.0 (3)": the version people see, and the build.
    static var version: String {
        let info = Bundle.main.infoDictionary
        let short = info?["CFBundleShortVersionString"] as? String ?? ""
        let build = info?["CFBundleVersion"] as? String ?? ""
        return build.isEmpty ? short : "\(short) (\(build))"
    }
}

private struct SettingRow<Control: View>: View {
    @Environment(\.theme) private var theme
    let title: String
    var detail: String?
    @ViewBuilder var control: Control

    var body: some View {
        HStack(spacing: Spacing.iconGap) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).textStyle(.body).foregroundStyle(theme.palette.ink.color)
                if let detail {
                    Text(detail).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            control
        }
        // The control sits as far from the card's right edge as from its top and bottom: one
        // inset all round it, the row tall enough to keep it.
        .padding(.leading, Spacing.edge)
        .padding(.trailing, controlInset)
        .padding(.vertical, Spacing.between)
        .frame(minHeight: Size.compactButton + 2 * controlInset)
    }

    private var controlInset: CGFloat { 14 }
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