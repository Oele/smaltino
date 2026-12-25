import UIKit
import XCTest

// What the tests of a room's info, its people and a person ask of the lab server, straight
// through the Matrix API: how a room is run and who stands how in it, as the server has it;
// and what an account keeps there for itself.

private func part(_ text: String) -> String {
    text.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
}

extension Lab {
    /// Signs in to an account there is, as one more device of it: to look at what the
    /// account keeps at the server, beside the device the app is.
    func login(_ name: String, _ password: String) async throws -> Someone {
        let answer = try await call("POST", "/_matrix/client/v3/login", [
            "type": "m.login.password", "identifier": ["type": "m.id.user", "user": name], "password": password,
        ])
        return Someone(lab: self, userId: answer["user_id"] as! String, token: answer["access_token"] as? String)
    }
}

extension Someone {
    /// The server's name, as in this account's Matrix ID.
    var server: String { String(userId.split(separator: ":", maxSplits: 1)[1]) }

    /// What the room's state holds of one kind (and key); nil where it holds none.
    func state(_ type: String, key: String = "", in roomId: String) async throws -> [String: Any]? {
        try? await lab.call("GET", "/_matrix/client/v3/rooms/\(part(roomId))/state/\(part(type))/\(part(key))", token: token)
    }

    /// Puts something into the room's state.
    func setState(_ type: String, key: String = "", _ content: [String: Any], in roomId: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(part(roomId))/state/\(part(type))/\(part(key))", content, token: token)
    }

    /// Gives the room the address `#alias:server` and makes that the one it goes by; gives it.
    @discardableResult
    func setAddress(_ alias: String, of roomId: String) async throws -> String {
        let address = "#\(alias):\(server)"
        _ = try await lab.call("PUT", "/_matrix/client/v3/directory/room/\(part(address))", ["room_id": roomId], token: token)
        try await setState("m.room.canonical_alias", ["alias": address], in: roomId)
        return address
    }

    /// Has `userId` run the room beside this account: an admin of it.
    func promote(_ userId: String, in roomId: String) async throws {
        var levels = try await state("m.room.power_levels", in: roomId) ?? [:]
        var users = levels["users"] as? [String: Any] ?? [:]
        users[userId] = 100
        levels["users"] = users
        try await setState("m.room.power_levels", levels, in: roomId)
    }

    /// The power `userId` has in the room, as its state says (0 for who is not named there).
    func power(of userId: String, in roomId: String) async throws -> Int {
        let levels = try await state("m.room.power_levels", in: roomId) ?? [:]
        return (levels["users"] as? [String: Any])?[userId] as? Int ?? 0
    }

