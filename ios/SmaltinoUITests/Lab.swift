import Foundation
import XCTest

/// The lab homeserver the tests run against (scripts/ios.sh test gives its address as
/// SMALTINO_LAB; the simulator reaches it on the Mac's localhost, which leads to this desktop),
/// and what the other people in a test do there, straight through the Matrix API.
struct Lab {
    let url: String

    init() throws {
        guard let url = ProcessInfo.processInfo.environment["SMALTINO_LAB"], !url.isEmpty else {
            throw XCTSkip("no lab server: run the tests through scripts/ios.sh test")
        }
        self.url = url
    }

    /// Something short that no earlier test used, for the names of people and rooms: new
    /// for every test (`AppTest.setUp` asks for it). It was one for a whole run, and two
    /// classes that each had a Gus or an Una then met at the server ("User ID already
    /// taken"), in a run of all of them only.
    nonisolated(unsafe) static var run = fresh()

    static func fresh() -> String {
        String(UInt64(Date().timeIntervalSince1970 * 1000) % 2_000_000_000_000, radix: 36)
    }

    /// Makes an account. With `signedIn`, also signs it in and gives its access token. It has
    /// agreed to the community rules (as the app keeps that, in the account's data), so that the
    /// app shows its rooms at once, as for anyone who agreed before; with `agreed: false`, the
    /// app asks first (CommunityRules.swift). Agreeing takes a sign-in, ended at once unless
    /// `signedIn`.
    @discardableResult
    func register(_ name: String, _ password: String, signedIn: Bool = false, agreed: Bool = true) async throws -> Someone {
        let answer = try await call("POST", "/_matrix/client/v3/register", [
            "username": name, "password": password, "inhibit_login": !(signedIn || agreed),
            "auth": ["type": "m.login.dummy"],
        ])
        let userId = answer["user_id"] as! String
        let token = answer["access_token"] as? String
        if agreed, let token {
            let user = userId.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
            _ = try await call("PUT", "/_matrix/client/v3/user/\(user)/account_data/\(Lab.rulesType)", ["version": 1], token: token)
            if !signedIn { _ = try await call("POST", "/_matrix/client/v3/logout", [:], token: token) }
        }
        return Someone(lab: self, userId: userId, token: signedIn ? token : nil)
    }

    /// The account data the agreement to the community rules is kept in (the core's rules.rs).
    static let rulesType = "net.oele.smaltino.rules"

    /// Asks the server for something that is not JSON, or hands it such a thing: the bytes
    /// that came back.
    func bytes(_ method: String, _ path: String, _ body: Data? = nil, type: String? = nil, token: String? = nil) async throws -> Data {
        var request = URLRequest(url: URL(string: url + path)!)
        request.httpMethod = method
        if let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let type { request.setValue(type, forHTTPHeaderField: "Content-Type") }
        request.httpBody = body
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else {
            throw LabError(what: "\(method) \(path): \(status) \(String(decoding: data.prefix(300), as: UTF8.self))")
        }
        return data
    }

    /// Asks the server, as whoever `token` belongs to, and gives its JSON answer.
    func call(_ method: String, _ path: String, _ body: [String: Any]? = nil, token: String? = nil) async throws -> [String: Any] {
        var request = URLRequest(url: URL(string: url + path)!)
        request.httpMethod = method
        if let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let body {
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else {
            throw LabError(what: "\(method) \(path): \(status) \(String(decoding: data, as: UTF8.self))")
        }
        return (try JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
    }
}

struct LabError: Error, CustomStringConvertible {
    let what: String
    var description: String { what }
}

/// Someone else in a test, who acts through the API rather than the app.
struct Someone {
    let lab: Lab
    let userId: String
    let token: String?

    /// Joins a room this account was invited to.
    func join(_ roomId: String) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/join/\(roomId)", [:], token: token)
    }

    /// Marks the room as a direct conversation for this test account.
    func keepDirect(_ roomId: String, with userId: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(escaped(self.userId))/account_data/m.direct",
                               [userId: [roomId]], token: token)
    }

