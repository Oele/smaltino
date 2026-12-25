import CoreImage
import CoreImage.CIFilterBuiltins
import UIKit
import XCTest

/// Signing in with a QR code, against the lab asaroton with OAuth 2.0 switched on
/// (scripts/lab-oauth.sh start; its address in SMALTINO_OAUTH_LAB, else where that script
/// puts it; skipped where it does not answer). This device all four ways: as a new device
/// that scans the code a device signed in shows, and that shows a code for one to scan; and
/// as the device signed in, showing and scanning. The other device is the core itself. The
/// lab offers MSC4388 beside MSC4108, so every code is MSC4388's (MSC4108's, where a server
/// has only that, is tested in the core: `tests/qr.rs`).
///
/// The camera is stood in for (the simulator has none): where the app scans, it is handed
/// a picture of the code, which it reads as it reads what the camera sees from there on
/// (`--qr-scans`); where it shows a code, the test reads it off the screen. The user's
/// approval at the server's page is given over HTTP, as a browser would (the app shows the
/// page's address in place of opening it: `--qr-approval-shown`). As Android's QrTest.
final class QrTests: AppTest {
    /// Where the picture of a code to scan is put for the app.
    private var picture: URL!

    override func setUp() async throws {
        try await super.setUp()
        let picture = FileManager.default.temporaryDirectory.appending(path: "qr-\(Lab.run).png")
        self.picture = picture
        app.launchArguments += ["--qr-scans", picture.path, "--qr-approval-shown"]
        // (Not in a `tearDown` of this class's own: a test that fails by an assertion has
        // XCTest wait for that on the main thread, which the assertion still holds, for ever.)
        addTeardownBlock { try? FileManager.default.removeItem(at: picture) }
    }

    /// The lab server that signs in through OAuth 2.0; the test is skipped without it.
    private func oauthLab() async throws -> Lab {
        let url = ProcessInfo.processInfo.environment["SMALTINO_OAUTH_LAB"].flatMap { $0.isEmpty ? nil : $0 } ?? "http://localhost:38018"
        var asking = URLRequest(url: URL(string: url + "/_matrix/client/versions")!)
        asking.timeoutInterval = 5
        guard let (_, answer) = try? await URLSession.shared.data(for: asking), (answer as? HTTPURLResponse)?.statusCode == 200 else {
            throw XCTSkip("no lab server with OAuth 2.0 at \(url): scripts/lab-oauth.sh start, and a way to it from the Mac")
        }
        return Lab(at: url)
    }

    /// A device of the account `name`, signed in and with a recovery key: a device lets
    /// another in only with its keys backed up, as that is what it hands over.
    private func deviceWithRecovery(_ lab: Lab, _ name: String, _ password: String) async throws -> Peer {
        try await lab.register(name, password)
        let peer = try await Peer.signIn(lab, name, password)
        try await eventually("the device to vouch for itself", seconds: 60) { peer.security?.device == .verified }
        _ = try await peer.client.newRecoveryKey()
        try await eventually("recovery on", seconds: 60) { peer.security?.recovery == .enabled }
        return peer
    }