    /// Bans `userId` from the room, saying why.
    func ban(_ userId: String, saying reason: String, in roomId: String) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(part(roomId))/ban", ["user_id": userId, "reason": reason], token: token)
    }

    /// How `userId` stands to the room, and why: "join", "invite", "leave", "ban".
    func membership(of userId: String, in roomId: String) async throws -> (String?, String?) {
        let member = try await state("m.room.member", key: userId, in: roomId)
        return (member?["membership"] as? String, member?["reason"] as? String)
    }

    /// Makes a room of an older version, to be upgraded, and invites `invite` to it.
    func createOldRoom(named name: String, invite: [String], version: String = "10") async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "private_chat", "invite": invite, "room_version": version,
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Whether the server lists the room for anyone to find.
    func listed(_ roomId: String) async throws -> Bool {
        let answer = try await lab.call("GET", "/_matrix/client/v3/directory/list/room/\(part(roomId))", token: token)
        return answer["visibility"] as? String == "public"
    }

    /// Invites someone to a room.
    func invite(_ userId: String, to roomId: String) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(part(roomId))/invite", ["user_id": userId], token: token)
    }

    /// Gives this account a picture of its own.
    func setPicture(_ bytes: Data, mime: String) async throws {
        let uploaded = try await lab.bytes("POST", "/_matrix/media/v3/upload?filename=me", bytes, type: mime, token: token)
        let address = (try JSONSerialization.jsonObject(with: uploaded) as? [String: Any])?["content_uri"] as! String
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(part(userId))/avatar_url", ["avatar_url": address], token: token)
    }

    /// Whom this account ignores.
    func ignored() async throws -> [String] {
        let kept = try? await lab.call("GET", "/_matrix/client/v3/user/\(part(userId))/account_data/m.ignored_user_list", token: token)
        return Array((kept?["ignored_users"] as? [String: Any] ?? [:]).keys).sorted()
    }

    /// Mutes a room, as another device of this account would: as the SDK mutes, with a rule
    /// of the room's own that says nothing, before all the others.
    func mute(_ roomId: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/pushrules/global/override/\(part(roomId))", [
            "conditions": [["kind": "event_match", "key": "room_id", "pattern": roomId]], "actions": [String](),
        ], token: token)
    }

    /// Takes that rule away again: the room is heard of as the account's settings say.
    func unmute(_ roomId: String) async throws {
        _ = try await lab.call("DELETE", "/_matrix/client/v3/pushrules/global/override/\(part(roomId))", token: token)
    }

    /// A rule of this account's for what it is told about, by its kind ("override", "room")
    /// and name; nil where there is none.
    func pushRule(_ kind: String, _ ruleId: String) async -> [String: Any]? {
        try? await lab.call("GET", "/_matrix/client/v3/pushrules/global/\(kind)/\(part(ruleId))", token: token)
    }

    /// Sends a file into a room: uploaded, and a message of `kind` ("m.image", "m.file") that
    /// leads to it; with what else its sender says of it (`info`: "w", "h", "duration"), and
    /// words under it with their formatting, pointing at the people `mentioning` names.
    @discardableResult
    func sendFile(_ bytes: Data, named name: String, mime: String, as kind: String, info: [String: Any] = [:],
                  caption: (words: String, html: String, mentioning: [String])? = nil,
                  to roomId: String) async throws -> String {
        let uploaded = try await lab.bytes("POST", "/_matrix/media/v3/upload?filename=\(part(name))", bytes, type: mime, token: token)
        let address = (try JSONSerialization.jsonObject(with: uploaded) as? [String: Any])?["content_uri"] as! String
        let said = info.merging(["mimetype": mime, "size": bytes.count]) { _, given in given }
        var content: [String: Any] = ["msgtype": kind, "body": name, "url": address, "info": said]
        if let caption {
            content.merge([
                "body": caption.words, "filename": name, "format": "org.matrix.custom.html",
                "formatted_body": caption.html, "m.mentions": ["user_ids": caption.mentioning],
            ]) { _, given in given }
        }
        let answer = try await lab.call(
            "PUT", "/_matrix/client/v3/rooms/\(part(roomId))/send/m.room.message/\(UUID().uuidString)",
            content, token: token)
        return answer["event_id"] as! String
    }

    /// Corrects the words under a file of this account's own; the file stays what it was.
    func recaption(_ eventId: String, _ words: String, in roomId: String) async throws {
        let sent = try await events(in: roomId).first { $0["event_id"] as? String == eventId }
        var now = sent?["content"] as! [String: Any]
        now["body"] = words
        now["formatted_body"] = words
        let old = now
        now["body"] = "* \(words)"
        now["m.new_content"] = old
        now["m.relates_to"] = ["rel_type": "m.replace", "event_id": eventId]
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(part(roomId))/send/m.room.message/\(UUID().uuidString)", now, token: token)
    }
}

/// A small picture of one colour, as a PNG.
@MainActor func pngOf(_ colour: UIColor, width: Int = 120, height: Int = 80) -> Data {
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    return UIGraphicsImageRenderer(size: CGSize(width: width, height: height), format: format).pngData { context in
        colour.setFill()
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
    }
}

