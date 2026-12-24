import SwiftUI

/// How an assistant is set up: its persona as it is now, what it does on its own (each job tried, paused
/// or stopped here), how it talks and how long it writes, what runs it, and what it's connected to. What
/// it does is changed in words, in its conversation; the rest of its settings on the Mac.
struct AssistantSettingsScreen: View {
    @Environment(\.theme) private var theme
    @Environment(\.dismiss) private var dismiss
    let session: MacSession
    let id: String
    /// The job unfolded to its last runs and its buttons.
    @State private var unfolded: String?
    @State private var versions = false

    var body: some View {
        let row = session.assistants.row(id)
        VStack(spacing: 0) {
            Header(title: String(localized: "Settings"), subtitle: row?.name)
            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.between) {
                    if let row {
                        PersonaPicture(persona: row.persona, mood: row.mood)
                            .liftable(row.persona)
                            .frame(maxWidth: .infinity)
                    }
                    if let row, let kept = session.assistants.settings(of: id) {
                        summary(kept, row)
                        Text("Change the rest in Akyba on \(session.macName ?? session.mac.name).")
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
        .navigationDestination(isPresented: $versions) { VersionsScreen(session: session, id: id) }
        .onAppear(perform: ask)
        .onChange(of: session.status) { _, status in if status == .connected { ask() } }
        #if DEBUG
        .task { if let job = Scripted.unfoldsJob { unfolded = job } }
        #endif
    }

    private func ask() {
        session.assistants.askBook()
        session.assistants.askSetup(id)
    }

    @ViewBuilder private func summary(_ kept: KeptAssistant, _ row: AssistantRow) -> some View {
        let agentsOwn = String(localized: "Agent's default")
        let setup = session.assistants.setup(of: id)
        section(String(localized: "Assistant")) {
            SettingRow(title: row.name) {
                Switch(label: row.name, isOn: Binding { session.assistants.isOn(row) } set: { on in session.whenConnected { session.assistants.turn(id, on: on) } })
            }
            if !kept.instructions.isEmpty { SettingRow(title: String(localized: "What it does"), detail: kept.instructions) {} }
            if setup != nil {
                Button { versions = true } label: {
                    SettingRow(title: String(localized: "Versions"), detail: String(localized: "What it was told before, and a way back")) {
                        AkybaIcon(name: "chevron-right", size: IconSize.inline).foregroundStyle(theme.palette.inkMuted.color)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        if let setup {
            section(String(localized: "What it does on its own"), count: setup.jobs.count) {
                if setup.jobs.isEmpty {
                    note(String(localized: "Nothing yet. Say it in the conversation: “Every weekday at 9, tell me what's on my list.”"))
                }
                ForEach(setup.jobs) { job in
                    JobRow(job: job, unfolded: unfolded == job.id, unfold: { unfolded = unfolded == job.id ? nil : job.id }) { change in
                        session.whenConnected { session.assistants.change(id, change) }
                        if case .tryNow = change { dismiss() }
                    }
                }
            }
        } else {
            // A Mac from before jobs: when it speaks up is in its settings.
            section(String(localized: "When it speaks up")) {
                SettingRow(title: String(localized: "Digest"), detail: kept.digest?.words ?? String(localized: "Never")) {}
                SettingRow(title: String(localized: "Daily status"), detail: kept.status?.words ?? String(localized: "Never")) {}
                SettingRow(title: String(localized: "Quiet hours"), detail: quiet(kept)) {}
            }
        }
        section(String(localized: "Its character")) {
            TalkRows(
                title: String(localized: "Personality"),
                detail: personalityDetail(session.assistants.personality(of: id)?.level ?? .standard, persona: row.persona),
                ownTitle: String(localized: "How it talks"),
                ownDetail: String(localized: "In your words. What it may do and what it asks you first stay the same."),
                prompt: String(localized: "Left empty, it talks plainly"),
                talk: session.assistants.personality(of: id) ?? Talk()
            ) { talk in session.whenConnected { session.assistants.talk(id, personality: talk) } }
            TalkRows(
                title: String(localized: "Length"),
                detail: lengthDetail(session.assistants.length(of: id)?.level ?? .standard),
                ownTitle: String(localized: "How long it writes"),
                ownDetail: String(localized: "In your words. Who, what's asked of you, when, links and drafts always stay."),
                prompt: String(localized: "As long as it takes"),
                talk: session.assistants.length(of: id) ?? Talk()
            ) { talk in session.whenConnected { session.assistants.talk(id, length: talk) } }
            if let setup {
                SettingRow(title: String(localized: "Ask me once a week what to remember"), detail: String(localized: "Only from what you write and do here. Nothing is kept until you say so.")) {
                    Switch(label: String(localized: "Ask me once a week what to remember"), isOn: Binding { setup.asksWeekly } set: { on in
                        session.whenConnected { session.assistants.change(id, .asksWeekly(on)) }
                    })
                }
            }
        }
        section(String(localized: "What runs it")) {
            Value(title: String(localized: "Agent"), value: kept.agent?.displayName ?? String(localized: "Unknown"))
            Value(title: String(localized: "Model"), value: kept.model ?? agentsOwn)
            Value(title: String(localized: "Model for sorting"), value: kept.sortingModel ?? agentsOwn)
            if setup != nil { Value(title: String(localized: "Model for news"), value: kept.newsModel ?? String(localized: "Like sorting")) }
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

    /// What a level means for this persona, as the Mac says it.
    private func personalityDetail(_ level: PersonalityLevel, persona: String) -> String {
        let name = persona.isEmpty ? String(localized: "Its") : persona.capitalized
        return switch level {
        case .subtle: String(localized: "A touch of \(name)'s character.")
        case .balanced: String(localized: "\(name)'s character, easy to notice and never in the way.")
        case .expressive: String(localized: "All of \(name)'s character.")
        case .own: String(localized: "\(name)'s character is off.")
        }
    }

    /// My own has no line: its box, right under it, says the rest.
    private func lengthDetail(_ level: LengthLevel) -> String? {
        switch level {
        case .normal: String(localized: "As long as it takes.")
        case .short: String(localized: "Much shorter: one or two sentences for each thing.")
        case .shortest: String(localized: "Only what you can act on, a line for each thing.")
        case .own: nil
        }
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

/// A job: what it does and when, folded; unfolded, what came of its last runs, and a way to try it now,
/// to let it run by itself or not, and to stop it.
private struct JobRow: View {
    @Environment(\.theme) private var theme
    /// Room for the longest day and time, "Mon 28 Dec at 09:00".
    @ScaledMetric(relativeTo: .footnote) private var whenColumn: CGFloat = 128
    let job: AssistantSetup.Job
    let unfolded: Bool
    let unfold: () -> Void
    let change: (AssistantJobChange) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button(action: unfold) {
                HStack(spacing: Spacing.row) {
                    VStack(alignment: .leading, spacing: job.detail.isEmpty ? 0 : 10) {
                        Text(job.title).closeLines().textStyle(.body).foregroundStyle(theme.palette.ink.color)
                            .fixedSize(horizontal: false, vertical: true)
                        if !job.detail.isEmpty {
                            Text(job.detail).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, Spacing.between)
                    AkybaIcon(name: unfolded ? "chevron-down" : "chevron-right", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                }
                .frame(minHeight: Size.row)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(unfolded ? Text("Folds it") : Text("Shows its last runs"))
            if unfolded { details }
        }
        .padding(.horizontal, Spacing.row)
        .background(Fill.slab, in: Rectangle())
    }

    private var details: some View {
        VStack(alignment: .leading, spacing: Spacing.row) {
            VStack(alignment: .leading, spacing: Spacing.chip) {
                if job.runs.isEmpty {
                    Text("It hasn't run yet.").textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                }
                ForEach(Array(job.runs.enumerated()), id: \.offset) { _, run in
                    // When, in a column of its own, as the Mac lays its runs out.
                    HStack(alignment: .firstTextBaseline, spacing: Spacing.row) {
                        Text(run.when).closeLines().textStyle(.secondary).foregroundStyle(theme.palette.inkFaint.color)
                            .frame(width: whenColumn, alignment: .leading)
                        Text(run.came).closeLines().textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
            if let asked = job.asked {
                Text(asked).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
            }
            HStack(spacing: Spacing.row) {
                Text("Runs by itself").textStyle(.body).foregroundStyle(theme.palette.inkBody.color)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Switch(label: String(localized: "Runs by itself"), isOn: Binding { job.on && job.paused == nil } set: { on in
                    change(on ? .resume(job: job.id) : .pause(job: job.id))
                }, fitted: true)
            }
            HStack(spacing: Spacing.between) {
                if job.canTry {
                    Button(String(localized: "Try it now")) { change(.tryNow(job: job.id)) }
                        .buttonStyle(.akybaCompact)
                }
                Spacer(minLength: 0)
                Button(String(localized: "Stop this job")) { change(.remove(job: job.id)) }
                    .buttonStyle(.akybaCompact)
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.top, Spacing.chip)
        .padding(.bottom, Spacing.row)
    }
}

/// A choice of how it talks, with the person's own words under it when that's what's chosen, kept with
/// Save, as the Mac's box is.
private struct TalkRows<Level: TalkLevel>: View {
    @Environment(\.theme) private var theme
    @FocusState private var focused: Bool
    let title: String
    let detail: String?
    let ownTitle: String
    let ownDetail: String
    let prompt: String
    let talk: Talk<Level>
    let choose: (Talk<Level>) -> Void
    @State private var typed: String?

    var body: some View {
        SettingRow(title: title, detail: detail) {
            Dropdown(label: title, values: Array(Level.allCases), name: \.name, selection: Binding { talk.level } set: { level in
                choose(Talk(level: level, own: talk.own))
            })
        }
        if talk.level == Level.own {
            let words = typed ?? talk.own
            VStack(alignment: .leading, spacing: Spacing.between) {
                VStack(alignment: .leading, spacing: 10) {
                    Text(ownTitle).closeLines().textStyle(.body).foregroundStyle(theme.palette.ink.color)
                    Text(ownDetail).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                        .fixedSize(horizontal: false, vertical: true)
                }
                TextField(text: Binding { words } set: { typed = $0 }, prompt: Text(prompt).foregroundStyle(theme.palette.inkMuted.color), axis: .vertical) { Text(ownTitle) }
                    .lineLimit(3...)
                    .textStyle(.body)
                    .foregroundStyle(theme.palette.ink.color)
                    .focused($focused)
                    .padding(Spacing.row)
                    .background(Fill.field)
                if let typed, typed != talk.own {
                    HStack(spacing: Spacing.between) {
                        Spacer(minLength: 0)
                        Button(String(localized: "Discard changes")) { self.typed = nil; focused = false }
                            .buttonStyle(.akybaCompact)
                        Button(String(localized: "Save")) {
                            choose(Talk(level: talk.level, own: typed.trimmingCharacters(in: .whitespacesAndNewlines)))
                            self.typed = nil
                            focused = false
                        }
                        .buttonStyle(.akybaCompact)
                    }
                }
            }
            .padding(Spacing.row)
            .background(Fill.slab, in: Rectangle())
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
