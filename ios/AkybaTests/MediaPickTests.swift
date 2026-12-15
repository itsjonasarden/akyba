import Foundation
import Testing
import UniformTypeIdentifiers
@testable import Akyba

/// What a dropped or picked item is sent as.
struct MediaPickTests {
    @Test func readsADroppedScreenshotAsItsPictureNotAnArchivedImage() {
        #expect(MediaPick.readableType(["com.apple.uikit.image", "public.png"]) == .png)
        #expect(MediaPick.readableType(["com.apple.uikit.image", "public.jpeg", "public.png"]) == .jpeg)
        #expect(MediaPick.readableType(["com.apple.uikit.image"]) == nil, "only an archived image: read as a UIImage")
    }

    @Test func readsOtherFilesAsTheyAre() {
        #expect(MediaPick.readableType(["com.adobe.pdf"]) == .pdf)
        #expect(MediaPick.readableType(["public.data", "com.adobe.pdf"]) == .pdf)
    }

    @Test func givesANameWithoutAnExtensionItsTypes() {
        #expect(MediaPick.named("image", as: .png) == "image.png")
        #expect(MediaPick.named("Report.pdf", as: .png) == "Report.pdf")
        #expect(MediaPick.named("notes", as: nil) == "notes")
    }
}