    /// The pushers the homeserver has for this account: how it wakes the account's devices.
    func pushers() async throws -> [[String: Any]] {
        let answer = try await lab.call("GET", "/_matrix/client/v3/pushers", token: token)
        return answer["pushers"] as? [[String: Any]] ?? []
    }

    /// Makes a room, without encryption (a person acting through the API has no keys),
    /// and invites `invite` to it. With `anyoneInvites`, whoever is in it may invite others.
    func createRoom(named name: String, invite: [String], topic: String? = nil, anyoneInvites: Bool = false,
                    anyoneCalls: Bool = false) async throws -> String {
        var asked: [String: Any] = ["name": name, "preset": "private_chat", "invite": invite]
        if let topic { asked["topic"] = topic }
        var levels: [String: Any] = [:]
        if anyoneInvites { levels["invite"] = 0 }
        if anyoneCalls { levels["events"] = ["org.matrix.msc3401.call.member": 0] }
        if !levels.isEmpty { asked["power_level_content_override"] = levels }
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", asked, token: token)
        return answer["room_id"] as! String
    }

    /// Who is in the room now, as the server has it.
    func joined(in roomId: String) async throws -> [String] {
        let answer = try await lab.call("GET", "/_matrix/client/v3/rooms/\(escaped(roomId))/joined_members", token: token)
        return Array((answer["joined"] as? [String: Any] ?? [:]).keys)
    }

    /// Who is invited to the room now, as the server has it.
    func invited(in roomId: String) async throws -> [String] {
        let answer = try await lab.call("GET", "/_matrix/client/v3/rooms/\(escaped(roomId))/members?membership=invite", token: token)
        return (answer["chunk"] as? [[String: Any]] ?? []).compactMap { $0["state_key"] as? String }
    }

