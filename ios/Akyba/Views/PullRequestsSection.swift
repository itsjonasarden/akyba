import SwiftUI

/// A repo's open pull requests, folded at the bottom of its card as the Mac's sidebar has them. A
/// pull request an agent already works on opens its pane; a tap on any other starts the agent the
/// Mac starts by default, with the repository's first message; a long press offers the others. A
/// search over them narrows the list as it's typed, as the Mac's does.
struct PullRequestsSection: View {
    @Environment(\.theme) private var theme
    let repo: Repo
    let session: MacSession
    @Binding var folded: Bool
    let open: (String) -> Void
    let otherAgents: [Agent]
    @Environment(Menus.self) private var menus
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var search = Scripted.pullRequestSearch ?? ""

    var body: some View {
        let list = session.pullRequests[repo.id]
        let found = (list?.items ?? []).filter { $0.matches(search) }
        VStack(spacing: 0) {
            Button {
                withAnimation(SoftMotion.animation(reduced: reduceMotion)) { folded.toggle() }
                if !folded { session.askPullRequests(repo.id) }
            } label: {
                HStack(spacing: Spacing.iconGap) {
                    AkybaIcon(name: folded ? "chevron-right" : "chevron-down", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkFaint.color)
                    AkybaIcon(name: "git-pull-request", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                    Text("Pull requests")
                        .textStyle(.name)
                        .foregroundStyle(theme.palette.rowName())
                        .frame(maxWidth: .infinity, alignment: .leading)
                    // None to count when it couldn't be read.
                    if let list, list.error == nil {
                        Text(verbatim: "\(list.items.count)")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                    }
                }
                .padding(.horizontal, Spacing.edge)
                .frame(minHeight: Size.row)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            // The chevron flips at once, as a group's does: a button's own fade made it swim.
            .transaction { $0.animation = nil; $0.disablesAnimations = true }
            if !folded {
                if let error = list?.error {
                    Hairline()
                    Problem(words: error)
                        .padding(.leading, Spacing.nested)
                        .padding(.horizontal, Spacing.edge)
                        .padding(.vertical, Spacing.between)
                        .frame(minHeight: Size.row)
                } else if let list, list.items.isEmpty {
                    Hairline()
                    note(String(localized: "No open pull requests."), tint: theme.palette.inkFaint.color)
                } else if list == nil {
                    Hairline()
                    note(String(localized: "Reading pull requests…"), tint: theme.palette.inkFaint.color)
                }
                // The search on a line of its own over the list, as the issues sheet has it, once
                // there's something to look through.
                if let list, !list.items.isEmpty {
                    Hairline()
                    Field(text: $search, prompt: String(localized: "Search pull requests"), icon: Field.search)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        // Escape on a hardware keyboard empties it, as on the Mac.
                        .onKeyPress(.escape) {
                            guard !search.isEmpty else { return .ignored }
                            search = ""
                            return .handled
                        }
                        // Its edges on the rows' words, as the issues sheet's field is on its
                        // headings and cards: in by the rows' own leading, and as far from the lines
                        // above and below as from the card's side.
                        .padding(.leading, Spacing.nested)
                        .padding(Spacing.edge)
                    if found.isEmpty {
                        Hairline()
                        note(String(localized: "No pull request matches."), tint: theme.palette.inkFaint.color)
                    }
                }
                ForEach(found) { item in
                    Hairline()
                    PullRequestRow(item: item, working: item.pane.flatMap(session.pane))
                        .tapAndHold(tap: { tapped(item) }, hold: otherAgents.isEmpty ? nil : {
                            menus.showSheet([.header(String(localized: "#\(item.number) \(item.title)"))] + otherAgents.map { agent in
                                .item(.init(icon: agent.icon, title: String(localized: "Start with \(agent.displayName)")) {
                                    session.startPullRequest(item.number, in: repo.id, agent: agent)
                                })
                            })
                        })
                }
            }
        }
        // The count shows while folded, as on the Mac, so the list is read once on the way in.
        .onAppear { if list == nil { session.askPullRequests(repo.id) } }
    }

    private func note(_ words: String, tint: Color) -> some View {
        Text(words)
            .textStyle(.secondary)
            .foregroundStyle(tint)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.leading, Spacing.nested)
            .padding(.horizontal, Spacing.edge)
            // Room above and below when the words take two lines.
            .padding(.vertical, Spacing.between)
            .frame(minHeight: Size.row)
    }

    private func tapped(_ item: PullRequestList.Item) {
        if let pane = item.pane, session.pane(pane) != nil {
            open(pane)
        } else {
            session.startPullRequest(item.number, in: repo.id)
        }
    }
}

/// A pull request: its number and title, then its checks, author, age and whether it's a draft,
/// and the pane on it if one is.
struct PullRequestRow: View {
    @Environment(\.theme) private var theme
    let item: PullRequestList.Item
    let working: Pane?

