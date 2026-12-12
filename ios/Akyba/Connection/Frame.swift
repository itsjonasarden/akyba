import Foundation

/// A pane's terminal bytes in one binary WebSocket frame: the length of the pane's id (one byte),
/// the id, then the bytes. The same both ways.
nonisolated enum Frame {
    static func make(pane: String, bytes: some Collection<UInt8>) -> Data {
        let id = Array(pane.utf8.prefix(255))
        var frame = Data(capacity: 1 + id.count + bytes.count)
        frame.append(UInt8(id.count))
        frame.append(contentsOf: id)
        frame.append(contentsOf: bytes)
        return frame
    }

    /// The pane and its bytes; `nil` for a frame too short or an id that isn't text.
    static func read(_ frame: Data) -> (pane: String, bytes: Data)? {
        guard let length = frame.first else { return nil }
        let start = frame.startIndex + 1
        let end = start + Int(length)
        guard end <= frame.endIndex, let pane = String(data: frame[start..<end], encoding: .utf8) else { return nil }
        return (pane, frame[end...])
    }
}
