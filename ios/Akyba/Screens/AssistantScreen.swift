import SwiftUI

/// An assistant's conversation: what you wrote, its answers and digests, what couldn't wait, and the
/// replies and calls it holds for your answer, over the message box. Its ⋯ has what it learned and how
/// it's set up.
struct AssistantScreen: View {
    /// A page of it, over the conversation.
    enum Page: String { case learned, settings, versions }

    @Environment(\.theme) private var theme
    @Environment(Menus.self) private var menus
    @State private var model = Model()
    @FocusState private var writing: Bool
    let session: MacSession
    let id: String
    /// Which page of it is open: with the Mac's page, so what a notification asks for closes it.
    @Bindable var mac: MacScreen.Model
    let routes: MacRoutes

    var body: some View {
        let row = session.assistants.row(id)
        VStack(spacing: 0) {
            Header(title: row?.name ?? "", subtitle: subtitle(row), titleMenu: nil) {
                if let row {
                    MenuButton(testName: "assistant", accessibilityLabel: String(localized: "This assistant")) { menu(row) } label: {
                        AkybaIcon(name: "ellipsis", size: IconSize.control)
                            .foregroundStyle(theme.palette.ink.color)
                            .frame(width: Size.target, height: Size.target)
                    }
                }
            }
            if let row {
                if let problem = row.problem {
                    Problem(words: problem)
                        .framesScreen()
                        .padding(.horizontal, Spacing.edge)
                        .padding(.bottom, Spacing.row)
                }
                AssistantThread(session: session, row: row, model: model) { example in
                    model.draft = example
                    writing = true
                }
                    .panel()
                    .simultaneousGesture(TapGesture().onEnded { if writing { writing = false } })
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)
                AssistantNotice(session: session)
                Composer(text: $model.draft, placeholder: String(localized: "Write to \(row.name)…"), working: false, writing: $writing, send: say, stop: {})
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)
            } else {
                gone
            }
        }
        .akybaScreen()
        .scrollDismissesKeyboard(.interactively)
        .onAppear {
            session.assistants.follow(id)
            // What it could be asked, for a conversation with nothing in it yet.
            session.assistants.askSetup(id)
        }
        .onDisappear { session.assistants.unfollow(id) }
        .navigationDestination(item: $mac.assistantPage) { page in
            Group {
                switch page {
                case .learned: LearnedScreen(session: session, id: id)
                case .settings: AssistantSettingsScreen(session: session, id: id)
                case .versions: VersionsScreen(session: session, id: id)
                }
            }
            .opensWhatsAsked(of: session, routes)
        }
        #if DEBUG
        .task {
            // For screenshots driven by a script.
            try? await Task.sleep(for: .seconds(1))
            if let draft = Scripted.draft { model.draft = draft }
            menus.openOnAppear = Scripted.menu
        }
        #endif
    }

    /// It was deleted on the Mac, or the Mac hasn't said yet that it's there.
    @ViewBuilder private var gone: some View {
        if session.assistants.listed {
            Message(icon: "inbox", tint: theme.palette.inkFaint.color, title: String(localized: "This assistant is gone"), words: String(localized: "It was deleted on \(session.macName ?? session.mac.name).")) {}
        } else {
            Spacer()
        }
    }

    private func subtitle(_ row: AssistantRow?) -> String {
        let mac = session.macName ?? session.mac.name
        guard let row, !session.assistants.isOn(row) else { return mac }
        return String(localized: "Paused · \(mac)")
    }

    private func menu(_ row: AssistantRow) -> [Menus.Entry] {
        [
            .item(.init(icon: "sprout", title: String(localized: "What it learned")) { mac.assistantPage = .learned }),
            .item(.init(icon: "settings-2", title: String(localized: "Settings")) { mac.assistantPage = .settings }),
            .turning(row, in: session),
        ]
    }

    /// Sends what's written, after saying once where it goes; it stays in the box when it can't go.
    private func say() {
        let text = model.draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        model.notice.before(sendingTo: session.mac, ask: {
            writing = false
            model.notice.ask(with: menus)
        }, send: {
            if session.whenConnected({ session.assistants.say(text, to: id) }) { model.draft = "" }
        })
    }
}

