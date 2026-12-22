import SwiftUI

/// The versions of what an assistant was told, newest first: what changed, when and by whom. Unfolded,
/// what going back would change, marked as a diff marks it, and Restore.
struct VersionsScreen: View {
    @Environment(\.theme) private var theme
    let session: MacSession
    let id: String
    @State private var unfolded: Int?

    var body: some View {
        let setup = session.assistants.setup(of: id)
        VStack(spacing: 0) {
            Header(title: String(localized: "Versions"), subtitle: session.assistants.row(id)?.name)
            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.chip) {
                    if let setup {
                        if setup.versions.isEmpty {
                            note(String(localized: "Nothing changed yet. Each time what it does changes, it's kept here."))
                        }
                        ForEach(Array(setup.versions.enumerated()), id: \.element.id) { index, version in
                            VersionRow(version: version, newest: index == 0, unfolded: unfolded == version.version, unfold: {
                                unfolded = unfolded == version.version ? nil : version.version
                            }) {
                                session.whenConnected { session.assistants.change(id, .restore(version: version.version)) }
                                unfolded = nil
                            }
                        }
                    } else {
                        note(session.status == .connected ? String(localized: "Reading its versions…") : String(localized: "Waiting for \(session.macName ?? session.mac.name)…"))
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
        .onAppear { session.assistants.askSetup(id) }
        .onChange(of: session.status) { _, status in if status == .connected { session.assistants.askSetup(id) } }
        #if DEBUG
        .task { if Scripted.unfoldsJob != nil { unfolded = setup?.versions.dropFirst().first?.version } }
        #endif
    }

    private func note(_ words: String) -> some View {
        Text(words).textStyle(.secondary).foregroundStyle(theme.palette.inkFaint.color)
    }
}

private struct VersionRow: View {
    @Environment(\.theme) private var theme
    let version: AssistantSetup.Version
    /// The newest is how it is now: nothing in it is marked, and there's nothing to go back to.
    let newest: Bool
    let unfolded: Bool
    let unfold: () -> Void
    let restore: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button(action: unfold) {
                HStack(spacing: Spacing.row) {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(version.changed).closeLines().textStyle(.body).foregroundStyle(theme.palette.ink.color)
                            .fixedSize(horizontal: false, vertical: true)
                        Text([version.when, version.by].filter { !$0.isEmpty }.joined(separator: " · "))
                            .textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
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
            if unfolded {
                VStack(alignment: .leading, spacing: Spacing.row) {
                    if !newest {
                        Text("What going back would change").textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                    }
                    if !version.text.isEmpty { part(String(localized: "What it does")) { marked(version.text) } }
                    if !version.jobs.isEmpty {
                        part(String(localized: "What it does on its own")) {
                            VStack(alignment: .leading, spacing: Spacing.chip) {
                                ForEach(Array(version.jobs.enumerated()), id: \.offset) { _, line in marked([line]) }
                            }
                        }
                    }
                    if !newest {
                        Button(String(localized: "Restore"), action: restore)
                            .buttonStyle(.akybaCompact)
                            .frame(maxWidth: .infinity, alignment: .trailing)
                    }
                }
                .padding(.top, Spacing.chip)
                .padding(.bottom, Spacing.row)
            }
        }
        .padding(.horizontal, Spacing.row)
        .background(Fill.slab, in: Rectangle())
    }

    private func part(_ title: String, @ViewBuilder words: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: Spacing.chip) {
            Text(title).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
            words()
        }
    }

    /// Runs of words as a diff marks them: green for what going back brings, red and struck out for what
    /// it takes away.
    private func marked(_ runs: [AssistantSetup.Marked]) -> some View {
        var words = AttributedString()
        for run in runs {
            var part = AttributedString(run.words)
            switch run.side {
            case .both: part.foregroundColor = theme.palette.inkBody.color
            case .then: part.foregroundColor = theme.palette.green.color
            case .now:
                part.foregroundColor = theme.palette.red.color
                part.strikethroughStyle = .single
            }
            words += part
        }
        return Text(words).closeLines().textStyle(.body).fixedSize(horizontal: false, vertical: true)
    }
}
