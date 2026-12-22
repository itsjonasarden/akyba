import AVFoundation
import SwiftUI

/// The assistants' sounds in the app: a persona petted, picked up and put down. Ambient, so the silent
/// switch quiets them and music playing goes on; the Assistant sounds switch turns them off.
@MainActor
enum PersonaSounds {
    /// Settings → Notifications: Assistant sounds. On until it's turned off.
    static let key = "assistantSounds"
    static var isOn: Bool { UserDefaults.standard.object(forKey: key) as? Bool ?? true }

    /// The one playing: a new sound stops it, as the Mac's does.
    private static var player: AVAudioPlayer?
    private static var ready = false

    static func play(_ persona: String, _ event: AssistantSounds.Event) {
        guard isOn else { return }
        let name = AssistantSounds.file(persona: persona, event)
        guard let url = Bundle.main.url(forResource: (name as NSString).deletingPathExtension, withExtension: "caf") else { return }
        if !ready {
            ready = true
            try? AVAudioSession.sharedInstance().setCategory(.ambient, options: [.mixWithOthers])
        }
        player?.stop()
        player = try? AVAudioPlayer(contentsOf: url)
        player?.play()
    }

    /// Keeps the switch and each assistant's persona where the notification extension reads them.
    nonisolated static func remember(_ rows: [AssistantRow], on: Bool) {
        AssistantSounds.change { kept in
            kept.on = on
            for row in rows where !row.persona.isEmpty { kept.personas[row.id] = row.persona }
        }
    }
}

extension View {
    /// A persona to pet and pick up, as on the Mac: a tap pets it; held, it lifts and follows the finger
    /// a little, and lands where it was when let go. Each with its sound.
    func pettable(_ persona: String) -> some View {
        modifier(Pettable(persona: persona))
    }
}

private struct Pettable: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let persona: String
    @State private var lifted = false
    @State private var moved = CGSize.zero
    @State private var hop = false

    func body(content: Content) -> some View {
        content
            .offset(x: moved.width, y: moved.height + (hop ? -6 : 0) + (lifted ? -8 : 0))
            .contentShape(Rectangle())
            .onTapGesture {
                PersonaSounds.play(persona, .pet)
                guard !reduceMotion else { return }
                withAnimation(.easeOut(duration: 0.12)) { hop = true } completion: {
                    withAnimation(.easeIn(duration: 0.16)) { hop = false }
                }
            }
            .gesture(
                LongPressGesture(minimumDuration: 0.3)
                    .sequenced(before: DragGesture(minimumDistance: 0))
                    .onChanged { value in
                        guard case .second(true, let drag) = value else { return }
                        if !lifted {
                            lifted = true
                            PersonaSounds.play(persona, .pickup)
                        }
                        // It follows a little, never far from its place.
                        if !reduceMotion, let drag {
                            moved = CGSize(width: max(-40, min(40, drag.translation.width / 2)), height: max(-40, min(40, drag.translation.height / 2)))
                        }
                    }
                    .onEnded { _ in
                        guard lifted else { return }
                        PersonaSounds.play(persona, .land)
                        withAnimation(reduceMotion ? nil : .spring(duration: 0.3)) { (lifted, moved) = (false, .zero) }
                    }
            )
            .accessibilityElement()
            .accessibilityLabel(Text("\(persona.capitalized)"))
            .accessibilityAddTraits(.isButton)
            .accessibilityHint(Text("Pets it"))
            .accessibilityAction { PersonaSounds.play(persona, .pet) }
    }
}
