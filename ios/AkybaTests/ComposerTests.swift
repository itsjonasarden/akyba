import Testing
@testable import Akyba

/// The keyboard's Send key in the message box, which grows and so gets it as a line break.
@MainActor struct ComposerTests {
    @Test func knowsSendFromTypingAndPasting() {
        #expect(PaneScreen.Model.isReturn(typedInto: "Run the tests", making: "Run the tests\n"))
        #expect(PaneScreen.Model.isReturn(typedInto: "Run the tests", making: "Run\n the tests"))
        #expect(PaneScreen.Model.isReturn(typedInto: "", making: "\n"))
        #expect(!PaneScreen.Model.isReturn(typedInto: "Run the tests", making: "Run the tests!"))
        #expect(!PaneScreen.Model.isReturn(typedInto: "", making: "One\ntwo"))
        #expect(!PaneScreen.Model.isReturn(typedInto: "One\ntwo", making: "One\ntw"))
    }
}
