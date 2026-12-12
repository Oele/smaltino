import XCTest

/// The app's screenshots for the App Store and the website (scripts/store-shots/README.md): Maya's
/// account in the demo world of crates/smaltino-core/examples/store_shots.rs, in light and dark,
/// on whatever simulator it runs on (an iPhone of 6.9 or 6.3 inches, an iPad of 13). Runs only
/// from scripts/store-shots/ios.sh, which makes the world and passes it on (SMALTINO_STORE_SHOTS:
/// the account, its password, its recovery key and the time zone, between bars), sets the
/// simulator's status bar, and fetches the pictures (`store-*` among the run's shots).
///
/// The device signs in and is verified with the recovery key before anything is said: the world
/// is said only to verified devices, so that no message carries the shield of a key from the
/// backup. Everything is said once the voice message that ends it is in the list. Light or dark
/// is the app's own choice (`-brightness`, as the app starts: the simulator's appearance does not
/// reach the app's windows here), so each screen is pictured in a pass of each: the room list
/// in both before any room is opened, which would read its messages.
final class StoreShotsTests: RoomTest {
    private struct World {
        let user: String
        let password: String
        let key: String
        let zone: String
    }

    private func world() throws -> World {
        let lines = (ProcessInfo.processInfo.environment["SMALTINO_STORE_SHOTS"] ?? "")
            .split(separator: "|").map(String.init)
        guard lines.count == 4 else { throw XCTSkip("made by scripts/store-shots/ios.sh") }
        return World(user: lines[0], password: lines[1], key: lines[2], zone: lines[3])
    }

    /// The row of the room `name` in the list.
    private func room(_ name: String) -> XCUIElement {
        app.buttons["room \(name)"]
    }

    /// The app started again in `look`, at the room list (out of any conversation it opens
    /// again).
    private func again(in look: String) {
        startAgain(in: look)
        var backs = 0
        while app.buttons["room-title"].exists, backs < 3 {
            back()
            Thread.sleep(forTimeInterval: 1)
            backs += 1
        }
        XCTAssertTrue(room("Weekend in Lisbon").waitForExistence(timeout: 60), "the room list, in \(look)")
    }

    /// The account's security, from the account's screen, as `store-05-security-LOOK`.
    private func security(_ look: String) {
        openAccount()
        tap(element("security"), until: element("device-verified"), "the account's security")
        Thread.sleep(forTimeInterval: 1.5)
        shot("store-05-security-\(look)")
        app.buttons["security-close"].tap()
        XCTAssertTrue(app.buttons["security-close"].waitForNonExistence(timeout: 10), "the security screen, gone")
        closeAccount()
    }

    /// The group in Lisbon, then the book club's thread, opened from under its message, as
    /// `store-02-conversation-LOOK` and `store-03-thread-LOOK`.
    private func conversations(_ look: String) {
        tap(room("Weekend in Lisbon"), until: message("Our street, by the way"), "the group in Lisbon")
        Thread.sleep(forTimeInterval: 4)
        shot("store-02-conversation-\(look)")

        // (On an iPhone the list is behind the conversation; on an iPad beside it.)
        if !room("Book club").isHittable { back() }
        tap(room("Book club"), until: message("Perfect, see you all there!"), "the book club")
        let under = app.buttons.matching(NSPredicate(format: "identifier == 'thread-under' AND label CONTAINS %@", "4 replies")).firstMatch
        var swipes = 0
        while !under.isHittable, swipes < 8 {
            app.swipeDown(velocity: .slow)
            swipes += 1
        }
        tap(under, until: message("No spoilers please"), "the thread")
        Thread.sleep(forTimeInterval: 3)
        shot("store-03-thread-\(look)")
    }

    func testStoreShots() throws {
        let given = try world()
        let lab = try Lab()
        // The times as where the world was said in the morning.
        app.launchEnvironment["TZ"] = given.zone

        // The sign-in form, as it first comes, in dark and then light.
        app.launchArguments += ["-brightness", "dark"]
        app.launch()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        Thread.sleep(forTimeInterval: 1.5)
        shot("store-04-sign-in-dark")
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", "light"]
        app.launch()
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form, in light")
        Thread.sleep(forTimeInterval: 1.5)
        shot("store-04-sign-in-light")

        server.tap()
        server.typeText(lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText(given.user)
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText(given.password)
        app.buttons["sign-in"].tap()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list")
        notNowToSavingThePassword()

        // Let in with the recovery key: the world is said once this device is verified.
        let verify = element("notice Verify")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "word that this device is not verified")
        tap(verify, until: showing("This device is not verified yet."), "the security screen")
        let entry = element("recovery-key-entry")
        entry.tap()
        entry.typeText(given.key)
        element("verify-with-key").tap()
        XCTAssertTrue(element("device-verified").waitForExistence(timeout: 60), "this device verified")
        app.buttons["security-close"].tap()
        XCTAssertTrue(app.buttons["security-close"].waitForNonExistence(timeout: 10), "the security screen, gone")

        // Everything said, and come: the voice message that ends it, in the group's row.
        let said = NSPredicate(format: "label CONTAINS %@", "Voice message")
        XCTAssertEqual(XCTWaiter().wait(for: [expectation(for: said, evaluatedWith: room("Weekend in Lisbon"))], timeout: 20 * 60), .completed,
                       "everything said")
        Thread.sleep(forTimeInterval: 8)
        shot("store-01-room-list-light")
        security("light")

        again(in: "dark")
        Thread.sleep(forTimeInterval: 4)
        shot("store-01-room-list-dark")
        security("dark")
        conversations("dark")

        again(in: "light")
        conversations("light")
    }
}
