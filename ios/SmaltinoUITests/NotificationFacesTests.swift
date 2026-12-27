import XCTest

/// Who a notification is from, with their picture, as iOS shows it for an app that people
/// talk in (the extension's NotificationFaces.swift): messages in rooms with and without a
/// picture, from someone with and without one, in a conversation of two, calls, and
/// invitations, with pictures and, where the account says so, without. It takes Apple's
/// leave (SmaltinoNotificationFaces in the extension's Info.plist, with the entitlement):
/// without it these fail. The extension runs only for a notification that came through
/// Apple, so these need Apple, as PushTests' with Apple in it (SMALTINO_IOS_APPLE: the
/// address of a gateway with Apple's key that the lab asaroton reaches); they are skipped
/// otherwise.
///
/// What the banner shows is seen in its words and kept as a picture of the screen; whether
/// a picture was put on it is read from the notifications the app has from iOS, which a
/// build for testing tells (`--tell-notifications`, NotificationsTold.swift).
final class NotificationFacesTests: AppTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    func testNotificationsShowWhoWroteCallsAndInvitesWithTheirPictures() async throws {
        let real = try facesGateway()
        let lab = try Lab()
        let run = Lab.run
        let me = "ivy\(run)"
        let ivy = try await lab.register(me, "ivy-secret-1", signedIn: true)
        let jon = try await lab.register("jon\(run)", "jon-secret-1", signedIn: true)
        let kit = try await lab.register("kit\(run)", "kit-secret-1", signedIn: true)
        let lou = try await lab.register("lou\(run)", "lou-secret-1", signedIn: true)
        try await jon.setPicture(pngOf(.systemOrange, width: 96, height: 96), mime: "image/png")
        try await kit.setPicture(pngOf(.systemTeal, width: 96, height: 96), mime: "image/png")

        // A room of Jon's with a picture of its own, and a conversation of two with Kit.
        let room = "Kiln shed \(run)"
        let roomId = try await jon.createRoom(named: room, invite: [ivy.userId, lou.userId])
        let roomPicture = try await jon.uploadMedia(pngOf(.systemPurple, width: 96, height: 96), mime: "image/png", named: "shed.png")
        try await jon.setState("m.room.avatar", ["url": roomPicture], in: roomId)
        try await ivy.join(roomId)
        try await lou.join(roomId)
        let conversation = try await kit.createConversationForCalls(with: ivy.userId, encrypted: false)
        try await ivy.join(conversation)
        // And one of Jon's without a picture.
        let bare = "Wedging table \(run)"
        let bareId = try await jon.createRoom(named: bare, invite: [ivy.userId, lou.userId])
        try await ivy.join(bareId)
        try await lou.join(bareId)

