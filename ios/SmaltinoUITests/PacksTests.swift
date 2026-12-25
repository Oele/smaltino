import Network
import XCTest

/// Answers for another service on this device, and keeps what it was asked: no test asks a
/// real one.
private final class StandIn: @unchecked Sendable {
    private let listener: NWListener
    private let lock = NSLock()
    private var answers: [String: Data] = [:]
    private var paths: [String] = []
    private var said = ""

    var address: String { "http://127.0.0.1:\(listener.port?.rawValue ?? 0)" }
    var asked: [String] { lock.withLock { paths } }
    var headers: String { lock.withLock { said } }

    init() async throws {
        let options = NWParameters.tcp
        options.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        listener = try NWListener(using: options)
        listener.newConnectionHandler = { [weak self] connection in
            connection.start(queue: .global())
            self?.read(connection, Data())
        }
        try await withCheckedThrowingContinuation { (ready: CheckedContinuation<Void, Error>) in
            listener.stateUpdateHandler = { [listener] state in
                switch state {
                case .ready: listener.stateUpdateHandler = nil; ready.resume()
                case let .failed(error): listener.stateUpdateHandler = nil; ready.resume(throwing: error)
                default: break
                }
            }
            listener.start(queue: .global())
        }
    }

    func answer(_ path: String, _ body: Data) { lock.withLock { answers[path] = body } }

    func stop() { listener.cancel() }

    private func read(_ connection: NWConnection, _ before: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65_536) { [weak self] data, _, done, error in
            guard let self, let data, error == nil else { return connection.cancel() }
            let all = before + data
            guard let head = String(data: all, encoding: .utf8), head.contains("\r\n\r\n") else {
                return done ? connection.cancel() : self.read(connection, all)
            }
            let path = String(head.split(separator: " ")[1])
            let body = self.lock.withLock { () -> Data? in
                self.paths.append(path)
                self.said += head.lowercased()
                return self.answers[path]
            }
            let status = body == nil ? "404 Not Found" : "200 OK"
            let lines = "HTTP/1.1 \(status)\r\nContent-Length: \(body?.count ?? 0)\r\nConnection: close\r\n\r\n"
            connection.send(content: Data(lines.utf8) + (body ?? Data()), completion: .contentProcessed { _ in connection.cancel() })
        }
    }
}

