import Foundation
import Testing
@testable import Akyba

struct AssistantSoundsTests {
    @Test func filesAreNamedAsTheMacNamesThem() {
        #expect(AssistantSounds.file(persona: "Yin", .needsYou) == "akyba-yin-needs-you.caf")
        #expect(AssistantSounds.file(persona: "reel", .briefReady) == "akyba-reel-brief-ready.caf")
        // A persona with no files wears Yin's.
        #expect(AssistantSounds.file(persona: "nobody", .pet) == "akyba-yin-pet.caf")
    }

    @Test func everyFileIsInTheApp() {
        let personas = ["yin", "spool", "ping", "cache", "tab", "socket", "byte", "relay", "reel", "chip", "amp", "null"]
        let events: [AssistantSounds.Event] = [.pet, .pickup, .land, .done, .notification, .needsYou, .briefReady]
        for persona in personas {
            for event in events {
                let name = AssistantSounds.file(persona: persona, event)
                #expect(Bundle.main.url(forResource: (name as NSString).deletingPathExtension, withExtension: "caf") != nil, "\(name)")
            }
        }
    }

    @Test func aPushSoundsLikeItsAssistant() {
        let kept = AssistantSounds.Kept(on: true, personas: ["asst-1": "chip"])
        // The file the Mac named wins.
        #expect(AssistantSounds.forNotification(pane: "assistant:asst-1", named: "akyba-chip-needs-you.caf", kept: kept) == "akyba-chip-needs-you.caf")
        // A Mac that names none: its persona's news.
        #expect(AssistantSounds.forNotification(pane: "assistant:asst-1", named: nil, kept: kept) == "akyba-chip-notification.caf")
        // A name that isn't one of ours is ignored.
        #expect(AssistantSounds.forNotification(pane: "assistant:asst-1", named: "../x.caf", kept: kept) == "akyba-chip-notification.caf")
        #expect(AssistantSounds.forNotification(pane: "assistant:asst-1", named: "default", kept: kept) == "akyba-chip-notification.caf")
    }

    @Test func otherwiseTheSystemsOwn() {
        let kept = AssistantSounds.Kept(on: true, personas: ["asst-1": "chip"])
        #expect(AssistantSounds.forNotification(pane: "pane-1", named: "akyba-chip-done.caf", kept: kept) == nil)
        #expect(AssistantSounds.forNotification(pane: "assistant:asst-9", named: nil, kept: kept) == nil)
        let off = AssistantSounds.Kept(on: false, personas: ["asst-1": "chip"])
        #expect(AssistantSounds.forNotification(pane: "assistant:asst-1", named: "akyba-chip-needs-you.caf", kept: off) == nil)
    }

    @Test func aSealedAlertCarriesItsSound() throws {
        let with = try JSONDecoder().decode(SealedAlert.self, from: Data(#"{"pane":"assistant:asst-1","kind":"assistant","title":"t","body":"b","sound":"akyba-yin-done.caf"}"#.utf8))
        #expect(with.sound == "akyba-yin-done.caf")
        let without = try JSONDecoder().decode(SealedAlert.self, from: Data(#"{"pane":"p","kind":"needs_you","title":"t","body":"b"}"#.utf8))
        #expect(without.sound == nil)
    }
}
