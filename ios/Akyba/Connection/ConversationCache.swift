import Foundation

/// The newest page of each pane's conversation, kept on this phone between launches, so a pane
/// opens onto what it said last while the Mac sends what it says now. One file per Mac and pane
/// in Caches (iOS may empty it, and then the Mac's page is all there is), the oldest dropped past
/// a few megabytes, a Mac's all dropped when it's removed or stops knowing this phone.
actor ConversationCache {
    private enum Constants {
        /// A page as the Mac sends one: the newest turns are all a pane opens onto.
        static let turns = 40
        /// Enough for a few dozen panes' pages, little next to what iOS keeps in Caches.
        static let most = 8 << 20
    }

    /// A page, and the pane it was kept for: a Mac that started again can give its id to another.
    struct Entry: Codable, Equatable, Sendable {
        let repo: String
        let agent: Agent?
        let page: Conversation
    }

    private let folder: URL

    init(folder: URL = URL.cachesDirectory.appending(path: "conversations", directoryHint: .isDirectory)) {
        self.folder = folder
    }

    /// Every page kept for a Mac, by pane.
    func entries(of mac: UUID) -> [String: Entry] {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder(of: mac), includingPropertiesForKeys: nil)) ?? []
        var entries: [String: Entry] = [:]
        for file in files {
            guard let data = try? Data(contentsOf: file), let entry = try? JSONDecoder().decode(Entry.self, from: data) else { continue }
            entries[entry.page.pane] = entry
        }
        return entries
    }

    /// The panes whose pages were kept most recently first: the ones this phone reads.
    func recent(of mac: UUID) -> [String] {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder(of: mac), includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        return files
            .map { ($0, (try? $0.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast) }
            .sorted { $0.1 > $1.1 }
            .compactMap { $0.0.deletingPathExtension().lastPathComponent.removingPercentEncoding }
    }

    /// Keeps a pane's newest page, its newest turns only.
    func save(_ page: Conversation, repo: String, mac: UUID) {
        let entry = Entry(repo: repo, agent: page.agent, page: Self.newest(page))
        guard let data = try? JSONEncoder().encode(entry) else { return }
        try? FileManager.default.createDirectory(at: folder(of: mac), withIntermediateDirectories: true)
        try? data.write(to: file(of: page.pane, mac: mac), options: .atomic)
        trim()
    }

    /// Drops the pages of panes the Mac no longer has.
    func keep(only panes: Set<String>, of mac: UUID) {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder(of: mac), includingPropertiesForKeys: nil)) ?? []
        for file in files where !panes.contains(file.deletingPathExtension().lastPathComponent.removingPercentEncoding ?? "") {
            try? FileManager.default.removeItem(at: file)
        }
    }

    /// Forgets everything kept for a Mac.
    func remove(_ mac: UUID) {
        try? FileManager.default.removeItem(at: folder(of: mac))
    }

    /// A page's newest turns, with what to ask for to go back from them.
    nonisolated static func newest(_ page: Conversation) -> Conversation {
        guard page.turns.count > Constants.turns else { return page }
        let turns = Array(page.turns.suffix(Constants.turns))
        let ids = Set(turns.map(\.id))
        var newest = Conversation(pane: page.pane, agent: page.agent, turns: turns, earlier: turns.first?.id, truncatedTurns: page.truncatedTurns.filter(ids.contains))
        newest.agents = page.agents
        newest.agentID = page.agentID
        newest.model = page.model
        newest.context = page.context
        newest.session = page.session
        return newest
    }

    /// Past the most, the pages kept longest ago go first, whichever Mac they're from.
    private func trim() {
        let keys: Set<URLResourceKey> = [.contentModificationDateKey, .fileSizeKey, .isRegularFileKey]
        guard let walk = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: Array(keys)) else { return }
        var files: [(url: URL, date: Date, size: Int)] = []
        for case let url as URL in walk {
            guard let values = try? url.resourceValues(forKeys: keys), values.isRegularFile == true else { continue }
            files.append((url, values.contentModificationDate ?? .distantPast, values.fileSize ?? 0))
        }
        var total = files.reduce(0) { $0 + $1.size }
        for file in files.sorted(by: { $0.date < $1.date }) where total > Constants.most {
            try? FileManager.default.removeItem(at: file.url)
            total -= file.size
        }
    }

    private func folder(of mac: UUID) -> URL {
        folder.appending(path: mac.uuidString, directoryHint: .isDirectory)
    }

    private func file(of pane: String, mac: UUID) -> URL {
        let name = pane.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? pane
        return folder(of: mac).appending(path: name + ".json")
    }
}
