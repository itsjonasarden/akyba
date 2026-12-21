import SwiftUI

/// What an assistant learned from your words: its rules and what it remembers, each with a switch, and
/// a ⋯ to change its words or delete it.
struct LearnedScreen: View {
    @Environment(\.theme) private var theme
    @Environment(Menus.self) private var menus
    @State private var rewording: Rewording?
    let session: MacSession
    let id: String

    var body: some View {
        let learned = session.assistants.state.learned[id]
        VStack(spacing: 0) {
            Header(title: String(localized: "What it learned"), subtitle: session.assistants.row(id)?.name)
            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.between) {
                    if let learned {
                        SectionLabel(text: String(localized: "Rules"), count: learned.rules.count)
                        if learned.rules.isEmpty {
                            note(String(localized: "None yet. Tell it in the conversation, as you'd tell a person: “Mail from acme-web is never urgent.”"))
                        }
                        VStack(spacing: Spacing.chip) {
                            ForEach(learned.rules) { rule in item(rule.id, rule.text, detail: origin(rule), on: rule.on) }
                        }
                        SectionLabel(text: String(localized: "What it remembers"), count: learned.memory.count)
                            .padding(.top, Spacing.edge)
                        if learned.memory.isEmpty {
                            note(String(localized: "Nothing yet. What you tell it about people and work stays here."))
                        }
                        VStack(spacing: Spacing.chip) {
                            ForEach(learned.memory) { fact in item(fact.id, fact.text, detail: fact.date, on: fact.on) }
                        }
                    } else {
                        note(session.status == .connected ? String(localized: "Reading what it learned…") : String(localized: "Waiting for \(session.macName ?? session.mac.name)…"))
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
        .onAppear { session.assistants.askLearned(id) }
        .onChange(of: session.status) { _, status in if status == .connected { session.assistants.askLearned(id) } }
        .akybaSheet(item: $rewording) { rewording in
            RewordSheet(rewording: rewording) { change(rewording.id, .edit($0)) }
        }
    }

    private func note(_ words: String) -> some View {
        Text(words).textStyle(.secondary).foregroundStyle(theme.palette.inkFaint.color)
    }

    private func origin(_ rule: AssistantRule) -> String {
        let scope = rule.scope ?? String(localized: "Every source")
        return rule.why.isEmpty ? scope : String(localized: "\(scope) · From “\(rule.why)”")
    }

    private func item(_ item: String, _ words: String, detail: String, on: Bool) -> some View {
        SettingRow(title: words, detail: detail) {
            HStack(spacing: 0) {
                Switch(label: words, isOn: Binding { on } set: { change(item, $0 ? .on : .off) }, fitted: true)
                MenuButton(accessibilityLabel: String(localized: "More for \(words)")) {
                    [
                        .item(.init(icon: "pencil", title: String(localized: "Change the words")) { rewording = Rewording(id: item, words: words) }),
                        .item(.init(icon: "trash", title: String(localized: "Delete"), role: .destructive) { change(item, .delete) }),
                    ]
                } label: {
                    AkybaIcon(name: "ellipsis", size: IconSize.control)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .frame(width: Size.target, height: Size.target)
                }
                // Its dots end where the other rows' controls do.
                .padding(.trailing, -(Size.target - IconSize.control) / 2 - 2)
            }
            .fixedSize()
        }
    }

    private func change(_ item: String, _ change: RuleChange) {
        session.whenConnected { session.assistants.change(item, of: id, change) }
    }
}

/// A rule or a fact whose words are being changed.
private struct Rewording: Identifiable {
    let id: String
    let words: String
}

/// The words of a rule or a fact, to change.
private struct RewordSheet: View {
    @Environment(\.theme) private var theme
    @Environment(\.closeSheet) private var dismiss
    @State private var text = ""
    @FocusState private var focused: Bool
    let rewording: Rewording
    let save: (String) -> Void

    var body: some View {
        let words = text.trimmingCharacters(in: .whitespacesAndNewlines)
        VStack(alignment: .leading, spacing: Spacing.edge) {
            Text("Change the words")
                .textStyle(.title)
                .foregroundStyle(theme.palette.ink.color)
            Field(text: $text, prompt: String(localized: "What it should keep to"))
                .focused($focused)
                .submitLabel(.done)
                .onSubmit { keep(words) }
            ButtonGroup {
                Button(String(localized: "Cancel")) { dismiss() }.buttonStyle(.akyba)
                Button(String(localized: "Save")) { keep(words) }.buttonStyle(.akybaPrimary).disabled(words.isEmpty)
            }
            .frame(maxWidth: .infinity, alignment: .trailing)
            .padding(.top, Spacing.between)
        }
        .padding(Spacing.edge)
        .onAppear {
            text = rewording.words
            focused = true
        }
    }

    private func keep(_ words: String) {
        guard !words.isEmpty else { return }
        save(words)
        dismiss()
    }
}
