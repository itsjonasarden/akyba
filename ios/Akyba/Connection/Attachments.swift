import CryptoKit
import Foundation
import UIKit
import UniformTypeIdentifiers

/// What goes with a pane's next message: files picked on the phone (photos, videos, anything from
/// Files). Each is sent to the Mac as soon as it's picked, one at a time and in small frames, so a
/// big one never holds up the terminal; the Mac keeps it until the message names it, and taking a
/// chip off removes it there too.
@MainActor @Observable
final class Attachments {
    struct Item: Identifiable, Equatable {
        enum Stage: Equatable {
            /// Picked, waiting its turn to go.
            case waiting
            /// On its way, this far along.
            case sending(Double)
            /// On the Mac, ready to go with the message.
            case ready
            /// Refused or lost, in the Mac's words.
            case failed(String)
        }

        let id: String
        let name: String
        let size: Int
        let type: UTType?
        /// A small picture of a photo, for its chip.
        let thumbnail: UIImage?
        var stage: Stage

        /// The kind's icon, for a chip: what it is without a word for it.
        var icon: String { Attachments.icon(for: type) }

        /// How far along it is while it's on its way (none yet counts as the start).
        var progress: Double? {
            switch stage {
            case .waiting: 0
            case .sending(let progress): progress
            case .ready, .failed: nil
            }
        }

        /// Why it can't go, in the Mac's words.
        var failure: String? {
            if case .failed(let words) = stage { words } else { nil }
        }
    }

    /// The largest video the Mac takes, and any other file; the Mac checks again and says why.
    static let mostVideo = 500 * 1024 * 1024
    static let mostFile = 100 * 1024 * 1024
    /// How much goes in one frame: small enough that keystrokes and the terminal's output get
    /// through between them.
    private static let frame = 64 * 1024

    /// Each pane's attachments, in the order they show and go.
    private(set) var byPane: [String: [Item]] = [:]
    /// The files picked, copied into the app's temporary folder, until the Mac has them.
    @ObservationIgnored private var files: [String: (pane: String, url: URL, mime: String)] = [:]
    @ObservationIgnored private var queue: [String] = []
    @ObservationIgnored private var current: String?
    /// How a message reaches the Mac, and the link the bytes go over; set by the session.
    @ObservationIgnored var send: (PhoneMessage) -> Void = { _ in }
    @ObservationIgnored var link: () -> (any MacLink)? = { nil }

    func items(in pane: String) -> [Item] {
        byPane[pane] ?? []
    }

    /// Whether some are still on their way: the message waits for them.
    func sending(in pane: String) -> Bool {
        items(in: pane).contains { item in
            switch item.stage {
            case .waiting, .sending: true
            case .ready, .failed: false
            }
        }
    }

    /// Whether some are ready to go: a message can be only them.
    func ready(in pane: String) -> Bool {
        items(in: pane).contains { $0.stage == .ready }
    }

    /// Adds a file of the app's own (in its temporary folder, removed once sent) to a pane's next
    /// message.
    func add(_ url: URL, name: String, mime: String, thumbnail: UIImage? = nil, to pane: String) {
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        let id = UUID().uuidString.prefix(8).lowercased()
        if let refused = Self.refusal(size: size, mime: mime) {
            try? FileManager.default.removeItem(at: url)
            byPane[pane, default: []].append(Item(id: id, name: name, size: size, type: Self.type(mime: mime, name: name), thumbnail: thumbnail, stage: .failed(refused)))
            return
        }
        files[id] = (pane, url, mime)
        queue.append(id)
        byPane[pane, default: []].append(Item(id: id, name: name, size: size, type: Self.type(mime: mime, name: name), thumbnail: thumbnail, stage: .waiting))
        next()
    }

    /// A file too big to send, shown as its chip with why, without copying it first.
    func refuse(name: String, size: Int, mime: String, in pane: String) {
        let id = UUID().uuidString.prefix(8).lowercased()
        let words = Self.refusal(size: size, mime: mime) ?? String(localized: "Akyba couldn't read \(name).")
        byPane[pane, default: []].append(Item(id: id, name: name, size: size, type: Self.type(mime: mime, name: name), thumbnail: nil, stage: .failed(words)))
    }

    /// Why a file of this size can't go, in the Mac's words; nil when it can.
    static func refusal(size: Int, mime: String) -> String? {
        if mime.hasPrefix("video/") {
            return size > mostVideo ? String(localized: "That's too big to send: videos up to 500 MB.") : nil
        }
        return size > mostFile ? String(localized: "That's too big to send: files up to 100 MB.") : nil
    }

    /// Takes one off: stopped if it's on its way, removed from the Mac if it's there.
    func remove(_ id: String, from pane: String) {
        guard let item = items(in: pane).first(where: { $0.id == id }) else { return }
        byPane[pane]?.removeAll { $0.id == id }
        if byPane[pane]?.isEmpty == true { byPane[pane] = nil }
        queue.removeAll { $0 == id }
        if current == id {
            current = nil
            send(.uploadCancel(upload: id))
        } else if item.stage == .ready {
            send(.uploadRemove(upload: id))
        }
        forget(id)
        next()
    }

    /// The ones ready, for the message going now, in the order they show; the pane's row empties.
    func take(for pane: String) -> [String] {
        let ready = items(in: pane).filter { $0.stage == .ready }.map(\.id)
        byPane[pane] = nil
        return ready
    }

    // MARK: The Mac's answers