extension AssistantScreen {
    @MainActor @Observable
    final class Model {
        var draft = ""
        /// The held reply whose words are being changed, by its message, and the words as changed.
        var editing: Int?
        var edited = ""
        @ObservationIgnored let notice = SendingNotice()
    }
}

/// The messages, oldest first.
private struct AssistantThread: View {
    @Environment(\.theme) private var theme
    let session: MacSession
    let row: AssistantRow
    let model: AssistantScreen.Model
    /// Puts an example in the message box.
    let pick: (String) -> Void

    var body: some View {
        let assistants = session.assistants
        let messages = assistants.state.threads[row.id]
        ScrollView {
            // Not lazy, as a pane's conversation.
            VStack(alignment: .leading, spacing: Spacing.edge) {
                if assistants.state.older[row.id] == true {
                    Button(String(localized: "Earlier")) { session.whenConnected { assistants.askEarlier(row.id) } }
                        .buttonStyle(.akyba)
                }
                ForEach(messages ?? []) { message in
                    MessageView(message: message, session: session, assistant: row.id, model: model)
                }
                if row.working {
                    Working(row: row, stopping: assistants.isStopping(row.id)) { session.whenConnected { assistants.stop(row.id) } }
                }
                if messages?.isEmpty ?? true, !row.working {
                    if messages != nil, let examples = assistants.setup(of: row.id)?.examples, !examples.isEmpty {
                        Examples(name: row.name, examples: examples, pick: pick)
                    } else {
                        Text(empty(read: messages != nil))
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                    }
                }
            }
            .scrollTargetLayout()
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(Spacing.edge)
        }
        .staysAtItsEnd(changing: model.editing)
        // What it writes can quote anyone's mail: its links open pages and mail, and nothing else.
        .environment(\.openURL, OpenURLAction { url in
            ["http", "https", "mailto"].contains(url.scheme?.lowercased() ?? "") ? .systemAction : .discarded
        })
    }

    private func empty(read: Bool) -> String {
        if !read { return String(localized: "Reading the conversation…") }
        return session.assistants.isOn(row)
            ? String(localized: "Nothing said yet. Write to \(row.name) below, or wait for its first digest.")
            : String(localized: "Nothing said yet.")
    }
}

/// One message, or its card.
private struct MessageView: View {
    @Environment(\.theme) private var theme
    let message: AssistantMessage
    let session: MacSession
    let assistant: String
    let model: AssistantScreen.Model

    var body: some View {
        switch AssistantShape(message) {
        case .you(let text):
            YouSaid(words: text) {}
        case .answer(let text):
            MarkdownText(text: AssistantShape.plain(text), opensFiles: false)
        case .note(let text):
            Text(text).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
        case .digest(let text, let muted):
            Digest(text: text, muted: muted, at: message.at)
        case .urgent(let title, let why, let source):
            Urgent(title: title, why: why, source: source)
        case .telling(let place, let source, let needsYou, let links, let text, let also):
            Telling(place: place, source: source, needsYou: needsYou, links: links, text: text, also: also)
        case .noticed(let title, let lines, let all):
            NoticedCard(title: title, lines: lines, all: all, pressed: session.assistants.isPressed(message.id, in: assistant)) { act, line in
                session.whenConnected { session.assistants.act(act, on: message.id, in: assistant, text: line) }
            }
        case .ask(let question, let answers):
            Ask(question: question, answers: answers, pressed: session.assistants.isPressed(message.id, in: assistant), id: message.id, model: model) { act, text in
                session.whenConnected { session.assistants.act(act, on: message.id, in: assistant, text: text) }
            }
        case .answered(let question, let outcome):
            VStack(spacing: 0) {
                QuestionBar(words: question.words)
                HeldBody(question: question)
                Text(outcome)
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkMuted.color)
                    .modifier(ChoiceRowLayout())
            }
            .panel()
        case .learned(let text, let memory, let undone):
            undoable(icon: "sprout", words: memory ? String(localized: "Remembered: \(text)") : String(localized: "Learned: \(text)"),
                     outcome: undone ? String(localized: "Undone") : nil)
        case .reminder(let text, let outcome):
            undoable(icon: "calendar-clock", words: text, outcome: outcome)
        case .job(let text, let outcome):
            undoable(icon: "list-checks", words: text, outcome: outcome)
        }
    }

    private func undoable(icon: String, words: String, outcome: String?) -> some View {
        Undoable(icon: icon, words: words, outcome: outcome, pressed: session.assistants.isPressed(message.id, in: assistant)) {
            session.whenConnected { session.assistants.act(.undo, on: message.id, in: assistant) }
        }
    }
}