    /// Makes a room anyone may join, listed by the server, at the address `#alias:server`.
    func createPublicRoom(named name: String, alias: String) async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "public_chat", "room_alias_name": alias, "visibility": "public",
        ], token: token)
        return answer["room_id"] as! String
    }

    /// The rooms they are invited to now. (Asked in new words each time, as `typists`.)
    func invitations() async throws -> [String] {
        let nowhere = "!\(UUID().uuidString):nowhere.invalid"
        let filter = #"{"room":{"not_rooms":["\#(nowhere)"],"timeline":{"limit":1}},"presence":{"types":[]},"account_data":{"types":[]}}"#
        let answer = try await lab.call("GET", "/_matrix/client/v3/sync?timeout=0&filter=\(escaped(filter))", token: token)
        return Array((((answer["rooms"] as? [String: Any])?["invite"] as? [String: Any]) ?? [:]).keys)
    }

    /// Sends a message, and gives its event ID.
    @discardableResult
    func send(_ text: String, to roomId: String, replyingTo eventId: String? = nil) async throws -> String {
        var content: [String: Any] = ["msgtype": "m.text", "body": text]
        if let eventId { content["m.relates_to"] = ["m.in_reply_to": ["event_id": eventId]] }
        return try await send("m.room.message", content, to: roomId)
    }

    /// Sends a message with formatting, pointing at the people `mentioning` names.
    @discardableResult
    func send(_ text: String, html: String, mentioning users: [String] = [], to roomId: String) async throws -> String {
        try await send("m.room.message", [
            "msgtype": "m.text", "body": text, "format": "org.matrix.custom.html", "formatted_body": html,
            "m.mentions": ["user_ids": users],
        ], to: roomId)
    }

    /// Sends a voice message: the sound uploaded, and a message that says it is one, how
    /// long it is and how loud it was over time.
    @discardableResult
    func sendVoice(_ sound: Data, millis: Int, loudness: [Int], to roomId: String) async throws -> String {
        let uploaded = try await lab.bytes("POST", "/_matrix/media/v3/upload?filename=voice.ogg", sound, type: "audio/ogg", token: token)
        let address = (try JSONSerialization.jsonObject(with: uploaded) as? [String: Any])?["content_uri"] as! String
        return try await send("m.room.message", [
            "msgtype": "m.audio", "body": "Voice message.ogg", "url": address,
            "info": ["mimetype": "audio/ogg", "size": sound.count, "duration": millis],
            "org.matrix.msc1767.audio": ["duration": millis, "waveform": loudness],
            "org.matrix.msc3245.voice": [String: Any](),
        ], to: roomId)
    }

    /// What is kept at an address of the server's (mxc://server/id), fetched as this account.
    func media(_ address: String) async throws -> Data {
        let parts = address.dropFirst("mxc://".count).split(separator: "/")
        return try await lab.bytes("GET", "/_matrix/client/v1/media/download/\(parts[0])/\(parts[1])", token: token)
    }

    /// Reacts to the event `eventId` with `key`.
    func react(to eventId: String, with key: String, in roomId: String) async throws {
        try await send("m.reaction", ["m.relates_to": ["rel_type": "m.annotation", "event_id": eventId, "key": key]],
                       to: roomId)
    }

    /// Deletes the event `eventId`.
    func delete(_ eventId: String, in roomId: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(escaped(roomId))/redact/\(escaped(eventId))/\(UUID().uuidString)", [:], token: token)
    }

    @discardableResult
    private func send(_ type: String, _ content: [String: Any], to roomId: String) async throws -> String {
        let transaction = UUID().uuidString
        let answer = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(escaped(roomId))/send/\(type)/\(transaction)",
                                        content, token: token)
        return answer["event_id"] as! String
    }

    /// Says in the room that they are typing, or that they stopped.
    func typing(_ on: Bool, in roomId: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(escaped(roomId))/typing/\(escaped(userId))",
                               ["typing": on, "timeout": 30000], token: token)
    }

    /// Who the server says is typing in the room now. (Asked each time in words no earlier
    /// question had, a room that is nowhere left out: Synapse answers a question it was asked
    /// in the last two minutes with what it said then.)
    func typists(in roomId: String) async throws -> [String] {
        let nowhere = "!\(UUID().uuidString):nowhere.invalid"
        let filter = #"{"room":{"rooms":["\#(roomId)"],"not_rooms":["\#(nowhere)"],"timeline":{"limit":1},"state":{"types":[]},"ephemeral":{"types":["m.typing"]}},"presence":{"types":[]},"account_data":{"types":[]}}"#
        let answer = try await lab.call("GET", "/_matrix/client/v3/sync?timeout=0&filter=\(escaped(filter))", token: token)
        let room = ((answer["rooms"] as? [String: Any])?["join"] as? [String: Any])?[roomId] as? [String: Any]
        let events = (room?["ephemeral"] as? [String: Any])?["events"] as? [[String: Any]] ?? []
        return events.filter { $0["type"] as? String == "m.typing" }
            .flatMap { ($0["content"] as? [String: Any])?["user_ids"] as? [String] ?? [] }
    }

    /// The bodies of the room's latest messages, newest first.
    func messages(in roomId: String) async throws -> [String] {
        try await events(in: roomId).compactMap { ($0["content"] as? [String: Any])?["body"] as? String }
    }

    /// The room's latest events, newest first, as the server gives them.
    func events(in roomId: String) async throws -> [[String: Any]] {
        let answer = try await lab.call("GET", "/_matrix/client/v3/rooms/\(escaped(roomId))/messages?dir=b&limit=50", token: token)
        return answer["chunk"] as? [[String: Any]] ?? []
    }

    /// The same, with `ids` among them: a busy Synapse lists what it has just taken in a little later.
    func events(in roomId: String, with ids: [String]) async throws -> [[String: Any]] {
        let until = Date.now + 30
        while true {
            let events = try await events(in: roomId)
            if Set(ids).isSubset(of: events.compactMap { $0["event_id"] as? String }) || Date.now > until {
                return events
            }
            try await Task.sleep(for: .milliseconds(300))
        }
    }

    private func escaped(_ part: String) -> String {
        part.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
    }
}