/// What the tests of a room's info, its people and a person share. (A class of their own,
/// not more of `AppTest`: other tests have helpers of these names for themselves.)
class RoomTest: AppTest {
    /// Turns notifications on from the notice above the rooms, answers iOS's question, and
    /// waits until `someone`'s homeserver has a token for this device (one that `fits`). The app
    /// is started with a gateway for it (`--push-gateway`), and a token where Apple gives none.
    func turnNotificationsOn(_ someone: Someone, fits: @escaping (String) -> Bool = { _ in true }) async throws {
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        for _ in 0..<3 where turnOn.exists {
            notNowToSavingThePassword(seconds: 0)
            turnOn.tap()
            if turnOn.waitForNonExistence(timeout: 5) { break }
        }
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"]
        let until = Date().addingTimeInterval(60)
        while Date() < until {
            if allow.exists { allow.tap() }
            let keys = try await someone.pushers().compactMap { $0["pushkey"] as? String }
            if keys.contains(where: fits) { return }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("no token for this device at the homeserver")
    }

    /// Accepts the invitation to `room` in the list, and waits for `text` in its conversation.
    func accept(_ room: String, saying text: String) {
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message(text), "the conversation of \(room)")
        XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30), "the bar over the conversation")
    }

    /// As `tap(_:until:_:)`, once `element` is there to be touched: a page that slides in
    /// brings its bar a moment after what is on it, and `tap` gives up on what is not there.
    func touch(_ element: XCUIElement, until then: XCUIElement, _ what: String, timeout: TimeInterval = 60) {
        XCTAssertTrue(element.waitForExistence(timeout: 30), "what is touched for: \(what)")
        tap(element, until: then, what, timeout: timeout)
    }

    // (Bringing something within reach further down a page is `reach`, which every test has:
    // AccountTests.swift.)

    /// Back, with the button at the start of the bar over the page.
    func back() {
        app.navigationBars.buttons.element(boundBy: 0).tap()
    }

    /// Writes `text` in the field of the question that is asked over the screen.
    func answer(_ text: String) {
        let field = app.alerts.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 30), "the field of the question")
        field.tap()
        field.typeText(text)
    }

    /// Waits until `element` is the one chosen among its kind.
    func chosen(_ element: XCUIElement, _ what: String, timeout: TimeInterval = 30) {
        let selected = expectation(for: NSPredicate(format: "isSelected == true"), evaluatedWith: element)
        XCTAssertEqual(XCTWaiter().wait(for: [selected], timeout: timeout), .completed, what)
    }

    /// Presses who sent the message that holds `text` long, at their picture (at the top of
    /// the first message of their run, at its start), until `then` shows: their menu. The
    /// message's own actions never come instead, not even for a moment: looked for every
    /// fifth of a second until `then` comes (and a moment after), a sheet or a menu of them
    /// that came and went again fails it as well as one that stays.
    func holdSender(of text: String, until then: XCUIElement, _ what: String) {
        let said = message(text)
        XCTAssertTrue(said.waitForExistence(timeout: 30), "the message \(text)")
        let wrong = element("action-reply")
        for _ in 0..<3 where !then.exists {
            notNowToSavingThePassword(seconds: 0)
            // (Their picture at the top of the first message of their run: RoomLab's touchSender.)
            said.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0)).withOffset(CGVector(dx: 16, dy: 18))
                .press(forDuration: 1.2)
            let until = Date().addingTimeInterval(8)
            var came: Date?
            while Date() < until {
                // A retry over the message sheet can activate one of its rows.
                if wrong.exists {
                    XCTFail("\(what) opened message actions when holding the sender\(came == nil ? "" : ", after their menu")")
                    return
                }
                if then.exists {
                    if came == nil { came = Date() }
                    // (Their menu, and a moment more to see that nothing comes after it.)
                    if Date().timeIntervalSince(came!) > 1 { return }
                }
                Thread.sleep(forTimeInterval: 0.2)
            }
            if came != nil {
                XCTAssertTrue(then.exists, "\(what): their menu came and went again by itself")
                return
            }
        }
        XCTAssertTrue(then.waitForExistence(timeout: 30), what)
    }

    /// Touches the picture of who sent the message that holds `text`, in the open conversation.
    func touchSender(of text: String) {
        let said = message(text)
        XCTAssertTrue(said.waitForExistence(timeout: 30), "the message \(text)")
        // Their picture stands at the top of the first message of their run, at its start, over
        // the corner of its ground (MessageView), 32 points across and 2 down.
        said.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0)).withOffset(CGVector(dx: 16, dy: 18)).tap()
    }
}
