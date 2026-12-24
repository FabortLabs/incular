import XCTest

/// Drives the phone harness, which the test run finds installed.
final class PhoneTests: XCTestCase {
    private let app = XCUIApplication(bundleIdentifier: "dev.incular.harness.phone")

    override func setUp() {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        app.launch()
        XCTAssertTrue(element("Settings").waitForExistence(timeout: 60), app.debugDescription)
        continueAfterFailure = true
    }

    override func tearDown() {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.lifetime = .keepAlways
        add(shot)
        app.terminate()
    }

    /// The first element with this label or identifier, of any kind.
    private func element(_ name: String) -> XCUIElement {
        let named = NSPredicate(format: "label == %@ OR identifier == %@", name, name)
        return app.descendants(matching: .any).matching(named).firstMatch
    }

    private func expect(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(
            element(name).waitForExistence(timeout: 10),
            "no \"\(name)\" in\n\(app.debugDescription)", file: file, line: line)
    }

    func testElementsHaveTheirKindAndPlace() {
        print(app.debugDescription)
        let window = app.windows.firstMatch.frame
        for name in ["Settings", "Wifi", "Agree", "Volume", "Add one", "Count 0", "Row 0"] {
            expect(name)
            let frame = element(name).frame
            XCTAssertTrue(window.contains(frame) && !frame.isEmpty, "\(name) is at \(frame)")
        }
        XCTAssertTrue(app.staticTexts["Row 0"].exists)
        XCTAssertTrue(app.buttons["Add one"].exists)
        XCTAssertEqual(app.switches.count, 3, "a switch, a checkbox and a native switch")
        XCTAssertGreaterThan(app.scrollViews.count, 0)
    }

    func testPressingWorks() {
        app.buttons["Add one"].tap()
        expect("Count 1")
        let wifi = app.switches.element(boundBy: 0)
        XCTAssertEqual(wifi.value as? String, "0")
        wifi.tap()
        let on = NSPredicate(format: "value == '1'")
        wait(for: [expectation(for: on, evaluatedWith: wifi)], timeout: 10)
    }

    func testTypingReachesTheField() {
        let field = app.descendants(matching: .any)
            .matching(NSPredicate(format: "value == 'hello'")).firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10), app.debugDescription)
        field.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10))
        app.typeText(" you")
        let typed = app.descendants(matching: .any)
            .matching(NSPredicate(format: "value == 'hello you'")).firstMatch
        XCTAssertTrue(typed.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertFalse(app.debugDescription.contains("s3cret"), "the password shows")
    }

    func testNativeViewsTakeTheirTouches() {
        let native = app.switches.element(boundBy: 2)
        XCTAssertEqual(native.value as? String, "0")
        native.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        let on = NSPredicate(format: "value == '1'")
        wait(for: [expectation(for: on, evaluatedWith: native)], timeout: 10)
        XCTAssertEqual(app.switches.element(boundBy: 0).value as? String, "0")
    }

    func testANativeFieldTakesTheKeyboard() {
        let field = app.textFields.matching(NSPredicate(format: "value == 'native'")).firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10), app.debugDescription)
        field.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10))
        app.typeText(" text")
        let typed = app.textFields.matching(NSPredicate(format: "value == 'native text'"))
        XCTAssertTrue(typed.firstMatch.waitForExistence(timeout: 10), app.debugDescription)
        // Back to a field of the app, which takes the keyboard over.
        let name = app.descendants(matching: .any)
            .matching(NSPredicate(format: "value == 'hello'")).firstMatch
        name.tap()
        app.typeText("!")
        let edited = app.descendants(matching: .any)
            .matching(NSPredicate(format: "value == 'hello!'")).firstMatch
        XCTAssertTrue(edited.waitForExistence(timeout: 10), app.debugDescription)
    }

    func testTheListScrollsFromANativeView() {
        expect("Row 0")
        let start = element("Row 2").coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 2.5))
        start.press(
            forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: 0, dy: -150)))
        let gone = NSPredicate(format: "exists == false")
        wait(for: [expectation(for: gone, evaluatedWith: element("Row 0"))], timeout: 10)
    }

    func testTheListScrolls() {
        expect("Row 0")
        // A swipe is as long as the element, and rows are short.
        app.scrollViews.firstMatch.swipeUp()
        let gone = NSPredicate(format: "exists == false")
        wait(for: [expectation(for: gone, evaluatedWith: element("Row 0"))], timeout: 10)
    }

    func testTheStatusBarTakesTaps() {
        let bar = app.windows.firstMatch.coordinate(
            withNormalizedOffset: CGVector(dx: 0.2, dy: 0.01))
        bar.tap()
        expect("Status bar taps 1")
    }

    func testTurningTheDeviceTurnsThePage() {
        let before = app.windows.firstMatch.frame.size
        let sizes = { (size: CGSize) in "Size \(Int(size.width)) x \(Int(size.height))" }
        expect(sizes(before))
        XCUIDevice.shared.orientation = .landscapeLeft
        expect(sizes(CGSize(width: before.height, height: before.width)))
    }
}
