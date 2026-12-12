import AVFoundation
import Network
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// A photo or video picked on the phone, ready to send: its bytes, a name and its type. A video
/// is made small first (720p H.264), so it travels well over the tailnet.
enum MediaPick {
    struct Ready {
        let data: Data
        let name: String
        let mime: String
    }

    static func load(_ item: PhotosPickerItem) async -> Ready? {
        let types = item.supportedContentTypes
        if types.contains(where: { $0.conforms(to: .movie) }) {
            guard let movie = try? await item.loadTransferable(type: Movie.self) else { return nil }
            defer { try? FileManager.default.removeItem(at: movie.url) }
            guard let small = await smaller(movie.url), let data = try? Data(contentsOf: small) else { return nil }
            try? FileManager.default.removeItem(at: small)
            return Ready(data: data, name: "Video.mp4", mime: "video/mp4")
        }
        guard let data = try? await item.loadTransferable(type: Data.self) else { return nil }
        let type = types.first { $0.conforms(to: .image) } ?? .jpeg
        let ending = type.preferredFilenameExtension ?? "jpg"
        return Ready(data: data, name: "Photo.\(ending)", mime: type.preferredMIMEType ?? "image/jpeg")
    }

    /// The video at 720p, H.264 in MP4.
    private static func smaller(_ url: URL) async -> URL? {
        let asset = AVURLAsset(url: url)
        guard let export = AVAssetExportSession(asset: asset, presetName: AVAssetExportPreset1280x720) else { return nil }
        let out = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString + ".mp4")
        do {
            try await export.export(to: out, as: .mp4)
            return out
        } catch {
            return nil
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
