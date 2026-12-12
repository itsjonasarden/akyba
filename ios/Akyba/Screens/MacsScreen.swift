import SwiftUI

/// The Macs this phone connects to. The first screen.
struct MacsScreen: View {
    @Environment(MacList.self) private var macs
    @Environment(\.theme) private var theme
    @State private var model = Model()

    var body: some View {
        NavigationStack(path: $model.path) {
            Group {
                if macs.macs.isEmpty {
                    EmptyMacs(addMac: { model.isAdding = true })
                } else {
                    MacRows(macs: macs.macs, remove: macs.remove)
                }
            }
            .background(theme.palette.ground.color)
            .navigationTitle(String(localized: "Your Macs"))
            .toolbar {
                ToolbarItem(placement: .primaryAction) {
                    Button(String(localized: "Add Mac"), systemImage: "plus") { model.isAdding = true }
                }

                ToolbarItem(placement: .secondaryAction) {
                    ThemeMenu()
                }
            }
            .navigationDestination(for: SavedMac.self) { mac in
                MacScreen(session: macs.session(for: mac))
            }
            .sheet(isPresented: $model.isAdding) {
                AddMacSheet { name, address in
                    let mac = macs.add(name: name, address: address)
                    model.isAdding = false
                    model.path.append(mac)
                }
            }
        }
        .tint(theme.palette.blue.color)
        .onAppear { model.openForTesting(macs) }
    }
}

private struct EmptyMacs: View {
    @Environment(\.theme) private var theme
    let addMac: () -> Void

    var body: some View {
        VStack(spacing: Space.step5) {
            Spacer()

            Text(String(localized: "Use Akyba from your phone"))
                .textStyle(.title)
                .foregroundStyle(theme.palette.ink.color)

            Text(String(localized: "Turn on Settings → Phone in Akyba on your Mac, then add the Mac here. Your Mac asks you to allow this phone once."))
                .textStyle(.body)
                .foregroundStyle(theme.palette.inkMuted.color)
                .multilineTextAlignment(.center)

            BarButton(title: String(localized: "Add Mac"), primary: true, action: addMac)

            Spacer()
        }
        .padding(Space.step6)
    }
}

private struct MacRows: View {
    @Environment(\.theme) private var theme
    let macs: [SavedMac]
    let remove: (SavedMac) -> Void

    var body: some View {
        List {
            ForEach(macs) { mac in
                NavigationLink(value: mac) {
                    VStack(alignment: .leading, spacing: Space.step0) {
                        Text(mac.name)
                            .textStyle(.name)
                            .foregroundStyle(theme.palette.ink.color)

                        Text(mac.address)
                            .textStyle(.meta)
                            .foregroundStyle(theme.palette.inkMuted.color)
                    }
                }
                .swipeActions {
                    Button(String(localized: "Remove"), role: .destructive) { remove(mac) }
                }
                .listRowBackground(theme.palette.surfaceRaised.color)
            }
        }
        .scrollContentBackground(.hidden)
    }
}

/// Picks the theme, as on the Mac.
private struct ThemeMenu: View {
    @AppStorage("theme") private var theme = Theme.cyberdeck.rawValue

    var body: some View {
        Menu(String(localized: "Theme"), systemImage: "paintpalette") {
            Picker(String(localized: "Theme"), selection: $theme) {
                ForEach(Theme.allCases) { option in
                    Text(option.name).tag(option.rawValue)
                }
            }
        }
    }
}

/// Adds a Mac by its address. Once Akyba has its own Tailscale, Macs are found by themselves.
private struct AddMacSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var address = ""
    let add: (String, String) -> Void

    var body: some View {
        NavigationStack {
            Form {
                TextField(String(localized: "Name"), text: $name, prompt: Text(String(localized: "Studio")))

                TextField(String(localized: "Address"), text: $address, prompt: Text("127.0.0.1:7377"))
                    .keyboardType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
            }
            .navigationTitle(String(localized: "Add Mac"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(String(localized: "Cancel")) { dismiss() }
                }

                ToolbarItem(placement: .confirmationAction) {
                    Button(String(localized: "Add")) {
                        add(name.isEmpty ? String(localized: "My Mac") : name, address)
                    }
                    .disabled(address.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
        }
        .presentationDetents([.medium])
    }
}