/// The digest: its mark and when it came, what's in it, and how much your rules kept out.
private struct Digest: View {
    @Environment(\.theme) private var theme
    let text: String
    let muted: Int
    let at: Date

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.between) {
            HStack(spacing: Spacing.iconGap) {
                AkybaIcon(name: "inbox", size: IconSize.inline)
                Text("Digest")
                Text(AssistantShape.when(at)).foregroundStyle(theme.palette.inkFaint.color)
            }
            .textStyle(.secondary)
            .foregroundStyle(theme.palette.inkMuted.color)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
            MarkdownText(text: AssistantShape.plain(text), opensFiles: false)
            if muted > 0 {
                Text(muted == 1 ? String(localized: "1 item kept out by your rules") : String(localized: "\(muted) items kept out by your rules"))
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkFaint.color)
                    .padding(.top, Spacing.chip)
            }
        }
    }
}

/// News that couldn't wait for the digest.
private struct Urgent: View {
    @Environment(\.theme) private var theme
    let title: String
    let why: String
    let source: String

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.between) {
            HStack(alignment: .firstTextBaseline, spacing: Spacing.iconGap) {
                Mark(state: .needsYou)
                    .alignmentGuide(.firstTextBaseline) { $0.height / 2 + 5.5 }
                Text(title)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.ink.color)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(source).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
            }
            if !why.isEmpty {
                Text(why).textStyle(.body).foregroundStyle(theme.palette.inkBody.color)
            }
        }
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, Spacing.row)
        .frame(maxWidth: .infinity, alignment: .leading)
        .panel()
    }
}

/// What a reply or a call would send, under its question.
private struct HeldBody: View {
    @Environment(\.theme) private var theme
    let question: AssistantShape.Question

    var body: some View {
        Group {
            switch question.body {
            case .reply(let text), .words(let text):
                Text(verbatim: HeldCall.visible(text))
                    .textStyle(.body)
                    .foregroundStyle(theme.palette.inkBody.color)
                    .padding(.vertical, Spacing.row)
            case .call(let call):
                HeldCallView(call: call)
            }
        }
        .textSelection(.enabled)
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, alignment: .leading)
        // The wash stops at the card's edge, and the words are in line with the question.
        .padding(.horizontal, Spacing.edge - 1)
        .background(Color.tone(Tone.wash))
        .padding(.horizontal, 1)
    }
}

/// A held reply or call: the question, what it would send, and its answers, numbered as an agent's.
/// Edit first turns the words into a field.
private struct Ask: View {
    @Environment(\.theme) private var theme
    @FocusState private var focused: Bool
    let question: AssistantShape.Question
    let answers: [AssistantShape.Answer]
    let pressed: Bool
    let id: Int
    @Bindable var model: AssistantScreen.Model
    let act: (AssistantAct, String?) -> Void

