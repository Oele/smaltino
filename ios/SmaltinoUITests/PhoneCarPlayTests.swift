import XCTest

/// Smaltino in Apple's CarPlay Simulator, with the test iPhone on its cable (scripts/ios-device.sh;
/// skipped in a simulator): a session held open for someone at the Mac, who drives the
/// simulator's window while this keeps the app signed in to the lab, with conversations to
/// read out (docs/IOS-DEVICE.md, "CarPlay Simulator"). Nothing here touches the car's screen:
/// that is the simulator's window on the Mac.
///
/// Only where a session was asked for at the lab (scripts/carplay-session.sh): the account
/// `carsim`, whose account data `net.oele.smaltino.carsim` says to hold, and until when.
/// Without it, or past that time, the test skips at once, so that a run of every test on the
/// phone never waits here.
///
/// What it makes: a conversation of two with Tom Baker and a group of his (Kiln), each with
/// something unread; an encrypted group (Station) in which two people write; and ten rooms in
/// which nothing waits, written in after the others, so that a list in the order things were
/// written in would have them first. Then it holds: it does what the session asks next (a
/// message from one of the others, a request said to Siri, the phone locked or woken, a
/// picture of Smaltino), and tells the session what the app shows and what Siri asked of it,
/// in `net.oele.smaltino.carsim.state`, every few seconds while the app is in front.
final class PhoneCarPlayTests: AppTest {
    private static let control = "net.oele.smaltino.carsim"

