import SwiftUI

/// The agent's commands that match what's typed, right above the message box: name and what it
/// does, the closest first. A tap fills the box with the command and a space, so words can follow.
struct CommandSuggestions: View {
    @Environment(\.theme) private var theme
    let commands: [SlashCommands.Command]
    let typed: String
    let pick: (SlashCommands.Command) -> Void

    /// The command being typed: "/" and what follows, until the first space.
    static func typed(_ draft: String) -> String? {
        guard draft.hasPrefix("/"), !draft.contains(" "), !draft.contains("\n") else { return nil }
        return String(draft.dropFirst())
    }

    var body: some View {
        let found = Self.matching(commands, typed)
        if !found.isEmpty {
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(Array(found.enumerated()), id: \.element.id) { index, command in
                        if index > 0 { Hairline() }
                        Button { pick(command) } label: {
                            HStack(alignment: .firstTextBaseline, spacing: Spacing.iconGap) {
                                Text(command.name)
                                    .font(.custom("JetBrainsMonoRoman-Regular", size: 14, relativeTo: .body))
                                    .foregroundStyle(index == 0 ? theme.palette.blue.color : theme.palette.ink.color)
                                    .lineLimit(1)
                                    .layoutPriority(1)
                                Text(command.description)
                                    .textStyle(.secondary)
                                    .foregroundStyle(theme.palette.inkMuted.color)
                                    .lineLimit(1)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .padding(.horizontal, Spacing.iconGap)
                            .frame(minHeight: Size.target)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .frame(maxHeight: Size.target * 4.5)
            .fixedSize(horizontal: false, vertical: found.count <= 4)
            .panel()
        }
    }

    /// Names starting with what's typed first, then names containing it, then descriptions.
    static func matching(_ commands: [SlashCommands.Command], _ typed: String) -> [SlashCommands.Command] {
        guard !typed.isEmpty else { return commands }
        let query = typed.lowercased()
        let name = { (command: SlashCommands.Command) in String(command.name.dropFirst()).lowercased() }
        let starts = commands.filter { name($0).hasPrefix(query) }
        let contains = commands.filter { !name($0).hasPrefix(query) && name($0).contains(query) }
        let described = commands.filter { !name($0).contains(query) && $0.description.lowercased().contains(query) }
        return starts + contains + described
    }
}
