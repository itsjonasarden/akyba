import SwiftUI

/// One pane, live: its terminal at this phone's size, what the Mac shows beside it, and what its
/// agent waits for. A row at the bottom switches to the repo's other panes.
struct PaneScreen: View {
    @Environment(\.theme) private var theme
    @State private var model: Model
    let session: MacSession

    init(session: MacSession, paneID: String) {
        self.session = session
        _model = State(initialValue: Model(paneID: paneID))
    }

    var body: some View {
        VStack(spacing: 0) {
            if let pane = session.pane(model.paneID) {
                DetailChips(details: pane.details)
                    .padding(.vertical, Space.step2)

                if ActionBar.shows(for: pane) {
                    ActionBar(
                        pane: pane,
                        answer: { allow in session.answer(pane.id, allow: allow) },
                        fixCI: { session.fixCI(pane.id) },
                        sendReviewComments: { session.sendReviewComments(pane.id) }
                    )
                }
            }

            TerminalSurface(pane: model.paneID, session: session, palette: theme.palette)
                .id(model.paneID)
                .padding(.horizontal, Space.step2)

            PaneSwitcher(
                panes: siblings,
                current: model.paneID,
                choose: { model.paneID = $0 }
            )
        }
        .background(theme.palette.surface.color)
        .navigationTitle(session.pane(model.paneID)?.name ?? "")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button(String(localized: "Write a message"), systemImage: "square.and.pencil") { model.isComposing = true }
            }
        }
        .sheet(isPresented: $model.isComposing) {
            ComposeSheet { text in
                session.paste(text, into: model.paneID)
                session.type(Array("\r".utf8), into: model.paneID)
                model.isComposing = false
            }
        }
    }

    /// The other panes in this pane's repo.
    private var siblings: [Pane] {
        guard let repo = session.pane(model.paneID)?.repo else { return [] }
        return session.panes.filter { $0.repo == repo }
    }
}

/// The repo's panes, one tap apart.
private struct PaneSwitcher: View {
    @Environment(\.theme) private var theme
    let panes: [Pane]
    let current: String
    let choose: (String) -> Void

    var body: some View {
        if panes.count > 1 {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: Space.step2) {
                    ForEach(panes) { pane in
                        Button { choose(pane.id) } label: {
                            HStack(spacing: Space.step2) {
                                StatusDot(state: pane.state)

                                Text(pane.name)
                                    .textStyle(.meta)
                                    .lineLimit(1)
                            }
                            .padding(.horizontal, Space.step3)
                            .frame(height: 32)
                            .foregroundStyle(theme.palette.ink.color)
                            .background(
                                pane.id == current ? theme.palette.controlPressed.color : theme.palette.control.color,
                                in: RoundedRectangle(cornerRadius: theme.corner(Radius.sm))
                            )
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(Space.step3)
            }
            .background(theme.palette.surfaceRaised.color)
        }
    }
}

/// A longer message to the pane's agent, sent as a paste and Return.
private struct ComposeSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    let send: (String) -> Void

    var body: some View {
        NavigationStack {
            TextEditor(text: $text)
                .padding(Space.step4)
                .navigationTitle(String(localized: "Message"))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(String(localized: "Cancel")) { dismiss() }
                    }

                    ToolbarItem(placement: .confirmationAction) {
                        Button(String(localized: "Send")) { send(text) }
                            .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
        }
        .presentationDetents([.medium, .large])
    }
}
