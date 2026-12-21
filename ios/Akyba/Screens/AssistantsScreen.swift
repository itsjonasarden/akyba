import SwiftUI

/// Where a Mac's pages lead: to a pane, or to an assistant's conversation. Given on to what opens over
/// them, for a screen that's covered hears too late of what a notification asks for.
struct MacRoutes {
    let pane: (String) -> Void
    let assistant: (String) -> Void
}

/// A Mac's assistants, as its Assistants window lists them: each one's portrait and name, when its next
/// digest comes or what went wrong, and its state's mark. A tap opens its conversation, a hold what can
/// be done with it.
struct AssistantsScreen: View {
    @Environment(\.theme) private var theme
    @Environment(Menus.self) private var menus
    let session: MacSession
    let model: MacScreen.Model
    let routes: MacRoutes

    var body: some View {
        let mac = session.macName ?? session.mac.name
        VStack(spacing: 0) {
            Header(title: String(localized: "Assistants"), subtitle: mac)
            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.between) {
                    if let rows = session.assistants.rows, !rows.isEmpty {
                        VStack(spacing: 0) {
                            ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                                if index > 0 { Hairline() }
                                AssistantLine(row: row, on: session.assistants.isOn(row))
                                    .tapAndHold(tap: { model.assistant = row.id }, hold: { menus.showSheet(actions(row)) })
                            }
                        }
                        .panel()
                    } else {
                        Text(session.assistants.rows == nil ? String(localized: "Waiting for \(mac)…") : String(localized: "No assistants on \(mac). Make one in Akyba there."))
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
        .navigationDestination(item: opened) { first in
            OpenedAssistant(session: session, model: model, first: first, routes: routes)
        }
    }

    private var opened: Binding<String?> {
        Binding { model.assistant } set: { model.assistant = $0 }
    }

    private func actions(_ row: AssistantRow) -> [Menus.Entry] {
        [
            .header(row.name),
            .item(.init(icon: "message-square", title: String(localized: "Open the conversation")) { model.assistant = row.id }),
            .turning(row, in: session),
        ]
    }
}

extension Menus.Entry {
    /// Pauses an assistant, or has it go on.
    @MainActor static func turning(_ row: AssistantRow, in session: MacSession) -> Self {
        let on = session.assistants.isOn(row)
        return .item(.init(icon: on ? "stop" : "rotate-ccw", title: on ? String(localized: "Pause") : String(localized: "Resume")) {
            session.whenConnected { session.assistants.turn(row.id, on: !on) }
        })
    }
}

/// The conversation the model says is open. SwiftUI keeps showing what a destination opened with, so
/// this looks by itself: a notification's assistant takes the open one's place.
struct OpenedAssistant: View {
    let session: MacSession
    let model: MacScreen.Model
    let first: String
    let routes: MacRoutes

    var body: some View {
        let id = model.assistant ?? first
        AssistantScreen(session: session, id: id, mac: model, routes: routes)
            .id(id)
            .opensWhatsAsked(of: session, routes)
    }
}

/// What the Mac couldn't do, at a screen's foot, for a moment.
struct AssistantNotice: View {
    let session: MacSession

    var body: some View {
        VStack(spacing: 0) {
            if let notice = session.notice {
                BannerLine(banner: .init(icon: "circle-alert", words: notice, tint: .red))
                    .framesScreen()
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)
            }
        }
        .task(id: session.notice) {
            guard session.notice != nil, (try? await Task.sleep(for: .seconds(4))) != nil else { return }
            session.notice = nil
        }
    }
}

/// An assistant in the list.
private struct AssistantLine: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    let row: AssistantRow
    let on: Bool

    var body: some View {
        HStack(spacing: Spacing.row) {
            PersonaPortrait(persona: row.persona)
            VStack(alignment: .leading, spacing: Spacing.chip) {
                Text(row.name)
                    .textStyle(.name)
                    .foregroundStyle(on ? theme.palette.ink.color : theme.palette.inkMuted.color)
                    .lineLimit(typeSize.isAccessibilitySize ? 3 : 1)
                if let problem = row.problem {
                    Text(problem)
                        .closeLines()
                        .foregroundStyle(theme.palette.red.color)
                        .lineLimit(typeSize.isAccessibilitySize ? 5 : 2)
                } else if !on {
                    Text("Paused").foregroundStyle(theme.palette.inkFaint.color)
                } else if let next = row.nextDigest {
                    Text("Next digest: \(AssistantShape.next(next))").foregroundStyle(theme.palette.inkMuted.color)
                }
            }
            .textStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let state = row.state { Mark(state: state) }
        }
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, Spacing.row)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("assistant-" + row.id)
    }
}

/// The way in from the Mac's page: whose turn it is among its assistants, with that state's mark.
struct AssistantsWayIn: View {
    @Environment(\.theme) private var theme
    let rows: [AssistantRow]
    let open: () -> Void

    var body: some View {
        let most = AssistantRow.most(rows)
        Button(action: open) {
            HStack(spacing: Spacing.iconGap) {
                AkybaIcon(name: "inbox", size: IconSize.inline)
                    .foregroundStyle(theme.palette.inkMuted.color)
                Text(words(most))
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkMuted.color)
                    .multilineTextAlignment(.leading)
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let most { Mark(state: most.state) }
                RowChevron()
            }
            .padding(.horizontal, Spacing.edge)
            .padding(.vertical, Spacing.between)
            .frame(minHeight: Size.row)
        }
        .buttonStyle(RowStyle())
        .panel()
        .accessibilityElement(children: .combine)
        .accessibilityLabel(Text("Assistants: \(words(most))"))
        .accessibilityIdentifier("assistants")
    }

    private func words(_ most: (state: AgentState, who: [AssistantRow])?) -> String {
        let names = (most?.who ?? rows).map(\.name).formatted(.list(type: .and))
        let several = (most?.who.count ?? 0) > 1
        return switch most?.state {
        case .error: String(localized: "\(names) can't read a source")
        case .needsYou: several ? String(localized: "\(names) need you") : String(localized: "\(names) needs you")
        case .yourTurn: several ? String(localized: "\(names) have news") : String(localized: "\(names) has news")
        case .working: several ? String(localized: "\(names) are working") : String(localized: "\(names) is working")
        default: names
        }
    }
}
