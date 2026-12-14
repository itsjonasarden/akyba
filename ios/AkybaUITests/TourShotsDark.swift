import XCTest

final class TourShotsDark: XCTestCase {
    func testTour() throws {
        let app = XCUIApplication()
        app.launchArguments = ["-AppleInterfaceStyle", "Dark", "-tourDone", "NO"]
        app.launch()
        func shot(_ name: String) {
            try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: "/private/tmp/claude-501/s/431572310346/scratchpad/tour/\(name)-dark.png"))
        }
        sleep(3)
        let demo = app.buttons["Try a demo Mac"].firstMatch
        if demo.exists { demo.tap() } else { app.staticTexts["Demo Mac"].firstMatch.tap() }
        sleep(3)
        for stop in 1...5 {
            shot("tour-\(stop)")
            let next = app.buttons[stop == 5 ? "Done" : "Next →"]
            if next.exists { next.tap() } else { break }
            sleep(1)
        }
        sleep(1)
        let prs = app.staticTexts["Pull requests"].firstMatch
        if prs.exists { prs.tap(); sleep(2) }
        shot("pull-requests")
    }
}
