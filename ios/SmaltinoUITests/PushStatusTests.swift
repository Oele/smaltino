import XCTest

/// Whether push works, said in the settings, with a test notification that comes back
/// through Apple. (SettingsTests has what the settings say with Apple stood in for.)
final class PushStatusTests: AppTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// The whole way, with Apple in it: the settings say push works once the homeserver has
    /// the token Apple gave this simulator; a test notification from there goes to a gateway
    /// that has Apple's key, on to Apple's sandbox, and back to the app, through the app's
    /// extension for notifications (which lets it pass as it came: it names no room); the
    /// app, on screen, takes it for the test it sent, and says how long it took.
    ///
    /// Only when asked for, since it depends on Apple: scripts/ios.sh test with
    /// SMALTINO_IOS_APPLE set to the address of such a gateway for notifications, as for
    /// PushTests. The app sends the test itself, from the simulator, on the Mac: where the
    /// address is on 127.0.0.2 (the only address of the desktop the lab asaroton calls),
    /// the simulator reaches the same gateway at localhost and the same port, which has to
    /// lead there (`ssh -N -R PORT:127.0.0.2:PORT mac`, from the desktop). The app gives
    /// the homeserver that address as well: it is not woken through it in this test.
    func testATestNotificationFromTheSettingsComesBackThroughApple() async throws {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("with Apple in it only when asked for: SMALTINO_IOS_APPLE")
        }
        let reached = real.replacingOccurrences(of: "//127.0.0.2:", with: "//localhost:")
        let lab = try Lab()
        let me = "xuxa\(Lab.run)"
        let xuxa = try await lab.register(me, "xuxa-secret-1", signedIn: true)

        app.launchArguments += ["--push-gateway", reached]
        signIn(lab, me, "xuxa-secret-1")
        openSettings("notifications")
        let notify = toggle("notify")
        XCTAssertFalse(isOn(notify), "off until asked for")
        notify.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 10) { allow.tap() }
        try await eventually("notifications on") { isOn(notify) }
        // A token of Apple's own: 32 bytes or more, in hexadecimal.
        try await eventually("Apple's token at the homeserver", seconds: 60) {
            try await xuxa.pushers().contains { ($0["pushkey"] as? String).map { $0.count >= 64 && $0.allSatisfy(\.isHexDigit) } ?? false }
        }
        let push = element("push")
        try await eventually("word that push works") { push.exists && push.label.contains("Push works") }
        shot("push-status-works")

        let test = app.buttons["push-test"]
        reach(test, "the test")
        test.tap()
        let result = element("push-test-result")
        XCTAssertTrue(result.waitForExistence(timeout: 60), "what came of the test")
        XCTAssertTrue(result.label.contains("It arrived after"), "the test notification came back through Apple: \(result.label)")
        XCTAssertTrue(result.label.contains("push works on this device"), "and what that means: \(result.label)")
        shot("push-status-test-came-back")
        // Nothing of it was shown: the app was on screen, and it was the app's own test.
        XCTAssertFalse(springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", "New message")).firstMatch.exists,
                       "a notification shown over the app")
    }
}