    /// The Mac is ready for its bytes: they go in frames, then the checksum.
    func macReady(_ id: String) {
        guard current == id, let file = files[id], let link = link() else { return }
        let size = max(items(in: file.pane).first { $0.id == id }?.size ?? 1, 1)
        Task {
            guard let handle = try? FileHandle(forReadingFrom: file.url) else {
                let name = items(in: file.pane).first { $0.id == id }?.name ?? ""
                failed(id, message: String(localized: "Akyba couldn't read \(name)."))
                return
            }
            defer { try? handle.close() }
            var hasher = SHA256()
            var sent = 0
            var shown = 0.0
            while current == id {
                guard let chunk = try? handle.read(upToCount: Self.frame), !chunk.isEmpty else { break }
                hasher.update(data: chunk)
                await link.send(bytes: Frame.make(pane: "up:" + id, bytes: chunk))
                sent += chunk.count
                let progress = Double(sent) / Double(size)
                // A step a percent at a time: the chip needn't draw every frame.
                if progress - shown >= 0.01 || sent == size {
                    shown = progress
                    set(id, in: file.pane, to: .sending(progress))
                }
            }
            guard current == id else { return }
            let digest = hasher.finalize().map { String(format: "%02x", $0) }.joined()
            await link.send(.uploadDone(upload: id, sha256: digest))
        }
    }

    func arrived(_ id: String) {
        guard let pane = files[id]?.pane else { return }
        set(id, in: pane, to: .ready)
        forget(id)
        if current == id { current = nil }
        next()
    }

    func failed(_ id: String, message: String) {
        guard let pane = files[id]?.pane else { return }
        let name = items(in: pane).first { $0.id == id }?.name ?? ""
        set(id, in: pane, to: .failed(message.isEmpty ? String(localized: "Akyba couldn't send \(name).") : message))
        forget(id)
        queue.removeAll { $0 == id }
        if current == id { current = nil }
        next()
    }

    /// The connection dropped: what was on its way goes again from the start once it's back.
    func connectionLost() {
        guard let id = current, let pane = files[id]?.pane else { return }
        current = nil
        queue.insert(id, at: 0)
        set(id, in: pane, to: .waiting)
    }

    /// The Mac welcomed this phone again: carry on.
    func connected() {
        next()
    }

    // MARK: Inside

    private func next() {
        guard current == nil, link() != nil else { return }
        while let id = queue.first {
            queue.removeFirst()
            guard let file = files[id], let item = items(in: file.pane).first(where: { $0.id == id }) else { continue }
            current = id
            send(.upload(pane: file.pane, upload: id, name: item.name, mime: file.mime, size: item.size, insert: "none"))
            return
        }
    }

    private func set(_ id: String, in pane: String, to stage: Item.Stage) {
        guard let index = byPane[pane]?.firstIndex(where: { $0.id == id }) else { return }
        byPane[pane]?[index].stage = stage
    }

    private func forget(_ id: String) {
        guard let file = files.removeValue(forKey: id) else { return }
        // Its own folder from `place(for:)`, or only the file: never the temporary folder itself.
        let folder = file.url.deletingLastPathComponent()
        try? FileManager.default.removeItem(at: folder.deletingLastPathComponent().lastPathComponent == "attachments" ? folder : file.url)
    }

    // MARK: Kinds

    static func type(mime: String, name: String) -> UTType? {
        UTType(filenameExtension: (name as NSString).pathExtension) ?? UTType(mimeType: mime)
    }

    /// The icon for a kind of file, the same kinds the Mac's file tree marks.
    static func icon(for type: UTType?) -> String {
        guard let type else { return "file" }
        if type.conforms(to: .image) { return "image" }
        if type.conforms(to: .audiovisualContent) { return "camera" }
        if type.conforms(to: .spreadsheet) || type.conforms(to: .commaSeparatedText) || type.conforms(to: .tabSeparatedText) { return "table-2" }
        if type.conforms(to: .archive) { return "file-archive" }
        if type.conforms(to: .sourceCode) || type.conforms(to: .json) || type.conforms(to: .xml) || type.conforms(to: .html) { return "file-code" }
        if type.conforms(to: .text) || type.conforms(to: .compositeContent) || type.conforms(to: .presentation) { return "file-text" }
        return "file"
    }

    /// A folder of the app's own for one picked file, which keeps its name.
    nonisolated static func place(for name: String) -> URL {
        let folder = FileManager.default.temporaryDirectory.appending(path: "attachments/" + UUID().uuidString)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder.appending(path: name.isEmpty ? "File" : name)
    }

    /// A picture's small version, for its chip.
    static func thumbnail(of url: URL) -> UIImage? {
        UIImage(contentsOfFile: url.path(percentEncoded: false))?.preparingThumbnail(of: CGSize(width: 96, height: 96))
    }

    #if DEBUG
    /// For scripted screenshots (`Scripted.showsAttachments`): a row with each kind and stage.
    func showcase(in pane: String) {
        let made: [(String, Int, String, Item.Stage)] = [
            ("design notes.pdf", 2_400_000, "application/pdf", .ready),
            ("devices.xlsx", 380_000, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", .sending(0.42)),
            ("demo.mov", 640_000_000, "video/quicktime", .failed(String(localized: "That's too big to send: videos up to 500 MB."))),
            ("logs.zip", 18_200_000, "application/zip", .waiting),
        ]
        byPane[pane] = made.map { name, size, mime, stage in
            Item(id: UUID().uuidString, name: name, size: size, type: Self.type(mime: mime, name: name), thumbnail: nil, stage: stage)
        }
    }
    #endif
}