    func testHoldForTheCarPlaySimulator() async throws {
        try Phone.needed()
        let lab = try Lab()
        // The session's account, and what it asks.
        guard let login = try? await lab.call("POST", "/_matrix/client/v3/login", [
            "type": "m.login.password", "identifier": ["type": "m.id.user", "user": "carsim"],
            "password": "carsim-control-1",
        ]), let carsim = login["user_id"] as? String, let token = login["access_token"] as? String else {
            throw XCTSkip("no CarPlay session asked for at the lab (scripts/carplay-session.sh)")
        }
        let session = Someone(lab: lab, userId: carsim, token: token)
        let asked = try? await session.data(Self.control)
        guard let asked, asked["hold"] as? Bool == true,
              let until = asked["until"] as? Double, until > Date().timeIntervalSince1970 else {
            throw XCTSkip("no CarPlay session to hold now")
        }

        let run = Lab.run
        let me = "cara\(run)", password = "cara-secret-1"
        let cara = try await lab.register(me, password, signedIn: true)
        let tom = try await lab.register("tom\(run)", "tom-secret-1", signedIn: true)
        try await tom.named("Tom Baker")
        try await cara.named("Cara")
        try await lab.register("jan\(run)", "jan-secret-1")
        try await lab.register("kim\(run)", "kim-secret-1")
        let jan = try await Peer.signIn(lab, "jan\(run)", "jan-secret-1")
        let kim = try await Peer.signIn(lab, "kim\(run)", "kim-secret-1")
        let direct = try await tom.createConversationForCalls(with: cara.userId, encrypted: false)
        try await cara.join(direct)
        try await cara.keepDirect(direct, with: tom.userId)
        let kiln = try await tom.createRoom(named: "Kiln", invite: [cara.userId])
        try await cara.join(kiln)
        let station = try await jan.client.createRoom(name: "Station", invite: [cara.userId, kim.client.userId()],
                                                      encrypted: true, space: nil)
        try await eventually("Kim in the Station", seconds: 60) { (try? await kim.client.joinRoom(roomId: station)) != nil }
        try await cara.join(station)
        var quiet: [String] = []
        for n in 1...10 {
            let room = try await cara.createRoom(named: "Room \(n)", invite: [])
            try await cara.send("Notes \(n).", to: room)
            quiet.append(room)
        }

        // iOS asks once whether Siri may use the app (`--ask-siri`, a build for testing asks only
        // then): OK, as a user who wants Siri in the car says. Where it was said before, iOS
        // does not ask again (siri-asked: not asked).
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        var siriAsked = "not asked"
        let askedForSiri = addUIInterruptionMonitor(withDescription: "Siri") { alert in
            guard alert.label.contains("Siri"), alert.buttons["OK"].exists else { return false }
            alert.buttons["OK"].tap()
            siriAsked = "asked, OK"
            return true
        }
        defer { removeUIInterruptionMonitor(askedForSiri) }
        app.launchArguments += ["--car-lab", "--ask-siri"]
        signIn(lab, me, password)
        XCTAssertTrue(app.buttons["room Room 10"].waitForExistence(timeout: 90), "the rooms, in the list")
        let siriAlert = springboard.alerts.containing(NSPredicate(format: "label CONTAINS 'Siri'")).firstMatch
        if siriAlert.waitForExistence(timeout: 10), siriAlert.buttons["OK"].exists {
            siriAlert.buttons["OK"].tap()
            siriAsked = "asked, OK"
        }
        // Written to Cara while the app is open, so that it holds every message.
        try await tom.send("Are you on your way?", to: direct)
        try await tom.send("The kiln is at 900 degrees.", to: kiln)
        try await tom.send("Bring the glaze.", to: kiln)
        let jans = try await jan.client.openTimeline(roomId: station, listener: CarSimUnheard())
        let kims = try await kim.client.openTimeline(roomId: station, listener: CarSimUnheard())
        try await jans.sendText(text: "The train leaves at three.")
        XCTAssertTrue(showing("The train leaves at three.").waitForExistence(timeout: 90), "Jan's message, decrypted")
        try await kims.sendText(text: "De trein vertrekt van spoor zeven.")
        XCTAssertTrue(showing("De trein vertrekt van spoor zeven.").waitForExistence(timeout: 90), "Kim's message, decrypted")
        shot("carsim-ready")

        // Held: what the session asks next, and what the app shows, told to the session.
        let rooms = ["direct": direct, "kiln": kiln, "station": station, "quiet1": quiet[0], "quiet10": quiet[9]]
        var state: [String: Any] = [
            "run": run, "me": cara.userId, "password": password, "rooms": rooms,
            "tokens": ["tom": tom.token ?? "", "cara": cara.token ?? ""], "done": 0, "log": [String](),
            "siri-asked": siriAsked,
        ]
        var log: [String] = []
        func note(_ line: String) {
            log.append("\(Int(Date().timeIntervalSince1970)) \(line)")
            if log.count > 80 { log.removeFirst(log.count - 80) }
        }
        var done = 0
        var told = Date.distantPast
        while true {
            let now = (try? await session.data(Self.control)) ?? [:]
            let deadline = now["until"] as? Double ?? 0
            if now["hold"] as? Bool != true || deadline < Date().timeIntervalSince1970 { break }
            for command in now["commands"] as? [[String: Any]] ?? [] {
                guard let id = command["id"] as? Int, id > done else { continue }
                done = id
                let op = command["op"] as? String ?? ""
                let text = command["text"] as? String ?? ""
                do {
                    switch op {
                    case "send":
                        let room = rooms[command["room"] as? String ?? ""] ?? ""
                        switch command["as"] as? String {
                        case "jan": try await jans.sendText(text: text)
                        case "kim": try await kims.sendText(text: text)
                        default: try await tom.send(text, to: room)
                        }
                    case "siri":
                        XCUIDevice.shared.siriService.activate(voiceRecognitionText: text)
                    case "lock":
                        Phone.lock()
                    case "wake":
                        Phone.wake()
                    case "activate":
                        app.activate()
                    case "home":
                        XCUIDevice.shared.press(.home)
                    case "shot":
                        note("shot \(text): \(shot("carsim-\(text)") ? "kept" : "not kept (not Smaltino alone)")")
                    default:
                        note("not understood: \(op)")
                    }
                    note("done \(id) \(op) \(text)")
                } catch {
                    note("failed \(id) \(op): \(error)")
                }
            }
            if Date().timeIntervalSince(told) > 3 || state["done"] as? Int != done {
                told = Date()
                let front = app.state == .runningForeground
                state["done"] = done
                state["app"] = "\(app.state.rawValue)\(front ? " front" : "")"
                state["log"] = log
                state["updated"] = Date().timeIntervalSince1970
                // (Read only while Smaltino is in front: never another app's screen.)
                if front, !Phone.somethingOver {
                    for name in ["car-list", "car-items", "siri-heard"] {
                        let element = element(name)
                        if element.exists { state[name] = element.label }
                    }
                }
                try? await session.keep(state, as: Self.control + ".state")
            }
            try await Task.sleep(for: .seconds(1))
        }
        state["log"] = log + ["ended"]
        try? await session.keep(state, as: Self.control + ".state")
    }
}

private final class CarSimUnheard: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}

private extension Someone {
    private func escaped(_ part: String) -> String {
        part.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
    }

    /// The account's own data of `type`.
    func data(_ type: String) async throws -> [String: Any] {
        try await lab.call("GET", "/_matrix/client/v3/user/\(escaped(userId))/account_data/\(type)", token: token)
    }

    /// Keeps `content` as the account's own data of `type`.
    func keep(_ content: [String: Any], as type: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(escaped(userId))/account_data/\(type)", content, token: token)
    }

    /// Sets the name others see.
    func named(_ name: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(escaped(userId))/displayname", ["displayname": name],
                               token: token)
    }
}
