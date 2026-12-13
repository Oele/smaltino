import XCTest

/// A sign-in the server no longer takes (a tester, 7 December 2026: the web app went on asking
/// with it, and showed errors, until the browser's storage was cleared by hand). The server
/// says which of two it is: signed out, the device gone, and the account is let go of here; or
/// a "soft logout", the device kept, and the user signs in again as that device, which keeps
/// its keys and what it holds. Nothing more is asked with the refused sign-in either way. As
/// the web's tests of the same (chat.spec.ts) and Android's SignInAgainTest.
///
/// Neither lab server ends a password sign-in softly, so the lab proxy (scripts/ios.sh starts
/// it; the app signs in through it) answers for it: 401 M_UNKNOWN_TOKEN with `soft_logout`.
final class SignInAgainTests: AppTest {
    /// The lab proxy of this run, if there is one.
    private func labProxy() throws -> String {
        guard let proxy = ProcessInfo.processInfo.environment["SMALTINO_PROXY"], !proxy.isEmpty else {
            throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test")
        }
        return proxy
    }

    /// Has the proxy end every request with `token` softly, until the test is over.
    private func endSoftly(_ proxy: String, _ token: String) async throws {
        let created = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "token": token, "status": 401,
            "json": ["errcode": "M_UNKNOWN_TOKEN", "error": "Token expired", "soft_logout": true],
        ]) as? [String: Any]
        let id = try XCTUnwrap(created?["id"] as? Int, "the new proxy rule's ID")
        addTeardownBlock {
            // (Without the main actor: see CatchingUpTests.removeRule.)
            var request = URLRequest(url: URL(string: proxy + "/_proxy/rules/\(id)")!)
            request.httpMethod = "DELETE"
            let done = DispatchSemaphore(value: 0)
            URLSession.shared.dataTask(with: request) { _, _, _ in done.signal() }.resume()
            _ = done.wait(timeout: .now() + 10)
        }
    }

    /// Cuts off the requests with `token` under way (the sync's long poll), which the app asks
    /// again at once: so it hears now what the proxy answers. As Android's `answerNow`.
    private func cutOff(_ proxy: String, _ token: String) async throws {
        let created = try await askProxy(proxy, "POST", "/_proxy/rules", ["action": "fail", "token": token]) as? [String: Any]
        let id = try XCTUnwrap(created?["id"] as? Int, "the new proxy rule's ID")
        try await Task.sleep(for: .milliseconds(1500))
        _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)")
    }

    /// The access tokens that asked through the proxy for something of `name`'s, or were
    /// answered with it (their profile, their own membership): the app's sign-ins of that
    /// account.
    private func tokens(_ proxy: String, of name: String) async throws -> Set<String> {
        let named = NSRegularExpression.escapedPattern(for: name)
        var found: Set<String> = []
        for query in [["path": named], ["response": named]] {
            let asked = try await askProxy(proxy, "POST", "/_proxy/log", query) as? [[String: Any]] ?? []
            found.formUnion(asked.compactMap { $0["token"] as? String }.filter { !$0.isEmpty })
        }
        return found
    }

    /// The one sign-in of `name` through the proxy that is not among `before`, once it has asked.
    private func newToken(_ proxy: String, of name: String, besides before: Set<String> = []) async throws -> String {
        var found: Set<String> = []
        try await eventually("the app's sign-in, at the proxy") {
            found = try await tokens(proxy, of: name).subtracting(before)
            return found.count == 1
        }
        return try XCTUnwrap(found.first)
    }

    /// How many requests went through the proxy with `token`.
    private func asked(_ proxy: String, with token: String) async throws -> Int {
        (try await askProxy(proxy, "POST", "/_proxy/log", ["token": token]) as? [[String: Any]] ?? []).count
    }

    /// Waits a while, and fails if a request with `token` went out meanwhile.
    private func asksNothingMore(_ proxy: String, with token: String, _ what: String) async throws {
        try await Task.sleep(for: .seconds(1))
        let before = try await asked(proxy, with: token)
        try await Task.sleep(for: .seconds(5))
        let after = try await asked(proxy, with: token)
        XCTAssertEqual(after, before, "\(what): requests with the refused sign-in")
    }

    /// The device of a sign-in, as the server has it.
    private func device(_ lab: Lab, of token: String) async throws -> String {
        let whoami = try await lab.call("GET", "/_matrix/client/v3/account/whoami", token: token)
        return try XCTUnwrap(whoami["device_id"] as? String)
    }

    /// The signing key of `userId`'s device, as the server gives it to `looker`.
    private func key(_ lab: Lab, of userId: String, _ deviceId: String, asking looker: String) async throws -> String? {
        let answer = try await lab.call("POST", "/_matrix/client/v3/keys/query",
                                        ["device_keys": [userId: [deviceId]]], token: looker)
        let devices = (answer["device_keys"] as? [String: Any])?[userId] as? [String: Any]
        return ((devices?[deviceId] as? [String: Any])?["keys"] as? [String: Any])?["ed25519:\(deviceId)"] as? String
    }

    /// Ends the app and starts it again, keeping all it kept.
    private func startAgain() {
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
    }

    /// The sign-in form's word above its button, when it says `text`.
    private func notice(_ text: String) -> XCUIElement {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'sign-in-problem' AND label CONTAINS %@", text)).firstMatch
    }

    /// The server ends the sign-in softly: at the next start the form asks for the password
    /// of that account only, nothing more is asked with the refused sign-in (also after
    /// another start), and signed in again the device is the same, with its keys.
    func testASoftLogoutAsksForThePasswordAndSignsInAgainAsTheSameDevice() async throws {
        let proxy = try labProxy()
        let lab = try Lab()
        let me = "sol\(Lab.run)"
        let registered = try await lab.register(me, "sol-secret-1", signedIn: true)
        let looker = try XCTUnwrap(registered.token)
        signIn(Lab(through: proxy), me, "sol-secret-1")
        let refused = try await newToken(proxy, of: me)
        let deviceId = try await device(lab, of: refused)
        let whoami = try await lab.call("GET", "/_matrix/client/v3/account/whoami", token: looker)
        let userId = try XCTUnwrap(whoami["user_id"] as? String)
        var signingKey: String?
        try await eventually("the device's keys, at the server") {
            signingKey = try await key(lab, of: userId, deviceId, asking: looker)
            return signingKey != nil
        }

        try await endSoftly(proxy, refused)
        startAgain()
        XCTAssertTrue(notice("Sign in again to go on").waitForExistence(timeout: 60), "the form, to sign in again")
        let username = app.textFields["username"]
        XCTAssertEqual(username.value as? String, userId, "the account's name, given")
        XCTAssertFalse(username.isEnabled, "the account's name, as it is")
        XCTAssertFalse(app.textFields["server"].isEnabled, "the server, as it is")
        shot("sign-in-again")
        try await asksNothingMore(proxy, with: refused, "on the form")

        // A soft logout can only resume the same device if the item is readable.
        // Leave it in place so the next start can still sign in as that device.
        for damage in ["--kept-undecodable", "--kept-session-undecodable", "--kept-no-server", "--kept-other-user"] {
            app.terminate()
            app.launchArguments = ["--mute", damage]
            app.launch()
            XCTAssertTrue(notice("could not be read").waitForExistence(timeout: 60), damage)
            XCTAssertEqual(username.value as? String, userId, damage)
            XCTAssertTrue(username.isEnabled, damage)
            let server = app.textFields["server"]
            XCTAssertTrue(server.isEnabled, damage)
            let value = server.value as? String ?? ""
            XCTAssertTrue(value.isEmpty || value == server.placeholderValue, "no borrowed server for \(damage)")
            XCTAssertTrue(element("sign-out-instead").exists, damage)
            XCTAssertFalse(app.buttons["back-to-account"].exists, damage)
            XCTAssertFalse(app.buttons["read-again"].exists, damage)
            if damage == "--kept-no-server" {
                let password = app.secureTextFields["password"]
                password.tap()
                password.typeText("not submitted")
                XCTAssertFalse(app.buttons["sign-in"].isEnabled, "wait for the server")
                shot("sign-in-again-no-server")
            }
        }
        try await asksNothingMore(proxy, with: refused, "while the sign-in cannot be read")

        startAgain()
        XCTAssertTrue(notice("Sign in again to go on").waitForExistence(timeout: 60), "the form again, after a start")
        XCTAssertFalse(app.textFields["server"].isEnabled)
        let slashes = CharacterSet(charactersIn: "/")
        XCTAssertEqual((app.textFields["server"].value as? String)?.trimmingCharacters(in: slashes),
                       proxy.trimmingCharacters(in: slashes), "the saved server again")
        try await asksNothingMore(proxy, with: refused, "after a start")

        // A wrong password first: said, and the form stays.
        let password = app.secureTextFields["password"]
        password.tap()
        password.typeText("not the password")
        app.buttons["sign-in"].tap()
        XCTAssertTrue(notice("Sign in again to go on").waitForNonExistence(timeout: 30), "what the server said of the password")
        XCTAssertTrue(username.exists, "the form, still")
        password.tap()
        password.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 30) + "sol-secret-1")
        app.buttons["sign-in"].tap()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list")
        notNowToSavingThePassword()
        let again = try await newToken(proxy, of: me, besides: [refused])
        let deviceAgain = try await device(lab, of: again)
        XCTAssertEqual(deviceAgain, deviceId, "the same device")
        let keyAgain = try await key(lab, of: userId, deviceId, asking: looker)
        XCTAssertEqual(keyAgain, signingKey, "the device's keys, as they were")
        shot("signed-in-again")
        startAgain()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list, after a start")
        XCTAssertFalse(notice("Sign in again to go on").exists, "no form")
        try await asksNothingMore(proxy, with: refused, "signed in again")
    }

    /// Signed in again right away, in the run of the app that heard the server end the sign-in:
    /// the client before is put away first, its stores closed, before the device opens them
    /// anew (Account.putAwayFirst; one client on a store at a time, docs/ARCHITECTURE.md). The
    /// same device, and nothing more asked with the refused sign-in. (Android's
    /// SignInAgainTest signs in again in the same run, and checks the order in the log.)
    func testSigningInAgainRightAwayIsTheSameDevice() async throws {
        let proxy = try labProxy()
        let lab = try Lab()
        let me = "vim\(Lab.run)"
        try await lab.register(me, "vim-secret-1")
        signIn(Lab(through: proxy), me, "vim-secret-1")
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list")
        let refused = try await newToken(proxy, of: me)
        let deviceId = try await device(lab, of: refused)
        try await endSoftly(proxy, refused)
        try await cutOff(proxy, refused)
        XCTAssertTrue(notice("Sign in again to go on").waitForExistence(timeout: 60), "the form, to sign in again, without a start")
        let password = app.secureTextFields["password"]
        password.tap()
        password.typeText("vim-secret-1")
        app.buttons["sign-in"].tap()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list, signed in again")
        notNowToSavingThePassword()
        let again = try await newToken(proxy, of: me, besides: [refused])
        let deviceAgain = try await device(lab, of: again)
        XCTAssertEqual(deviceAgain, deviceId, "the same device")
        try await asksNothingMore(proxy, with: refused, "signed in again")
    }

    /// Or the account is signed out of here instead: its form goes, and so does the account,
    /// also at the next start.
    func testSignOutInsteadLetsGoOfTheAccount() async throws {
        let proxy = try labProxy()
        let lab = try Lab()
        let me = "tam\(Lab.run)"
        try await lab.register(me, "tam-secret-1")
        signIn(Lab(through: proxy), me, "tam-secret-1")
        let refused = try await newToken(proxy, of: me)
        try await endSoftly(proxy, refused)
        startAgain()
        XCTAssertTrue(notice("Sign in again to go on").waitForExistence(timeout: 60), "the form, to sign in again")
        let instead = element("sign-out-instead")
        XCTAssertTrue(instead.waitForExistence(timeout: 10), "the way to sign out instead")
        instead.tap()
        XCTAssertTrue(notice("Sign in again to go on").waitForNonExistence(timeout: 30), "the form for signing in again, gone")
        XCTAssertTrue(app.textFields["username"].waitForExistence(timeout: 10), "the sign-in form")
        XCTAssertTrue(app.textFields["username"].isEnabled, "the sign-in form, for anyone")
        XCTAssertFalse(element("sign-out-instead").exists, "no account to sign out of")
        startAgain()
        XCTAssertTrue(app.textFields["username"].waitForExistence(timeout: 60), "the sign-in form, after a start")
        XCTAssertTrue(app.textFields["username"].isEnabled, "the sign-in form, for anyone")
        try await asksNothingMore(proxy, with: refused, "signed out")
    }

    /// The device is deleted from elsewhere while the app is not running: at the next start the
    /// form says the device was signed out, and nothing more is asked with its sign-in.
    func testADeletedDeviceLeadsToTheSignInFormAndAsksNothingMore() async throws {
        let proxy = try labProxy()
        let lab = try Lab()
        let me = "ula\(Lab.run)"
        let registered = try await lab.register(me, "ula-secret-1", signedIn: true)
        let other = try XCTUnwrap(registered.token)
        signIn(Lab(through: proxy), me, "ula-secret-1")
        let gone = try await newToken(proxy, of: me)
        let deviceId = try await device(lab, of: gone)
        app.terminate()
        // Deleted from the other sign-in, with the password.
        let path = "/_matrix/client/v3/devices/\(deviceId)"
        var session: String?
        do {
            _ = try await lab.call("DELETE", path, [:], token: other)
        } catch let error as LabError {
            let json = error.what.firstIndex(of: "{").map { String(error.what[$0...]) } ?? ""
            session = (try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any])?["session"] as? String
        }
        if let session {
            _ = try await lab.call("DELETE", path, ["auth": [
                "type": "m.login.password", "identifier": ["type": "m.id.user", "user": me],
                "password": "ula-secret-1", "session": session,
            ]], token: other)
        }
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(notice("This device was signed out").waitForExistence(timeout: 60), "the form, saying why")
        XCTAssertTrue(app.textFields["username"].isEnabled, "the sign-in form, for anyone")
        shot("signed-out")
        try await asksNothingMore(proxy, with: gone, "signed out")
    }
}
