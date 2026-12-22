import ImageIO
import SwiftUI

// The assistants' personas: twelve creatures drawn by hand on a 64-pixel grid, the Mac's own files. Every
// pixel of the art is a square of whole screen pixels, never blurred and never of two sizes.

/// A persona's portrait, still: the first frame of its caught-up picture, cropped to the creature, in the
/// middle of a square.
struct PersonaPortrait: View {
    @Environment(\.displayScale) private var scale
    let persona: String

    /// The least that shows every creature at whole multiples, 3 on an iPhone and 2 on an iPad: the
    /// widest is 51 pixels of art.
    static let side: CGFloat = 52

    var body: some View {
        Group {
            if let art = PersonaArt.portrait(persona) {
                let room = Int((Self.side * scale).rounded())
                let times = PersonaArt.multiple(of: max(art.width, art.height), in: room)
                Image(decorative: art, scale: scale)
                    .resizable()
                    .interpolation(.none)
                    .frame(width: CGFloat(art.width * times) / scale, height: CGFloat(art.height * times) / scale)
                    // On whole pixels: half of one would blur or bend the art's edges.
                    .padding(.leading, CGFloat((room - art.width * times) / 2) / scale)
                    .padding(.top, CGFloat((room - art.height * times) / 2) / scale)
            }
        }
        .frame(width: Self.side, height: Self.side, alignment: .topLeading)
        .accessibilityHidden(true)
    }
}

/// A persona as it is now, moving; with Reduce Motion, its first frame.
struct PersonaPicture: View {
    @Environment(\.displayScale) private var scale
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let persona: String
    let mood: AssistantMood
    /// The most room there is; the picture takes the largest whole multiple of the art within it.
    var side: CGFloat = 128
    /// Held on its first frame, as Reduce Motion holds it.
    var still = false
    @State private var frames: [PersonaArt.Frame] = []
    @State private var shown = 0

    private struct Playing: Equatable {
        let persona: String
        let mood: AssistantMood
        let still: Bool
    }

    var body: some View {
        let times = PersonaArt.multiple(of: PersonaArt.grid, in: Int((side * scale).rounded()))
        let drawn = CGFloat(PersonaArt.grid * times) / scale
        Group {
            if frames.indices.contains(shown) {
                Image(decorative: frames[shown].image, scale: scale).resizable().interpolation(.none)
            } else {
                Color.clear
            }
        }
        .frame(width: drawn, height: drawn)
        .accessibilityHidden(true)
        .task(id: Playing(persona: persona, mood: mood, still: reduceMotion || still)) {
            let read = await PersonaArt.frames(persona, mood)
            (frames, shown) = (read, 0)
            guard !reduceMotion, !still, read.count > 1 else { return }
            while !Task.isCancelled {
                try? await Task.sleep(for: read[shown].lasts)
                guard !Task.isCancelled else { return }
                shown = (shown + 1) % read.count
            }
        }
    }
}

/// Reads the personas' pictures.
nonisolated enum PersonaArt {
    /// Every picture is this many pixels square.
    static let grid = 64

    struct Frame: Sendable {
        let image: CGImage
        let lasts: Duration
    }

    private static let personas: Set<String> = ["yin", "spool", "ping", "cache", "tab", "socket", "byte", "relay", "reel", "chip", "amp", "null"]

    /// How many screen pixels wide each pixel of the art is: as many whole ones as fit, one at least.
    static func multiple(of art: Int, in room: Int) -> Int { max(1, room / max(art, 1)) }

    /// A picture's file; the first persona's for one this app doesn't have, as on the Mac.
    static func file(_ persona: String, _ mood: AssistantMood) -> URL? {
        let picture = switch mood {
        case .working: "Working"
        case .needsYou: "Needs-you"
        case .briefReady: "Brief-ready"
        case .done: "Done"
        case .offDuty: "Off-duty"
        case .sleeping: "Sleeping"
        }
        let name = (personas.contains(persona) ? persona : "yin").capitalized
        return Bundle.main.url(forResource: "\(name)-\(picture)", withExtension: "gif")
    }

    /// Every frame and how long it lasts, read off the main thread.
    @concurrent static func frames(_ persona: String, _ mood: AssistantMood) async -> [Frame] {
        guard let file = file(persona, mood), let source = CGImageSourceCreateWithURL(file as CFURL, nil) else { return [] }
        return (0..<CGImageSourceGetCount(source)).compactMap { index in
            guard let image = CGImageSourceCreateImageAtIndex(source, index, nil) else { return nil }
            let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any]
            let gif = properties?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
            let seconds = gif?[kCGImagePropertyGIFUnclampedDelayTime] as? Double ?? 0.1
            return Frame(image: image, lasts: .seconds(max(seconds, 0.02)))
        }
    }

    @MainActor private static var portraits: [String: CGImage] = [:]

    /// The creature alone, from the first frame of its caught-up picture; read once.
    @MainActor static func portrait(_ persona: String) -> CGImage? {
        if let known = portraits[persona] { return known }
        guard let file = file(persona, .done), let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let first = CGImageSourceCreateImageAtIndex(source, 0, nil), let art = first.cropping(to: drawn(in: first)) else { return nil }
        portraits[persona] = art
        return art
    }

    /// The smallest box that holds every pixel that isn't clear.
    static func drawn(in image: CGImage) -> CGRect {
        let (width, height) = (image.width, image.height)
        let whole = CGRect(x: 0, y: 0, width: width, height: height)
        var alpha = [UInt8](repeating: 0, count: width * height)
        let read = alpha.withUnsafeMutableBytes { bytes in
            guard let context = CGContext(data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width,
                                          space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.alphaOnly.rawValue) else { return false }
            context.draw(image, in: whole)
            return true
        }
        let filled = alpha.indices.filter { alpha[$0] > 0 }
        guard read, let top = filled.first.map({ $0 / width }), let bottom = filled.last.map({ $0 / width }) else { return whole }
        let columns = filled.map { $0 % width }
        let (left, right) = (columns.min() ?? 0, columns.max() ?? width - 1)
        return CGRect(x: left, y: top, width: right - left + 1, height: bottom - top + 1)
    }
}

#Preview {
    HStack {
        PersonaPortrait(persona: "spool")
        PersonaPicture(persona: "spool", mood: .working)
    }
}