    var body: some View {
        let editing = model.editing == id && !pressed
        VStack(spacing: 0) {
            QuestionBar(words: question.words)
            if editing {
                TextField(text: $model.edited, axis: .vertical) { Text("The reply") }
                    .textStyle(.body)
                    .foregroundStyle(theme.palette.ink.color)
                    .focused($focused)
                    .padding(.horizontal, Spacing.edge - 1)
                    .padding(.vertical, Spacing.row)
                    .background(Fill.field)
                    .padding(.horizontal, 1)
                    .onAppear { focused = true }
                    .accessibilityIdentifier("reply")
            } else {
                HeldBody(question: question)
            }
            if pressed {
                Text("On its way…")
                    .textStyle(.body)
                    .foregroundStyle(theme.palette.inkFaint.color)
                    .modifier(ChoiceRowLayout())
            } else if editing {
                answer(1, String(localized: "Send as edited")) {
                    act(.edit, model.edited.trimmingCharacters(in: .whitespacesAndNewlines))
                    model.editing = nil
                }
                .disabled(model.edited.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                answer(2, String(localized: "Cancel")) { model.editing = nil }
            } else {
                ForEach(Array(answers.enumerated()), id: \.element) { index, one in
                    answer(index + 1, one.words) {
                        if one.act == .edit { (model.edited, model.editing) = (question.reply ?? "", id) } else { act(one.act, nil) }
                    }
                }
            }
        }
        // 4 under the last answer, as on a pane's question card.
        .padding(.bottom, Spacing.chip)
        .panel(ring: theme.palette.orange.color)
        #if DEBUG
        .task { if Scripted.editsReply, answers.contains(.init(.edit)) { (model.edited, model.editing) = (question.reply ?? "", id) } }
        #endif
    }

    private func answer(_ number: Int, _ words: String, action: @escaping () -> Void) -> some View {
        Button(action: action) { Text(verbatim: "\(number). \(words)") }
            .buttonStyle(ChoiceRowStyle())
            .accessibilityIdentifier("answer-\(number)")
    }
}

extension AssistantAct {
    /// What its button says.
    nonisolated var words: String {
        switch self {
        case .send: String(localized: "Send")
        case .edit: String(localized: "Edit first")
        case .drop: String(localized: "Drop")
        case .allow: String(localized: "Allow")
        case .deny: String(localized: "Deny")
        case .undo: String(localized: "Undo")
        case .later: String(localized: "Later")
        case .remember: String(localized: "Remember")
        case .refuse: String(localized: "No")
        }
    }
}

/// What was done at your word (a rule it learned, a reminder it set), with Undo, or what became of it.
private struct Undoable: View {
    @Environment(\.theme) private var theme
    let icon: String
    let words: String
    let outcome: String?
    let pressed: Bool
    let undo: () -> Void

    var body: some View {
        HStack(spacing: Spacing.row) {
            HStack(alignment: .firstTextBaseline, spacing: Spacing.iconGap) {
                AkybaIcon(name: icon, size: IconSize.inline)
                    .foregroundStyle(theme.palette.inkFaint.color)
                    .alignmentGuide(.firstTextBaseline) { $0.height / 2 + 4.5 }
                Text(words)
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkMuted.color)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            if let outcome {
                Text(outcome).textStyle(.secondary).foregroundStyle(theme.palette.inkFaint.color)
            } else {
                Button(String(localized: "Undo"), action: undo)
                    .buttonStyle(.akyba)
                    .disabled(pressed)
                    .fixedSize()
            }
        }
    }
}

/// What it does now, in words, and a way to stop it.
private struct Working: View {
    @Environment(\.theme) private var theme
    let row: AssistantRow
    let stopping: Bool
    let stop: () -> Void

