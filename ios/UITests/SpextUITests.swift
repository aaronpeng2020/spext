import XCTest

/// Walks the app in the simulator: onboarding, Settings, the keyboard (in the app's preview)
/// and a dictation with the placeholder recognizer. With SPEXT_SCREENSHOT_DIR set (pass
/// TEST_RUNNER_SPEXT_SCREENSHOT_DIR to xcodebuild) it saves the screenshots in docs/assets.
@MainActor
final class SpextUITests: XCTestCase {
    private var language = "zh-Hans"

    override func setUp() {
        continueAfterFailure = false
    }

    private func launch(_ extra: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-AppleLanguages", "(\(language))", "-AppleLocale", language == "en" ? "en_US" : "zh_CN"] + extra
        app.launch()
        return app
    }

    private func snap(_ name: String) {
        let screenshot = XCUIScreen.main.screenshot()
        let attachment = XCTAttachment(screenshot: screenshot)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
        if let dir = ProcessInfo.processInfo.environment["SPEXT_SCREENSHOT_DIR"], !dir.isEmpty {
            try? screenshot.pngRepresentation.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
        }
    }

    /// iOS's microphone prompt: allow it, whatever the language.
    private func allowSystemPrompt() {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let alert = springboard.alerts.firstMatch
        guard alert.waitForExistence(timeout: 3) else { return }
        for label in ["Allow", "允许", "OK", "好"] where alert.buttons[label].exists {
            alert.buttons[label].tap()
            return
        }
        alert.buttons.element(boundBy: alert.buttons.count - 1).tap()
    }

    func testOnboarding() {
        let app = launch(["--reset-onboarding"])
        XCTAssertTrue(app.buttons["onboarding.start"].waitForExistence(timeout: 10))
        snap("ios-onboarding-welcome")
        app.buttons["onboarding.start"].tap()
        XCTAssertTrue(app.buttons["onboarding.continue.keyboard"].waitForExistence(timeout: 5))
        snap("ios-onboarding-keyboard")
        app.buttons["onboarding.continue.keyboard"].tap()
        XCTAssertTrue(app.buttons["onboarding.continue.mic"].waitForExistence(timeout: 5))
        app.buttons["onboarding.continue.mic"].tap()
        allowSystemPrompt()
        XCTAssertTrue(app.buttons["onboarding.skip.model"].waitForExistence(timeout: 10))
        snap("ios-onboarding-model")
        app.buttons["onboarding.skip.model"].tap()
        XCTAssertTrue(app.buttons["onboarding.finish"].waitForExistence(timeout: 10))
        app.buttons["onboarding.finish"].tap()
        XCTAssertTrue(app.buttons["home.dictate"].waitForExistence(timeout: 5))
    }

    func testSettingsAndKeyboardPreview() {
        let app = launch(["--skip-onboarding"])
        app.tabBars.buttons.element(boundBy: 2).tap()
        XCTAssertTrue(app.buttons["settings.keyboardPreview"].waitForExistence(timeout: 5))
        snap("ios-settings")
        app.buttons["settings.keyboardPreview"].tap()
        let h = app.otherElements["key.H"].exists ? app.otherElements["key.H"] : app.descendants(matching: .any)["key.H"]
        XCTAssertTrue(h.waitForExistence(timeout: 5))
        h.tap()
        app.descendants(matching: .any)["key.i"].tap()
        app.descendants(matching: .any)["keyboard.space"].tap()
        app.descendants(matching: .any)["key.t"].tap()
        app.descendants(matching: .any)["key.h"].tap()
        app.descendants(matching: .any)["key.e"].tap()
        app.descendants(matching: .any)["key.r"].tap()
        app.descendants(matching: .any)["key.e"].tap()
        app.descendants(matching: .any)["key.delete"].tap()
        app.descendants(matching: .any)["key.e"].tap()
        let text = app.staticTexts["preview.text"]
        XCTAssertEqual(text.label, "Hi there")
        snap("ios-keyboard-preview")
    }

    func testEnglishSettings() {
        language = "en"
        let app = launch(["--skip-onboarding"])
        app.tabBars.buttons.element(boundBy: 2).tap()
        XCTAssertTrue(app.buttons["settings.keyboardPreview"].waitForExistence(timeout: 5))
        snap("ios-settings-en")
    }

    /// Record → recognize (placeholder: the simulator can't recognize speech) → the text on Home.
    func testDictationInTheAppWithThePlaceholderRecognizer() {
        let app = launch(["--skip-onboarding", "--placeholder-recognizer", "--simulated-microphone"])
        let dictate = app.buttons["home.dictate"]
        XCTAssertTrue(dictate.waitForExistence(timeout: 10))
        // The placeholder gets ready at once; Apple Speech would first ask and install.
        let deadline = Date().addingTimeInterval(15)
        while !dictate.isEnabled, Date() < deadline { RunLoop.current.run(until: Date().addingTimeInterval(0.2)) }
        dictate.tap()
        allowSystemPrompt()
        sleep(2)
        dictate.tap()
        let transcript = app.staticTexts["home.transcript"]
        XCTAssertTrue(transcript.waitForExistence(timeout: 20))
        XCTAssertTrue(transcript.label.contains("【") || transcript.label.contains("["), transcript.label)
        snap("ios-home-dictated")
    }
}
