import UIKit
import XCTest

/// Verifying a new sign-in by a QR code, with the app as the new device: it scans what the
/// account's first device shows, or shows what that one scans. The other device is the core
/// itself. The camera is stood in for by a picture (`--qr-scans`), as in `QrTests`; the code
/// the app draws is read off the screen. As Android's VerifyCodeTest.
final class VerifyCodeTests: AppTest {
    private var picture: URL!

    override func setUp() async throws {
        try await super.setUp()
        let picture = FileManager.default.temporaryDirectory.appending(path: "verify-\(UUID().uuidString).png")
        self.picture = picture
        app.launchArguments += ["--qr-scans", picture.path]
        addTeardownBlock { try? FileManager.default.removeItem(at: picture) }
    }

    /// The account's first device, which vouches for itself.
    private func firstDevice(_ lab: Lab, _ name: String, scans: Bool) async throws -> Peer {
        try await lab.register(name, "code-secret-1")
        let first = try await Peer.signIn(lab, name, "code-secret-1")
        first.client.setScansCodes(can: scans)
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }
        return first
    }

    /// Asks the first device from the step after signing in; it accepts; up to the choice on
    /// both. Gives the code the first device shows.
    @discardableResult
    private func ask(_ first: Peer) async throws -> Data? {
        let other = element("verify-with-device")
        if !other.isHittable { reach(other, "verify with another device") }
        other.tap()
        try await eventually("the request at the first device") {
            if case .requested = first.verification { return true }
            return false
        }
        try await first.client.acceptVerification()
        try await eventually("the choice at the first device") {
            if case .choosing = first.verification { return true }
            return false
        }
        XCTAssertTrue(element("verification-emoji").waitForExistence(timeout: 30), "the choice, with the emoji a step away")
        guard case let .choosing(code, _) = first.verification else { return nil }
        return code
    }

    private func done() {
        XCTAssertTrue(element("verification-done").waitForExistence(timeout: 60), "the outcome")
        element("verification-continue").tap()
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "the rooms, with the offer of recovery")
        XCTAssertFalse(element("notice Verify").exists)
    }

    private func press(_ id: String, _ what: String) {
        let button = element(id)
        if !button.isHittable { reach(button, what) }
        button.tap()
    }

    func testANewDeviceScansTheCodeOfTheFirst() async throws {
        let lab = try Lab()
        let name = "cor\(Lab.run)"
        let first = try await firstDevice(lab, name, scans: false)
        signIn(lab, name, "code-secret-1", device: .confirm)
        let shown = try await ask(first)
        let code = try XCTUnwrap(shown, "a code at the first device")
        XCTAssertTrue(showing("Scan the code your other device shows.").exists)
        XCTAssertFalse(element("qr-code").exists, "nothing to scan here: the first device has no camera")
        shot("verify-scan")

        // Another QR code, on a poster say, is passed over.
        try QrPicture.write(Data("https://smaltino.example/menu".utf8), to: picture)
        press("verification-scan", "the way to scan")
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(element("verification-emoji").exists, "the choice stands")
        if case .choosing = first.verification {} else { XCTFail("at the first device too: \(first.verification)") }

        try QrPicture.write(code, to: picture)
        press("verification-scan", "the way to scan")
        XCTAssertTrue(element("verification-scanned").waitForExistence(timeout: 30), "that it worked")
        XCTAssertTrue(showing("Now confirm that on your other device.").exists)
        shot("verify-worked")
        try await eventually("the question at the first device") { first.verification == .theyScanned }
        XCTAssertFalse(app.buttons["account"].exists, "not let in before the first device says so")
        try await first.client.confirmCodeScanned()
        done()
    }

    /// In dark: the code itself stays dark on light, for the other's camera.
    func testTheFirstDeviceScansTheCodeOfTheApp() async throws {
        app.launchArguments += ["-brightness", "dark"]
        let lab = try Lab()
        let name = "dex\(Lab.run)"
        let first = try await firstDevice(lab, name, scans: true)
        signIn(lab, name, "code-secret-1", device: .confirm)
        try await ask(first)
        let code = element("qr-code")
        XCTAssertTrue(code.waitForExistence(timeout: 10), "the code")
        XCTAssertEqual(code.label, "QR code to verify with")
        shot("verify-code-dark")

        // "No" to the question: it ends for both, and says why.
        let before = try QrPicture.read(code)
        let taken = try await first.client.scanVerificationCode(code: before)
        XCTAssertTrue(taken)
        XCTAssertTrue(element("verification-question").waitForExistence(timeout: 30), "the question")
        XCTAssertFalse(code.exists, "the code, gone from the screen")
        answers(app.buttons["verification-no"], then: app.buttons["verification-yes"], "the answers to the question")
        shot("verify-question-dark")
        press("verification-no", "No")
        XCTAssertTrue(showing("another one may have scanned the code").waitForExistence(timeout: 30), "why it ended")
        try await eventually("the end at the first device") {
            if case .cancelled = first.verification { return true }
            return false
        }
        await first.client.endVerification()
        app.buttons["Close"].firstMatch.tap()

        // Asked again there is another code, and "Yes" lets the app in.
        try await ask(first)
        XCTAssertTrue(code.waitForExistence(timeout: 10), "another code")
        let now = try QrPicture.read(code)
        XCTAssertNotEqual(now, before, "a code of its own")
        let takenNow = try await first.client.scanVerificationCode(code: now)
        XCTAssertTrue(takenNow)
        XCTAssertTrue(element("verification-question").waitForExistence(timeout: 30), "the question")
        press("verification-yes", "Yes")
        done()
    }

    /// A code to sign in with is another thing: it is said so, and nobody is verified by it.
    /// And with the emoji chosen instead, both compare them.
    func testACodeToSignInWithDoesNotVerifyAndTheEmojiAreAStepAway() async throws {
        let lab = try Lab()
        let name = "eef\(Lab.run)"
        let first = try await firstDevice(lab, name, scans: true)
        // In very large text as well: what does not fit is reached by scrolling.
        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXL"]
        signIn(lab, name, "code-secret-1", device: .confirm)
        try await ask(first)
        XCTAssertTrue(element("qr-code").exists, "the code")
        shot("verify-large")
        try QrPicture.write(Data("IO_ELEMENT_MSC4388".utf8) + Data(0..<40), to: picture)
        press("verification-scan", "the way to scan")
        XCTAssertTrue(showing("That is a code to sign in with, not to verify with").waitForExistence(timeout: 30), "what it was")
        try await eventually("the end at the first device") {
            if case .cancelled = first.verification { return true }
            return false
        }
        shot("verify-refused")
        await first.client.endVerification()
        app.buttons["Close"].firstMatch.tap()

        try await ask(first)
        press("verification-emoji", "the emoji instead")
        XCTAssertTrue(element("qr-code").waitForNonExistence(timeout: 30), "the code, gone from the screen")
        XCTAssertTrue(element("verification-compare").waitForExistence(timeout: 30), "the emoji")
        try await eventually("the emoji at the first device") {
            if case .comparing = first.verification { return true }
            return false
        }
    }
}