    /// Waits for a step of the other device's side, and gives what `find` makes of it; fails
    /// at once with what went wrong on that side, if something did.
    private func step<R>(_ side: QrSide, _ what: String, seconds: Double = 90, _ find: (QrStep) -> R?) async throws -> R {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if let found = side.steps.compactMap(find).first { return found }
            if let problem = side.problem { throw LabError(what: "\(what): the other device failed: \(problem)") }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(300))
        }
        throw LabError(what: "not within \(Int(seconds)) s: \(what); the other device was told \(side.steps)")
    }

    /// Something of a step the app shows, by the name the tests know it by: its value.
    private func shown(_ id: String, _ what: String) -> String {
        let found = element(id)
        if !found.waitForExistence(timeout: 90) { shot("qr-without-\(id)") }
        XCTAssertTrue(found.exists, what)
        return found.value as? String ?? ""
    }

    /// Puts a picture of a QR code of `code` where the app looks for one to scan. Drawn by
    /// Apple's maker, which writes a code in pieces of several kinds: all of them are to be
    /// read back.
    private func handIn(_ code: Data) throws {
        let maker = CIFilter.qrCodeGenerator()
        maker.message = code
        maker.correctionLevel = "M"
        let cells = try XCTUnwrap(maker.outputImage)
        let large = cells.transformed(by: CGAffineTransform(scaleX: 8, y: 8))
        let ground = CIImage(color: .white).cropped(to: large.extent.insetBy(dx: -32, dy: -32))
        let whole = large.composited(over: ground)
        let image = try XCTUnwrap(CIContext().createCGImage(whole, from: whole.extent))
        try XCTUnwrap(UIImage(cgImage: image).pngData()).write(to: picture)
    }

    /// The bytes of the QR code the app shows, read off the screen as a scanner would. It
    /// is to be bytes in one piece, which is what Android's reader takes.
    private func codeOnScreen() throws -> Data {
        let code = element("qr-code")
        if !code.waitForExistence(timeout: 90) { shot("qr-without-code") }
        XCTAssertTrue(code.exists, "the code, shown")
        XCTAssertEqual(code.label, "QR code to sign in with")
        let image = try XCTUnwrap(code.screenshot().image.cgImage)
        // (CoreImage's own detector: Vision's finds nothing in a simulator.)
        let detector = try XCTUnwrap(CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh]))
        let found = detector.features(in: CIImage(cgImage: image)).compactMap { ($0 as? CIQRCodeFeature)?.symbolDescriptor }
        let descriptor = try XCTUnwrap(found.first, "a QR code on the screen")
        let data = [UInt8](descriptor.errorCorrectedPayload)
        // Half a byte says what kind of data follows (4: bytes), then how many (a byte, or
        // two from version 10 on), then the bytes, then half a byte of nothing.
        XCTAssertEqual(data[0] >> 4, 4, "the code begins with bytes")
        let wide = descriptor.symbolVersion >= 10
        var halves = data.flatMap { [$0 >> 4, $0 & 15] }.dropFirst()
        func take(_ count: Int) -> Int {
            let value = halves.prefix(count).reduce(0) { $0 << 4 | Int($1) }
            halves = halves.dropFirst(count)
            return value
        }
        let count = take(wide ? 4 : 2)
        let bytes = Data((0..<count).map { _ in UInt8(take(2)) })
        XCTAssertEqual(take(1), 0, "and ends after them: one piece")
        XCTAssertTrue(isMsc4388(bytes), "a sign-in code, of MSC4388")
        return bytes
    }

    /// Whether `code` is a sign-in code of MSC4388: the version the lab offers beside MSC4108,
    /// and which is then shown.
    private func isMsc4388(_ code: Data) -> Bool {
        code.starts(with: Array("IO_ELEMENT_MSC4388".utf8))
    }

    /// The app, started without an account, with the lab's address on its form and the ways
    /// to sign in there known to it.
    private func startAtForm(_ lab: Lab) {
        app.launch()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        server.typeText(lab.url)
        XCTAssertTrue(showing("Sign in at the server's own page instead").waitForExistence(timeout: 30), "the server's ways to sign in, known")
    }

    /// The app is signed in: the rooms, and this device verified at once, with nothing
    /// asked of the user about it.
    private func signedInAndVerified() async throws {
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 90), "signed in: the rooms")
        notNowToSavingThePassword(seconds: 3)
        openAccount()
        tap(element("security"), until: element("device-verified"), "this device, verified at once")
        XCTAssertFalse(element("recovery-key-entry").exists, "no key asked for")
        shot("qr-verified")
    }

    /// As a new device, scanning the code that a device signed in shows.
    func testANewDeviceScansTheCodeOfADeviceSignedIn() async throws {
        let lab = try await oauthLab()
        let name = "ann\(Lab.run)"
        let ann = try await deviceWithRecovery(lab, name, "ann-secret-1")
        let granting = QrLogin()
        let side = QrSide()
        let granted = Task {
            do { try await ann.client.grantShowing(login: granting, listener: side) } catch { side.failed(error) }
        }
        let code = try await step(side, "the code shown by the device signed in") { if case let .showCode(code) = $0 { code } else { nil } }
        XCTAssertTrue(isMsc4388(code), "a code of MSC4388 to scan")
        try handIn(code)

        app.launch()
        XCTAssertTrue(app.buttons["sign-in-qr"].waitForExistence(timeout: 30), "the way to a QR sign-in, on the form")
        app.buttons["sign-in-qr"].tap()
        XCTAssertTrue(app.buttons["qr-scan"].waitForExistence(timeout: 15), "the way to scan")
        XCTAssertFalse(app.buttons["qr-show"].exists, "no code to show without a server")
        XCTAssertEqual(element("qr-stage").label, "Step 1 of 4")
        shot("qr-sign-in")
        app.buttons["qr-scan"].tap()
        let digits = shown("told-check-code", "the digits to type on the other device")
        XCTAssertEqual(digits.count, 2, "two digits: \(digits)")
        XCTAssertEqual(element("qr-stage").label, "Step 2 of 4")
        shot("qr-check-code")
        try await granting.enterCheckCode(typed: digits)
        let url = try await step(side, "the page to approve at") { if case let .approve(url) = $0 { url } else { nil } }
        try await granting.approvalOpened()
        // The app shows the code the page shows: that is how the user knows it is this device.
        let approval = shown("approval-code", "the code to check on the page")
        XCTAssertEqual(element("qr-stage").label, "Step 3 of 4")
        shot("qr-approval-code")
        let page = try await approveInBrowser(url, name, "ann-secret-1")
        XCTAssertTrue(approval.count >= 4 && page.filter { $0.isLetter || $0.isNumber }.contains(approval.filter { $0.isLetter || $0.isNumber }),
                      "\(approval) on the page")

        try await signedInAndVerified()
        await granted.value
        XCTAssertNil(side.problem, "the device signed in, done without a failure")
        try await calledAsItIs(among: ann.client)
        XCTAssertTrue(side.steps.contains(.done), "the device signed in, told it is done: \(side.steps)")
    }

    /// As a new device, showing a code for a device signed in to scan: at the server typed
    /// on the form, which signs in through OAuth 2.0.
    func testANewDeviceShowsACodeToADeviceSignedIn() async throws {
        let lab = try await oauthLab()
        let name = "cor\(Lab.run)"
        let cor = try await deviceWithRecovery(lab, name, "cor-secret-1")

        startAtForm(lab)
        app.buttons["sign-in-qr"].tap()
        let show = app.buttons["qr-show"]
        XCTAssertTrue(show.waitForExistence(timeout: 15), "the way to show a code, for a server that signs in through OAuth 2.0")
        show.tap()
        let code = try codeOnScreen()
        XCTAssertTrue(showing("“Link a new device”, and scan this code.").exists, "what to do with it")
        shot("qr-shown")

        let granting = QrLogin()
        let side = QrSide()
        let granted = Task {
            do { try await cor.client.grantScanned(login: granting, code: code, listener: side) } catch { side.failed(error) }
        }
        let digits = try await step(side, "the digits the device signed in shows") { if case let .tellCheckCode(digits) = $0 { digits } else { nil } }
        let field = app.textFields["check-code"]
        XCTAssertTrue(field.waitForExistence(timeout: 60), "the digits asked for")
        field.tap()
        field.typeText(digits)
        shot("qr-type-check-code")
        app.buttons["check-code-continue"].tap()
        let url = try await step(side, "the page to approve at") { if case let .approve(url) = $0 { url } else { nil } }
        try await granting.approvalOpened()
        let approval = shown("approval-code", "the code to check on the page")
        let page = try await approveInBrowser(url, name, "cor-secret-1")
        XCTAssertTrue(approval.count >= 4 && page.filter { $0.isLetter || $0.isNumber }.contains(approval.filter { $0.isLetter || $0.isNumber }),
                      "\(approval) on the page")

        try await signedInAndVerified()
        await granted.value
        XCTAssertNil(side.problem, "the device signed in, done without a failure")
        try await calledAsItIs(among: cor.client)
    }

    /// As the device signed in: lets a new device in by showing it a code, and another by
    /// scanning the code it shows. Each comes out signed in to the same account, and
    /// verified at once.
    func testADeviceSignedInLetsNewOnesIn() async throws {
        let lab = try await oauthLab()
        let name = "bea\(Lab.run)"
        try await lab.register(name, "bea-secret-1")
        signIn(lab, name, "bea-secret-1")
        // A recovery key first: without one there is nothing to hand over.
        tap(element("notice Set up recovery"), until: element("create-recovery-key"), "the security screen")
        element("create-recovery-key").tap()
        XCTAssertTrue(element("recovery-key").waitForExistence(timeout: 60), "the recovery key")
        app.buttons["I have saved it"].tap()
        XCTAssertTrue(element("device-verified").waitForExistence(timeout: 60), "recovery on")
        app.buttons["security-close"].tap()

        openAccount()
        tap(element("devices"), until: app.buttons["link-device-open"], "the devices, with the way to link one")
        XCTAssertTrue(showing("Sign in on another device by a QR code, verified at once.").exists, "what it is for")

        // Showing a code, which the new device scans.
        app.buttons["link-device-open"].tap()
        XCTAssertTrue(app.buttons["link-show"].waitForExistence(timeout: 15), "the way to show a code")
        shot("qr-link")
        app.buttons["link-show"].tap()
        let code = try codeOnScreen()
        XCTAssertTrue(showing("choose “Sign in with a QR code”").exists, "what to do with it")
        shot("qr-link-shown")
        let first = try await newDevice(lab, name, "bea-secret-1", side: QrSide()) { login, side, store in
            try await login.signInScanned(storeDir: store, storeKey: nil, code: code, home: "https://smaltino.example/", listener: side)
        } check: { side in
            // The new device shows two digits, typed in here.
            let digits = try await self.step(side, "the digits the new device shows") { if case let .tellCheckCode(digits) = $0 { digits } else { nil } }
            let field = self.app.textFields["check-code"]
            XCTAssertTrue(field.waitForExistence(timeout: 60), "the digits asked for")
            field.tap()
            field.typeText(digits)
            self.app.buttons["check-code-continue"].tap()
        }
        XCTAssertEqual(first.userId(), "@\(name):oauth.lab", "the same account")
        try await verified(first, "the device that scanned")

        // Scanning the code that a new device shows.
        app.buttons["link-device-open"].tap()
        XCTAssertTrue(app.buttons["link-scan"].waitForExistence(timeout: 15), "the way to scan")
        let second = try await newDevice(lab, name, "bea-secret-1", side: QrSide()) { login, side, store in
            try await login.signInShowing(storeDir: store, storeKey: nil, homeserver: lab.url, home: "https://smaltino.example/", listener: side)
        } check: { side in
            let code = try await self.step(side, "the code shown by the new device") { if case let .showCode(code) = $0 { code } else { nil } }
            XCTAssertTrue(self.isMsc4388(code), "a code of MSC4388 to scan")
            try self.handIn(code)
            self.app.buttons["link-scan"].tap()
            // This device shows two digits, typed in on the new one.
            let digits = self.shown("told-check-code", "the digits to type on the new device")
            _ = try await self.step(side, "the new device asking for them") { $0 == .typeCheckCode ? true : nil }
            try await side.login.enterCheckCode(typed: digits)
        }
        XCTAssertEqual(second.userId(), first.userId(), "the same account")
        try await verified(second, "the device that showed its code")
    }

    /// A sign-in at the server's own page renews its tokens once they have run out, and keeps
    /// the renewal where the app and its extension for notifications both take it from
    /// (`KeptSessions`). Started with the access token it kept run out
    /// (`--kept-token-ran-out`), the app renews and reads what comes; started once more as it
    /// is, it is still signed in, on what it renewed: had the renewal not been kept, the
    /// server would refuse the refresh token from before (the tokens that replaced it were
    /// used) and the app would be signed out. The extension renews the same way, through the
    /// same keeper; that is tested in the core (`tests/qr.rs`), as this lab server reaches no
    /// push gateway, and a notification through Apple cannot be had of it.
    func testATokenThatRanOutIsRenewedAndTheRenewalKept() async throws {
        let lab = try await oauthLab()
        let run = Lab.run
        let name = "eve\(run)"
        let eve = try await deviceWithRecovery(lab, name, "eve-secret-1")
        let wim = try await lab.register("wim\(run)", "wim-secret-1", signedIn: true)

        // Signed in by scanning the code that Eve's other device shows.
        let granting = QrLogin()
        let side = QrSide()
        let granted = Task {
            do { try await eve.client.grantShowing(login: granting, listener: side) } catch { side.failed(error) }
        }
        let code = try await step(side, "the code shown by the device signed in") { if case let .showCode(code) = $0 { code } else { nil } }
        try handIn(code)
        app.launch()
        XCTAssertTrue(app.buttons["sign-in-qr"].waitForExistence(timeout: 30), "the way to a QR sign-in, on the form")
        app.buttons["sign-in-qr"].tap()
        XCTAssertTrue(app.buttons["qr-scan"].waitForExistence(timeout: 15), "the way to scan")
        app.buttons["qr-scan"].tap()
        let digits = shown("told-check-code", "the digits to type on the other device")
        try await granting.enterCheckCode(typed: digits)
        let url = try await step(side, "the page to approve at") { if case let .approve(url) = $0 { url } else { nil } }
        try await granting.approvalOpened()
        _ = shown("approval-code", "the code to check on the page")
        _ = try await approveInBrowser(url, name, "eve-secret-1")
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 90), "signed in: the rooms")
        await granted.value
        notNowToSavingThePassword(seconds: 3)

        // Wim writes to her, in a room the app has open.
        let room = "Kiln \(run)"
        let roomId = try await wim.createRoom(named: room, invite: [eve.client.userId()])
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: element("composer"), "the conversation")
        _ = try await wim.send("The kiln is loaded.", to: roomId)
        XCTAssertTrue(message("The kiln is loaded.").waitForExistence(timeout: 60), "a message, before anything ran out")

        // Started again, the access token kept run out: renewed, and on it goes.
        app.terminate()
        app.launchArguments = ["--mute", "--kept-token-ran-out"]
        app.launch()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 60), "the conversation, after a start with a token that ran out")
        _ = try await wim.send("Firing at noon.", to: roomId)
        XCTAssertTrue(message("Firing at noon.").waitForExistence(timeout: 60), "a message, read with renewed tokens")
        XCTAssertFalse(app.textFields["server"].exists, "signed out")

        // Started once more as it is: the renewal was kept.
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 60), "the conversation, on the renewal that was kept")
        _ = try await wim.send("Cooling till Friday.", to: roomId)
        XCTAssertTrue(message("Cooling till Friday.").waitForExistence(timeout: 60), "a message, read with the tokens kept")
        XCTAssertFalse(app.textFields["server"].exists, "signed out")
        shot("qr-renewed-and-kept")
    }

    /// A new device (the core itself) signs in by `signIn`, let in by the app, where the
    /// link screen is open: `check` does the part with the code and the digits; then the
    /// app asks to approve, the approval is given at the server's page, and the app says it
    /// is done. Gives the new device.
    private func newDevice(
        _ lab: Lab, _ name: String, _ password: String, side: QrSide,
        _ signIn: @escaping @Sendable (QrLogin, QrSide, String) async throws -> Client,
        check: (QrSide) async throws -> Void
    ) async throws -> Client {
        let store = FileManager.default.temporaryDirectory.appending(path: "smaltino-peers/\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: store, withIntermediateDirectories: true)
        let login = side.login
        let signingIn = Task { () -> Client? in
            do { return try await signIn(login, side, store.path) } catch { side.failed(error); return nil }
        }
        try await check(side)
        let approve = app.buttons["approve"]
        XCTAssertTrue(approve.waitForExistence(timeout: 90), "the way to approve")
        XCTAssertEqual(element("qr-stage").label, "Step 3 of 4")
        shot("qr-approve")
        approve.tap()
        let address = element("approve-url")
        XCTAssertTrue(address.waitForExistence(timeout: 15), "the page handed over")
        _ = try await approveInBrowser(address.label, name, password)
        XCTAssertTrue(element("qr-done").waitForExistence(timeout: 120), "done")
        XCTAssertTrue(showing("The new device is signed in, and verified.").exists)
        XCTAssertEqual(element("qr-stage").label, "Step 4 of 4")
        shot("qr-done")
        app.buttons["qr-close"].tap()
        XCTAssertTrue(app.buttons["link-device-open"].waitForExistence(timeout: 15), "the devices again")
        let client = await signingIn.value
        XCTAssertNil(side.problem, "the new device, signed in without a failure")
        return try XCTUnwrap(client, "the new device")
    }

    /// Waits for the app's device to say what it is called, which it had no way to as it signed
    /// in: as the account's other device, `client`, lists it.
    private func calledAsItIs(among client: Client) async throws {
        let heard = QrDevicesKept()
        let watching = client.subscribeDevices(listener: heard)
        defer { watching.cancel() }
        let name = "Smaltino on \(UIDevice.current.model)"
        try await eventually("the new device, called \(name)", seconds: 60) { heard.devices.contains { !$0.isCurrent && $0.name == name } }
    }

    /// Waits until a new device's own account vouches for it.
    private func verified(_ client: Client, _ what: String) async throws {
        let heard = QrSecurityKept()
        let watching = client.subscribeSecurity(listener: heard)
        await client.startSync()
        try await eventually("\(what), verified at once", seconds: 60) { heard.security?.device == .verified }
        watching.cancel()
        await client.stopSync()
    }

    /// The user approves the new device's sign-in at `url`, as a browser would: the server's
    /// sign-in page first, then allowing it. Gives the page where it was allowed.
    private func approveInBrowser(_ url: String, _ name: String, _ password: String) async throws -> String {
        var cookies: [String: String] = [:]
        var (at, page) = try await fetch(try XCTUnwrap(URL(string: url)), nil, &cookies)
        if page.contains("name=\"password\"") {
            let (action, fields) = try form(page, at, nil)
            (at, page) = try await fetch(action, fields + [("username", name), ("password", password)], &cookies)
        }
        let (action, fields) = try form(page, at, ("action", "allow"))
        _ = try await fetch(action, fields, &cookies)
        return page
    }

    /// GETs `url`, or POSTs `form` to it; follows where it is sent on; gives where it ended
    /// and what was said there. The cookies are kept by hand and sent whatever they say of
    /// themselves: the server's are for https alone, the lab has none, and iOS would keep
    /// them back.
    private func fetch(_ url: URL, _ form: [(String, String)]?, _ cookies: inout [String: String]) async throws -> (URL, String) {
        var at = url
        var post = form
        for _ in 0..<8 {
            var request = URLRequest(url: at)
            request.httpShouldHandleCookies = false
            if !cookies.isEmpty {
                request.setValue(cookies.map { "\($0)=\($1)" }.joined(separator: "; "), forHTTPHeaderField: "Cookie")
            }
            if let post {
                let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._~"))
                request.httpMethod = "POST"
                request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
                request.httpBody = Data(post.map { key, value in
                    key.addingPercentEncoding(withAllowedCharacters: allowed)! + "=" + value.addingPercentEncoding(withAllowedCharacters: allowed)!
                }.joined(separator: "&").utf8)
            }
            let (data, response) = try await URLSession.shared.data(for: request, delegate: QrNotSentOn())
            guard let answer = response as? HTTPURLResponse else { throw LabError(what: "\(at): no answer") }
            // (Several cookies come as one line, with commas between them.)
            let set = answer.value(forHTTPHeaderField: "Set-Cookie") ?? ""
            for cookie in set.matches(of: #/(?:^|, )([^=;, ]+)=([^;]*)/#) { cookies[String(cookie.1)] = String(cookie.2) }
            let said = String(decoding: data, as: UTF8.self)
            if (300..<400).contains(answer.statusCode), let on = answer.value(forHTTPHeaderField: "Location"),
               let next = URL(string: on, relativeTo: at) {
                at = next.absoluteURL
                post = nil
                continue
            }
            guard (200..<300).contains(answer.statusCode) else { throw LabError(what: "\(at): \(answer.statusCode) \(said.prefix(300))") }
            return (at, said)
        }
        throw LabError(what: "sent on too many times from \(url)")
    }

    /// The first form on `page` (or the one that sends `want`): where it goes, and its fields.
    private func form(_ page: String, _ base: URL, _ want: (String, String)?) throws -> (URL, [(String, String)]) {
        func attribute(_ tag: Substring, _ name: String) -> String? {
            guard let found = tag.firstMatch(of: try! Regex("\(name)=\"([^\"]*)\"")), let value = found.output[1].substring else { return nil }
            return value.replacingOccurrences(of: "&amp;", with: "&")
        }
        for form in page.components(separatedBy: "<form").dropFirst() {
            let inside = form.components(separatedBy: "</form>")[0]
            let head = inside.prefix { $0 != ">" }
            var fields: [(String, String)] = []
            var hasWant = want == nil
            for tag in inside.split(separator: "<") where tag.hasPrefix("input") || tag.hasPrefix("button") {
                guard let name = attribute(tag, "name") else { continue }
                let value = attribute(tag, "value") ?? ""
                let wanted = want.map { $0 == (name, value) } ?? false
                hasWant = hasWant || wanted
                if wanted || tag.contains("type=\"hidden\"") { fields.append((name, value)) }
            }
            if hasWant, let action = URL(string: attribute(head, "action") ?? "", relativeTo: base) { return (action.absoluteURL, fields) }
        }
        throw LabError(what: "no such form on the page: \(page.prefix(600))")
    }
}

extension Lab {
    /// A lab server at an address of its own: the one that signs in through OAuth 2.0.
    init(at url: String) { self.url = url }
}

/// One side of a QR sign-in in these tests, the core itself: its sign-in, the steps it was
/// told of as they came, and what went wrong with it (on the core's threads, hence the lock).
private final class QrSide: QrStepListener, @unchecked Sendable {
    let login = QrLogin()
    private let lock = NSLock()
    private var told: [QrStep] = []
    private var failure: String?

    var steps: [QrStep] { lock.withLock { told } }
    var problem: String? { lock.withLock { failure } }

    func onStep(step: QrStep) { lock.withLock { told.append(step) } }
    func failed(_ error: Error) { lock.withLock { failure = "\(error)" } }
}

/// Has a request not follow where it is sent on: the test does, and sees each answer's cookies.
private final class QrNotSentOn: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest) async -> URLRequest? {
        nil
    }
}

/// What a new device in these tests says of its own safety.
private final class QrSecurityKept: SecurityListener, @unchecked Sendable {
    private let lock = NSLock()
    private var latest: Security?
    var security: Security? { lock.withLock { latest } }
    func onChange(security: Security) { lock.withLock { latest = security } }
}

/// The account's devices, as one of them lists them.
private final class QrDevicesKept: DevicesListener, @unchecked Sendable {
    private let lock = NSLock()
    private var latest: [Device] = []
    var devices: [Device] { lock.withLock { latest } }
    func onUpdate(devices: [Device]) { lock.withLock { latest = devices } }
}