/// Packs of emoji and stickers that come from somewhere else than the room itself: from the
/// space it belongs to (RoomPacks.swift), and from other services (OutsidePacks.swift), for
/// which this test answers itself. As the web's packs.spec.ts and Android's PacksTest. (A
/// room's own packs, and those behind a link, are PickerTests'.)
///
/// Pictures: `packs-of-space`, `space-packs`, `emoji-server-asked`, `server-emoji`,
/// `server-emoji-for-whom`.
final class PacksTests: RoomTest {
    /// Signs in as somebody with a room of their own, and opens its picker on `tab`.
    private func openPicker(_ name: String, tab: String) async throws -> (Someone, String) {
        let lab = try Lab()
        let run = Lab.run
        let mine = try await lab.register("\(name)\(run)", "packs-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await mine.createRoom(named: room, invite: [])
        try await mine.send("the kiln is cooling", to: roomId)
        signIn(lab, "\(name)\(run)", "packs-secret-1")
        touch(app.buttons["room \(room)"], until: message("the kiln is cooling"), "the room")
        touch(element("emoji-button"), until: element(tab), "the picker")
        element(tab).tap()
        return (mine, roomId)
    }

    /// The packs of a space are offered in the room that belongs to it, saying where they come
    /// from; and seen, by who may not change them, from the space's page.
    func testThePacksOfASpaceAreOfferedInItsRooms() async throws {
        let lab = try Lab()
        let run = Lab.run
        let mine = try await lab.register("lil\(run)", "packs-secret-1", signedIn: true)
        let kit = try await lab.register("kit\(run)", "kit-secret-1", signedIn: true)
        let room = "Shelf \(run)"
        let shelf = try await kit.createRoom(named: room, invite: [mine.userId])
        let kiln = try await kit.createSpace(named: "Kiln", invite: [mine.userId], children: [shelf])
        try await kit.setState("m.space.parent", key: kiln, ["via": [kit.server], "canonical": true], in: shelf)
        let url = try await kit.uploadMedia(pngOf(.systemOrange, width: 32, height: 32), mime: "image/png")
        try await kit.setState("m.room.image_pack", key: "glazes", ["pack": ["display_name": "Glazes"], "images": ["celadon": ["url": url]]], in: kiln)
        for id in [kiln, shelf] { try await mine.join(id) }
        try await kit.send("the glazes are ready", to: shelf)

        signIn(lab, "lil\(run)", "packs-secret-1")
        touch(app.buttons["room \(room)"], until: message("the glazes are ready"), "the room")
        touch(element("emoji-button"), until: element("tab-Emoji"), "the picker")
        element("tab-Emoji").tap()
        let from = element("pack-origin")
        XCTAssertTrue(from.waitForExistence(timeout: 30), "where the pack comes from")
        XCTAssertEqual(from.label, "From the space Kiln")
        XCTAssertTrue(app.buttons[":celadon:"].waitForExistence(timeout: 30), "its emoji")
        shot("packs-of-space")
        element("tab-Stickers").tap()
        XCTAssertTrue(from.waitForExistence(timeout: 30), "the same among the stickers")
        element("pack-everywhere").tap()
        XCTAssertTrue(from.waitForNonExistence(timeout: 30), "taken along, no longer there because of the space")

        element("emoji-button").tap()
        back()
        let chip = app.buttons["space Kiln"]
        XCTAssertTrue(chip.waitForExistence(timeout: 60), "the space above the list")
        tap(chip, until: app.buttons["space-info"], "the space, chosen")
        tap(chip, until: element("space-members"), "its page")
        reach(element("space-packs"), "its packs")
        tap(element("space-packs"), until: element("packs-of-space"), "the page of its packs")
        XCTAssertTrue(app.staticTexts[":celadon:"].waitForExistence(timeout: 30), "the picture in the pack")
        XCTAssertFalse(element("pack-new").exists, "not mine to change")
        shot("space-packs")
    }

    /// The emoji of a Mastodon server: whom it asks is said first, some are chosen, and they go
    /// into a new pack of the room.
    func testEmojiOfAMastodonServerGoIntoAPackOfTheRoom() async throws {
        let server = try await StandIn()
        defer { server.stop() }
        let list: [[String: Any]] = [("wave", nil), ("flame", "Clay"), ("bowl", "Clay"), ("gone", "Clay")].map { name, group in
            ["shortcode": name, "url": "\(server.address)/\(name).png", "visible_in_picker": true, "category": group as String? ?? NSNull()]
        }
        server.answer("/api/v1/custom_emojis", try JSONSerialization.data(withJSONObject: list))
        for (name, colour) in [("wave", UIColor.systemBlue), ("flame", .systemRed), ("bowl", .systemGreen)] {
            server.answer("/\(name).png", pngOf(colour, width: 32, height: 32))
        }
        let (mine, roomId) = try await openPicker("toot", tab: "tab-Emoji")
        touch(element("add-emoji"), until: element("emoji-picture-pick"), "the question")
        reach(element("emoji-from-server"), "the way to a server's")
        touch(element("emoji-from-server"), until: element("emoji-server"), "the page for its name")
        XCTAssertFalse(element("emoji-server-ask").isEnabled, "no name yet")
        writeAtOnce(server.address, in: "emoji-server")
        let name = String(server.address.dropFirst("http://".count))
        try await eventually("whom it asks, and what they see") { self.element("emoji-server-note").label.hasPrefix("\(name) sees your network address") }
        shot("emoji-server-asked")
        XCTAssertEqual(server.asked, [], "nothing asked yet")
        element("emoji-server-ask").tap()
        let bowl = app.buttons[":bowl:"]
        XCTAssertTrue(bowl.waitForExistence(timeout: 30), "its emoji")
        XCTAssertTrue(app.staticTexts["Clay"].exists, "in its own group")
        bowl.tap()
        app.buttons[":gone:"].tap()
        XCTAssertEqual(element("outside-chosen").label, "2 chosen")
        XCTAssertTrue(bowl.isSelected)
        shot("server-emoji")
        reach(element("outside-room"), "for whom")
        element("outside-room").tap()
        reach(element("outside-name"), "the name of the pack")
        writeAtOnce("Clay things", in: "outside-name")
        reach(element("outside-owner"), "whose they are")
        shot("server-emoji-for-whom")
        element("outside-add").tap()
        let partly = element("outside-partly")
        XCTAssertTrue(partly.waitForExistence(timeout: 60), "what could not be had")
        XCTAssertEqual(partly.label, "Added 1. 1 could not be had or used.")
        element("outside-close").tap()
        XCTAssertTrue(app.buttons[":bowl:"].waitForExistence(timeout: 30), "the emoji in the picker")
        try await eventually("the pack in the room, with whom it is owed to") {
            try await mine.events(in: roomId).contains { event in
                guard event["type"] as? String == "m.room.image_pack", let content = event["content"] as? [String: Any],
                      let pack = content["pack"] as? [String: Any], let images = content["images"] as? [String: Any] else { return false }
                return pack["display_name"] as? String == "Clay things" && pack["attribution"] as? String == name && Array(images.keys) == ["bowl"]
            }
        }
        for header in ["\r\ncookie:", "\r\nauthorization:", "\r\nreferer:"] { XCTAssertFalse(server.headers.contains(header), header) }
    }
}