        app.launchArguments += ["--tell-notifications"]
        try await signInToBeWokenForFaces(lab, me, "ivy-secret-1", ivy, through: real)
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 60), "the room, in the list")

        // Out of sight: a message in the room, one there from Lou, who has no picture, one
        // from Kit, a call told of in the room, a call of an older kind from Kit, and an
        // invitation from Jon to a room with a picture. Each says who (and, but between two,
        // where) where its title was, and what below.
        try await outOfSightForFaces()
        try await jon.send("Bisque load is in.", to: roomId)
        facesBanner("Bisque load is in.", by: "jon\(run)", in: room, "faces-message-in-a-room")
        try await lou.send("Glaze is mixed.", to: roomId)
        facesBanner("Glaze is mixed.", by: "lou\(run)", in: room, "faces-message-without-a-picture")
        try await jon.send("Clay is wedged.", to: bareId)
        facesBanner("Clay is wedged.", by: "jon\(run)", in: bare, "faces-message-in-a-room-without-a-picture")
        try await kit.send("Coming by at five.", to: conversation)
        facesBanner("Coming by at five.", by: "kit\(run)", "faces-message-of-two")
        try await jon.joinCall(in: roomId)
        try await jon.tellOfACall(in: roomId)
        facesBanner("jon\(run) started a call", by: "jon\(run)", in: room, "faces-call-in-a-room")
        try await kit.callAsOlderAppsDo(in: conversation)
        facesBanner("kit\(run) started a call", by: "kit\(run)", "faces-call-of-an-older-kind")
        // (Of two the room is named after Kit, and said once.)
        XCTAssertFalse(facesLabel("kit\(run) started a call").contains("call in"), "a call between two, said where")
        let invitedTo = "Raku day \(run)"
        let invitation = try await jon.createRoom(named: invitedTo, invite: [])
        let otherPicture = try await jon.uploadMedia(pngOf(.systemGreen, width: 96, height: 96), mime: "image/png", named: "raku.png")
        try await jon.setState("m.room.avatar", ["url": otherPicture], in: invitation)
        try await jon.invite(ivy.userId, to: invitation)
        facesBanner("jon\(run) invited you", by: "jon\(run)", in: invitedTo, "faces-invitation")

        // What iOS has of them, as the app reads it: each with who's picture, and the room's
        // where it is not a conversation of two.
        app.activate()
        let told = element("notifications-told")
        try await eventually("the seven notifications, as iOS has them", seconds: 30) {
            told.exists && told.label.components(separatedBy: " ¶ ").count >= 7
        }
        let all = told.label.components(separatedBy: " ¶ ")
        // (Each "title | subtitle | body | kind | sound | faces | turns".)
        func faces(of words: String) -> String? {
            all.first { $0.contains(words) }?.components(separatedBy: " | ").dropFirst(5).first
        }
        func kindAndSound(of words: String) -> String? {
            all.first { $0.contains(words) }?.components(separatedBy: " | ").dropFirst(3).prefix(2).joined(separator: " ")
        }
        XCTAssertEqual(faces(of: "Bisque load is in."), "who room", "a message in a room: \(all)")
        XCTAssertEqual(faces(of: "Glaze is mixed."), "room", "a message from someone without a picture: \(all)")
        XCTAssertEqual(faces(of: "Clay is wedged."), "who", "a message in a room without a picture: \(all)")
        XCTAssertEqual(faces(of: "Coming by at five."), "who", "a message in a conversation of two: \(all)")
        XCTAssertEqual(faces(of: "jon\(run) started a call"), "who room", "a call told of in a room: \(all)")
        XCTAssertEqual(faces(of: "kit\(run) started a call"), "who", "a call of an older kind: \(all)")
        XCTAssertEqual(faces(of: "invited you"), "who room", "an invitation: \(all)")
        // What it was besides its words stays as the extension had it: a message can be
        // answered from its notification, and between two it comes with a sound.
        XCTAssertEqual(kindAndSound(of: "Bisque load is in."), "message silent", "a message in a room: \(all)")
        XCTAssertEqual(kindAndSound(of: "Coming by at five."), "message sound", "a message between two: \(all)")
        XCTAssertEqual(kindAndSound(of: "invited you")?.hasPrefix(" "), true, "an invitation, which cannot be answered: \(all)")
        try await jon.leaveCall(in: roomId)

        // Where the account says invitations show no pictures, the notification of one has
        // none either: the extension hears it from the app.
        openSettings("conversations")
        flip("invite-pictures")
        XCTAssertFalse(isOn(toggle("invite-pictures")), "pictures in invitations, off")
        closeAccount()
        try await outOfSightForFaces()
        let unpictured = "Kiln opening \(run)"
        let second = try await jon.createRoom(named: unpictured, invite: [])
        let secondPicture = try await jon.uploadMedia(pngOf(.systemRed, width: 96, height: 96), mime: "image/png", named: "opening.png")
        try await jon.setState("m.room.avatar", ["url": secondPicture], in: second)
        try await jon.invite(ivy.userId, to: second)
        facesBanner("jon\(run) invited you", by: "jon\(run)", in: unpictured, "faces-invitation-without-pictures")
        app.activate()
        try await eventually("the second invitation, as iOS has it", seconds: 30) {
            told.label.components(separatedBy: " ¶ ").count >= 8
        }
        // (The newest first.)
        let newest = told.label.components(separatedBy: " ¶ ")
        XCTAssertEqual(newest.first { $0.contains("invited you") }?.components(separatedBy: " | ").dropFirst(5).first, "",
                       "an invitation where the account shows none: \(newest)")
    }

    // MARK: helpers

    /// The address of a gateway with Apple's key, where the test was asked to go through
    /// Apple; skipped otherwise.
    private func facesGateway() throws -> String {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("with Apple in it only when asked for: SMALTINO_IOS_APPLE")
        }
        return real
    }

    /// Signs in as `name` with notifications on, through the gateway at `real` that has
    /// Apple's key, and waits until the homeserver has the token Apple gave this simulator.
    private func signInToBeWokenForFaces(_ lab: Lab, _ name: String, _ password: String, _ someone: Someone,
                                         through real: String) async throws {
        app.launchArguments += ["--push-gateway", real]
        signIn(lab, name, password)
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        for _ in 0..<3 where turnOn.exists {
            notNowToSavingThePassword(seconds: 0)
            turnOn.tap()
            if turnOn.waitForNonExistence(timeout: 5) { break }
        }
        let allow = springboard.buttons["Allow"]
        let until = Date().addingTimeInterval(60)
        while Date() < until {
            if allow.exists { allow.tap() }
            let keys = try await someone.pushers().compactMap { $0["pushkey"] as? String }
            if keys.contains(where: { $0.count >= 64 && $0.allSatisfy(\.isHexDigit) }) { return }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("no token of Apple's at the homeserver")
    }

    /// Sends the app out of sight, and gives it the moment its pause takes.
    private func outOfSightForFaces() async throws {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, out of sight")
        try await Task.sleep(for: .seconds(3))
    }

    /// What the banner that says `words` says, all of it ("SMALTINO, now, who, room, what").
    private func facesLabel(_ words: String) -> String {
        springboard.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS[c] %@", words)).firstMatch.label
    }

    /// Waits for the banner that says `words`, through Apple, sees that it says `who` sent
    /// it and `room` where, and keeps a picture of it as `picture` (and what it says, beside it).
    private func facesBanner(_ words: String, by who: String, in room: String? = nil, _ picture: String) {
        let banner = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", words)).firstMatch
        XCTAssertTrue(banner.waitForExistence(timeout: 90), "the notification that says \"\(words)\", through Apple")
        // (It is there for the test before it has slid into view.)
        Thread.sleep(forTimeInterval: 0.7)
        shot(picture)
        let label = banner.label
        let said = XCTAttachment(string: label)
        said.name = "label of \(picture)"
        said.lifetime = .keepAlways
        add(said)
        XCTAssertTrue(label.contains(who), "who, on the notification: \(label)")
        if let room { XCTAssertTrue(label.contains(room), "where, on the notification: \(label)") }
    }
}

private extension Someone {
    /// Calls as an older kind of call app does, one person another (`m.call.invite`), which
    /// the app does not answer: the core words it "Call".
    func callAsOlderAppsDo(in roomId: String) async throws {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(room)/send/m.call.invite/\(UUID().uuidString)", [
            "call_id": UUID().uuidString, "lifetime": 60_000, "version": 0,
            "offer": ["type": "offer", "sdp": "v=0\r\n"],
        ], token: token)
    }

    /// Tells the others of the room of the call this account is in, as a call app does in a
    /// room larger than two (MSC4075): a word for everyone in it, which does not ring.
    func tellOfACall(in roomId: String) async throws {
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(room)/send/org.matrix.msc4075.rtc.notification/\(UUID().uuidString)", [
            "m.mentions": ["room": true], "notification_type": "notification", "m.call.intent": "audio",
            "sender_ts": now, "lifetime": 30_000,
        ], token: token)
    }
}
