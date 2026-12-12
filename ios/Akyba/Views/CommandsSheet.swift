import SwiftUI

/// An agent's slash commands, from the bottom: a search field, then the commands by where they
/// come from (the agent's own, the project's, yours, plugins'). Picking one puts it in the box.
struct CommandsSheet: View {
    @Environment(\.theme) private var theme
    @Environment(\.dismiss) private var dismiss
    @State private var search = ""
    @FocusState private var searching: Bool
    let commands: [SlashCommands.Command]
    let pick: (SlashCommands.Command) -> Void

    var body: some View {
        let found = search.isEmpty ? commands : commands.filter {
            $0.name.localizedCaseInsensitiveContains(search) || $0.description.localizedCaseInsensitiveContains(search)
        }
        VStack(spacing: 0) {
            AkybaField(text: $search, prompt: String(localized: "Search commands"))
                .focused($searching)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .padding(Spacing.edge)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: Spacing.between) {
                    ForEach(Self.sections, id: \.source) { section in
                        let rows = found.filter { ($0.source ?? "builtin") == section.source }
                        if !rows.isEmpty {
                            SectionLabel(text: section.title).padding(.top, Spacing.between)
                            VStack(spacing: 0) {
                                ForEach(Array(rows.enumerated()), id: \.element.id) { index, command in
                                    if index > 0 { Hairline() }
                                    row(command)
                                }
                            }
                            .panel()
                        }
                    }
                    if found.isEmpty {
                        Text("No command matches.")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                    }
                }
                .padding(.horizontal, Spacing.edge)
                .padding(.bottom, Spacing.group)
            }
        }
        .background(theme.palette.ground.color)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        // Square and opaque, as Akyba's own sheets, not iOS's rounded glass.
        .presentationCornerRadius(0)
        .presentationBackground(theme.palette.ground.color)
    }

    private static let sections: [(source: String, title: String)] = [
        ("builtin", String(localized: "Commands")),
        ("project", String(localized: "This project")),
        ("user", String(localized: "Yours")),
        ("plugin", String(localized: "Plugins")),
    ]

    private func row(_ command: SlashCommands.Command) -> some View {
        Button {
            pick(command)
            dismiss()
        } label: {
            VStack(alignment: .leading, spacing: 4) {
                Text(command.name)
                    .font(.custom("JetBrainsMonoRoman-Regular", size: 15, relativeTo: .body))
                    .foregroundStyle(theme.palette.ink.color)
                if !command.description.isEmpty {
                    Text(command.description)
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .lineLimit(2)
                }
            }
            .padding(.horizontal, Spacing.edge)
            .padding(.top, 10)
            .padding(.bottom, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
