import SwiftUI

/// How an assistant is set up, to read: its persona as it is now, what it does, when it speaks up, and
/// what it's connected to. Only pausing it is done here; the rest is changed on the Mac.
struct AssistantSettingsScreen: View {
    @Environment(\.theme) private var theme
    let session: MacSession
    let id: String

    var body: some View {
        let row = session.assistants.row(id)
        VStack(spacing: 0) {
            Header(title: String(localized: "Settings"), subtitle: row?.name)
            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.between) {
                    if let row {
                        PersonaPicture(persona: row.persona, mood: row.mood)
                            .frame(maxWidth: .infinity)
                    }
                    if let row, let kept = session.assistants.settings(of: id) {
                        summary(kept, row)
                        Text("Change these in Akyba on \(session.macName ?? session.mac.name).")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                            .padding(.top, Spacing.between)
                    } else {
                        Text(session.status == .connected ? String(localized: "Reading its settings…") : String(localized: "Waiting for \(session.macName ?? session.mac.name)…"))
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Spacing.edge)
                .padding(.top, Spacing.between)
                .padding(.bottom, Spacing.group)
            }
            AssistantNotice(session: session)
        }
        .akybaScreen(readable: true)
        .onAppear { session.assistants.askBook() }
        .onChange(of: session.status) { _, status in if status == .connected { session.assistants.askBook() } }
    }

    @ViewBuilder private func summary(_ kept: KeptAssistant, _ row: AssistantRow) -> some View {
        let agentsOwn = String(localized: "Agent's default")
        section(String(localized: "Assistant")) {
            SettingRow(title: row.name) {
                Switch(label: row.name, isOn: Binding { session.assistants.isOn(row) } set: { on in session.whenConnected { session.assistants.turn(id, on: on) } })
            }
            if !kept.instructions.isEmpty { SettingRow(title: String(localized: "What it does"), detail: kept.instructions) {} }
            Value(title: String(localized: "Agent"), value: kept.agent?.displayName ?? String(localized: "Unknown"))
            Value(title: String(localized: "Model"), value: kept.model ?? agentsOwn)
            Value(title: String(localized: "Model for sorting"), value: kept.sortingModel ?? agentsOwn)
        }
        section(String(localized: "When it speaks up")) {
            SettingRow(title: String(localized: "Digest"), detail: kept.digest?.words ?? String(localized: "Never")) {}
            SettingRow(title: String(localized: "Daily status"), detail: kept.status?.words ?? String(localized: "Never")) {}
            SettingRow(title: String(localized: "Quiet hours"), detail: quiet(kept)) {}
        }
        section(String(localized: "What it watches"), count: kept.sources.count) {
            if kept.sources.isEmpty { note(String(localized: "Nothing yet.")) }
            ForEach(kept.sources) { source in
                let what = "\(HeldCall.spoken(source.server)) · \(HeldCall.spoken(source.tool))"
                SettingRow(title: source.label, detail: source.minutes == 1 ? String(localized: "\(what) · every minute") : String(localized: "\(what) · every \(source.minutes) minutes")) {}
            }
        }
        section(String(localized: "Servers"), count: kept.servers.count) {
            if kept.servers.isEmpty { note(String(localized: "Not connected to any.")) }
            ForEach(kept.servers, id: \.self) { SettingRow(title: HeldCall.spoken($0)) {} }
        }
        if !kept.tools.isEmpty {
            section(String(localized: "Tools you decided on")) {
                ForEach(Array(kept.tools.enumerated()), id: \.offset) { _, tool in
                    Value(title: HeldCall.spoken(tool.tool), detail: HeldCall.spoken(tool.server), value: leave(tool.leave))
                }
            }
        }
    }

    @ViewBuilder private func section(_ title: String, count: Int? = nil, @ViewBuilder rows: () -> some View) -> some View {
        SectionLabel(text: title, count: count).padding(.top, Spacing.edge)
        VStack(alignment: .leading, spacing: Spacing.chip) { rows() }
    }

    private func note(_ words: String) -> some View {
        Text(words).textStyle(.secondary).foregroundStyle(theme.palette.inkFaint.color)
    }

    private func quiet(_ kept: KeptAssistant) -> String {
        guard let hours = kept.quietHours else { return String(localized: "None") }
        return kept.quietIsSilent
            ? String(localized: "\(hours.from) to \(hours.until), urgent news waits too")
            : String(localized: "\(hours.from) to \(hours.until), only urgent news")
    }

    private func leave(_ leave: KeptAssistant.ToolLeave.Leave) -> String {
        switch leave {
        case .allow: String(localized: "Allow")
        case .ask: String(localized: "Ask first")
        case .off: String(localized: "Off")
        }
    }
}

/// A setting to read: its name, and its value at the end.
private struct Value: View {
    @Environment(\.theme) private var theme
    let title: String
    var detail: String?
    let value: String

    var body: some View {
        SettingRow(title: title, detail: detail) {
            Text(value).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
        }
        .accessibilityElement(children: .combine)
    }
}
