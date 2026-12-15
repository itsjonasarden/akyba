import AVFoundation
import Network
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Something picked on the phone, ready to send: a file of the app's own (in a folder of its own,
/// under its name), its type, and a small picture for a photo's chip. A video is made small first
/// (720p H.264), so it travels well over the tailnet.
enum MediaPick {
    struct Ready {
        let url: URL
        let name: String
        let mime: String
        var thumbnail: UIImage?
    }

    static func load(_ item: PhotosPickerItem) async -> Ready? {
        let types = item.supportedContentTypes
        if types.contains(where: { $0.conforms(to: .movie) }) {
            guard let movie = try? await item.loadTransferable(type: Movie.self) else { return nil }
            defer { try? FileManager.default.removeItem(at: movie.url) }
            let out = Attachments.place(for: "Video.mp4")
            guard await smaller(movie.url, to: out) else { return nil }
            return Ready(url: out, name: "Video.mp4", mime: "video/mp4")
        }
        guard let data = try? await item.loadTransferable(type: Data.self) else { return nil }
        let type = types.first { $0.conforms(to: .image) } ?? .jpeg
        return photo(data, type: type)
    }

    /// A photo's bytes (from the library or the camera) as a file to send.
    static func photo(_ data: Data, type: UTType) -> Ready? {
        let name = "Photo.\(type.preferredFilenameExtension ?? "jpg")"
        let url = Attachments.place(for: name)
        guard (try? data.write(to: url)) != nil else { return nil }
        let thumbnail = UIImage(data: data)?.preparingThumbnail(of: CGSize(width: 96, height: 96))
        return Ready(url: url, name: name, mime: type.preferredMIMEType ?? "image/jpeg", thumbnail: thumbnail)
    }

    /// A file from Files (or dropped from another app) copied to the app's own, under its name;
    /// nil when it can't be read. `type` is what it was read as, for a name without an extension
    /// (a dropped item's temporary file): the name gets that type's, so the agent knows what it is.
    /// Blocks: call it off the main thread.
    nonisolated static func copy(_ url: URL, scoped: Bool, as type: UTType? = nil) -> Ready? {
        let reading = scoped && url.startAccessingSecurityScopedResource()
        defer { if reading { url.stopAccessingSecurityScopedResource() } }
        let name = named(url.lastPathComponent, as: type)
        let out = Attachments.place(for: name)
        guard (try? FileManager.default.copyItem(at: url, to: out)) != nil else { return nil }
        let mime = UTType(filenameExtension: (name as NSString).pathExtension)?.preferredMIMEType ?? "application/octet-stream"
        return Ready(url: out, name: name, mime: mime)
    }

    /// A name with an extension: its own, or else `type`'s.
    nonisolated static func named(_ name: String, as type: UTType?) -> String {
        guard (name as NSString).pathExtension.isEmpty, let ending = type?.preferredFilenameExtension else { return name }
        return name + "." + ending
    }

    /// What to read a dropped item as, from the types it offers: a picture as a real image file
    /// (PNG, JPEG, HEIC…), never UIKit's archived UIImage (`com.apple.uikit.image`, a binary
    /// plist no agent can open); anything else as its first type that has a file extension. Nil
    /// when it offers only an archived image, which is then read as a UIImage and sent as a PNG.
    nonisolated static func readableType(_ identifiers: [String]) -> UTType? {
        let types = identifiers.compactMap(UTType.init).filter { $0.preferredFilenameExtension != nil }
        return types.first { $0.conforms(to: .image) } ?? types.first
    }

    /// A file's size and type before it's copied, to refuse one too big without copying it.
    nonisolated static func measure(_ url: URL, scoped: Bool) -> (size: Int, mime: String) {
        let reading = scoped && url.startAccessingSecurityScopedResource()
        defer { if reading { url.stopAccessingSecurityScopedResource() } }
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        return (size, UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream")
    }

    /// The video at 720p, H.264 in MP4, written to `out`.
    private static func smaller(_ url: URL, to out: URL) async -> Bool {
        let asset = AVURLAsset(url: url)
        guard let export = AVAssetExportSession(asset: asset, presetName: AVAssetExportPreset1280x720) else { return false }
        do {
            try await export.export(to: out, as: .mp4)
            return true
        } catch {
            return false
        }
    }

    /// Whether the phone is on mobile data (or a hotspot), where a big video costs.
    static func onCellular() async -> Bool {
        await withCheckedContinuation { done in
            let monitor = NWPathMonitor()
            monitor.pathUpdateHandler = { @Sendable path in
                monitor.cancel()
                done.resume(returning: path.isExpensive)
            }
            monitor.start(queue: .global(qos: .userInitiated))
        }
    }
}

/// A picked video, copied out of Photos to a file of its own.
struct Movie: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(contentType: .movie) { movie in
            SentTransferredFile(movie.url)
        } importing: { received in
            let copy = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString + "-" + received.file.lastPathComponent)
            try FileManager.default.copyItem(at: received.file, to: copy)
            return Movie(url: copy)
        }
    }
}