    var body: some View {
        // Who works on it in the middle of the whole row, as a pane's mark is.
        HStack(spacing: Spacing.iconGap) {
            VStack(alignment: .leading, spacing: 2) {
                (Text(verbatim: "#\(item.number)  ").foregroundStyle(theme.palette.inkMuted.color)
                    + Text(item.title).foregroundStyle(theme.palette.rowName()))
                    .textStyle(.name)
                    .lineLimit(2)
                HStack(spacing: Spacing.between) {
                    if let check = checkIcon {
                        AkybaIcon(name: check.icon, size: IconSize.inline).foregroundStyle(check.tint)
                    }
                    Text(item.author)
                    if let updated = item.updated {
                        Text(Self.age(updated))
                    }
                    if item.draft { Text("draft").foregroundStyle(theme.palette.inkFaint.color) }
                }
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
                .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let working {
                WorkingMark(pane: working)
            }
        }
        .padding(.leading, Spacing.nested)
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, 12)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    /// How long ago, as the Mac's list says it: "25 min ago", "2 h ago", "2 days ago".
    static func age(_ date: Date, now: Date = .now) -> String {
        let minutes = max(Int(now.timeIntervalSince(date) / 60), 0)
        if minutes < 1 { return String(localized: "just now") }
        if minutes < 60 { return String(localized: "\(minutes) min ago") }
        let hours = minutes / 60
        if hours < 24 { return String(localized: "\(hours) h ago") }
        let days = hours / 24
        return days == 1 ? String(localized: "yesterday") : String(localized: "\(days) days ago")
    }

    /// The checks' icon in the colour that says how they went, as on the Mac.
    private var checkIcon: (icon: String, tint: Color)? {
        switch item.checks {
        case .passing: ("square-check", theme.palette.termGreen.color)
        case .failing: ("square-x", theme.palette.red.color)
        case .pending: ("square-dot", theme.palette.inkMuted.color)
        case .none: nil
        }
    }
}

/// Asks for a group's name: a new group, or a new name for one.
struct GroupNameSheet: View {
    @Environment(\.theme) private var theme
    @Environment(\.closeSheet) private var dismiss
    @State private var text = ""
    @FocusState private var focused: Bool
    @Environment(\.verticalSizeClass) private var heightClass
    @Environment(\.dynamicTypeSize) private var typeSize
    let naming: Naming
    let session: MacSession

    var body: some View {
        let renaming = naming.group != nil
        // Beside the name on a sideways phone, where the keyboard leaves no room for it below.
        let beside = heightClass == .compact && !typeSize.isAccessibilitySize
        let line = beside ? AnyLayout(HStackLayout(spacing: Spacing.between)) : AnyLayout(VStackLayout(spacing: Spacing.between))
        // The playground's dialog: the title at 19, the field 16 under it, then Cancel beside the
        // way on, 16 under what's above them.
        VStack(alignment: .leading, spacing: Spacing.edge) {
            Text(renaming ? "Rename the group" : "New group")
                .textStyle(.title)
                .foregroundStyle(theme.palette.ink.color)
            line {
                Field(text: $text, prompt: String(localized: "Name"))
                    .focused($focused)
                    .submitLabel(.done)
                    .onSubmit(save)
                ButtonGroup {
                    Button(String(localized: "Cancel")) { dismiss() }
                        .buttonStyle(.akyba)
                    Button(renaming ? String(localized: "Rename") : String(localized: "Make group"), action: save)
                        .buttonStyle(.akybaPrimary)
                        .disabled(text.trimmingCharacters(in: .whitespaces).isEmpty)
                }
                .fixedSize(horizontal: beside, vertical: false)
                .frame(maxWidth: beside ? nil : .infinity, alignment: .trailing)
                .padding(.top, beside ? 0 : Spacing.between)
            }
        }
        .padding(Spacing.edge)
        .onAppear {
            text = naming.current
            focused = true
        }
    }

    private func save() {
        let name = text.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        if let group = naming.group {
            session.renameGroup(group, to: name)
        } else {
            session.newGroup(name, in: naming.repo, moving: naming.pane)
        }
        dismiss()
    }
}

/// Who works on a pull request and how, in one mark: the agent's own mark in its state's colour
/// (orange needs you, blue working, green your turn, red an error), as the Mac's rows show it. A
/// pane with no agent keeps the state square.
struct WorkingMark: View {
    @Environment(\.theme) private var theme
    let pane: Pane

    var body: some View {
        Group {
            if let agent = pane.agent {
                AkybaIcon(name: agent.icon, size: IconSize.inline)
                    .foregroundStyle(pane.state.color(theme.palette))
            } else {
                Mark(state: pane.state)
            }
        }
        .accessibilityLabel(Text(Self.words(pane)))
    }

    static func words(_ pane: Pane) -> String {
        let who = pane.agent?.displayName ?? String(localized: "A pane")
        return switch pane.state {
        case .needsYou: String(localized: "\(who) needs you")
        case .working: String(localized: "\(who) is working")
        case .yourTurn: String(localized: "\(who) is done: your turn")
        case .error: String(localized: "\(who) stopped on an error")
        default: String(localized: "\(who) works on it")
        }
    }
}