    var body: some View {
        HStack(spacing: Spacing.row) {
            HStack(spacing: Spacing.iconGap) {
                Mark(state: .working)
                Text(row.doing ?? String(localized: "Writing…"))
                    .closeLines()
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkMuted.color)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityElement(children: .combine)
            Button(String(localized: "Stop"), action: stop)
                .buttonStyle(.akyba)
                .disabled(stopping)
                .fixedSize()
        }
    }
}

/// What it could be asked, while nothing was said yet: a tap puts one in the message box.
private struct Examples: View {
    @Environment(\.theme) private var theme
    let name: String
    let examples: [String]
    let pick: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.chip) {
            Text("What should \(name) do for you?")
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
                .padding(.bottom, Spacing.chip)
            ForEach(examples, id: \.self) { example in
                Button { pick(example + ".") } label: {
                    Text(example)
                        .closeLines()
                        .textStyle(.body)
                        .foregroundStyle(theme.palette.inkBody.color)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, minHeight: Size.target, alignment: .leading)
                        .padding(.horizontal, Spacing.row)
                        .background(Fill.slab, in: Rectangle())
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
    }
}

/// What a job's look found, as the assistant told it: a quiet line of where it came from (or that it
/// needs your answer, in orange words, the one colour it has), a link to each conversation, the message
/// as any of its answers, and the small things in a quiet line under it.
private struct Telling: View {
    @Environment(\.theme) private var theme
    @Environment(\.openURL) private var openURL
    let place: String
    let source: String
    let needsYou: Bool
    let links: [AssistantCard.Link]
    let text: String
    let also: String

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.between) {
            // One link sits on that line when both fit on it; else it has a line of its own under it, as
            // several links have.
            if links.count == 1, let link = links.first {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: Spacing.row) {
                        head.lineLimit(1).fixedSize()
                        Spacer(minLength: 0)
                        open(link)
                    }
                    VStack(alignment: .leading, spacing: 0) {
                        head.frame(maxWidth: .infinity, alignment: .leading)
                        // Its words on the message's edge.
                        open(link).padding(.leading, -Spacing.row)
                    }
                }
            } else {
                head.frame(maxWidth: .infinity, alignment: .leading)
            }
            if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                MarkdownText(text: AssistantShape.plain(text), opensFiles: false)
            }
            if !also.isEmpty {
                Text("Also: \(also)").textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
            }
            // Several have a row of their own under the message, by name.
            if links.count > 1 {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(links.enumerated()), id: \.offset) { _, link in open(link) }
                }
                // Their words on the message's edge.
                .padding(.leading, -Spacing.row)
            }
        }
    }

    /// Where it came from, and whether something waits for you.
    private var head: some View {
        ((needsYou ? Text("Needs your answer").foregroundStyle(theme.palette.orange.color) + Text(verbatim: place.isEmpty ? "" : " · ") : Text(verbatim: ""))
            + Text(verbatim: place))
            .closeLines()
            .textStyle(.secondary)
            .foregroundStyle(theme.palette.inkMuted.color)
    }

    private func open(_ link: AssistantCard.Link) -> some View {
        let words = links.count == 1 || link.name.isEmpty
            ? String(localized: "Open in \(source.isEmpty ? String(localized: "browser") : source)")
            : String(localized: "Open \(link.name)")
        return Button(words) { openURL(link.url) }
            .buttonStyle(.akybaQuiet)
            .fixedSize()
    }
}

/// What it noticed, asking line by line whether to keep each: Remember or Do it, and No; and every one
/// at once while more than one waits.
private struct NoticedCard: View {
    @Environment(\.theme) private var theme
    let title: String
    let lines: [AssistantShape.NoticedLine]
    let all: String
    let pressed: Bool
    /// An answer, for the line by its id, or every one that waits.
    let answer: (AssistantAct, String?) -> Void

    var body: some View {
        let open = lines.count { $0.outcome == nil }
        VStack(alignment: .leading, spacing: 0) {
            QuestionBar(words: title)
            VStack(alignment: .leading, spacing: Spacing.between) {
                ForEach(lines, id: \.id) { line in
                    HStack(spacing: Spacing.row) {
                        Text(line.text)
                            .closeLines()
                            .textStyle(.body)
                            .foregroundStyle(theme.palette.inkBody.color)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        if let outcome = line.outcome {
                            Text(outcome).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                        } else {
                            HStack(spacing: Spacing.chip) {
                                Button(line.yes) { answer(.remember, line.id) }
                                Button(String(localized: "No")) { answer(.refuse, line.id) }
                            }
                            .buttonStyle(.akybaCompact)
                            .disabled(pressed)
                            .fixedSize()
                        }
                    }
                    .frame(minHeight: Size.target)
                }
                if open > 1 {
                    Button(all) { answer(.remember, nil) }
                        .buttonStyle(.akybaCompact)
                        .disabled(pressed)
                        .fixedSize()
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
            .padding(.horizontal, Spacing.edge)
            .padding(.vertical, Spacing.row)
        }
        .panel()
    }
}
