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
    /// The paths whose answer waits until `open`, and the answers that do.
    private var late: Set<String> = []
    private var waiting: [@Sendable () -> Void] = []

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

    func answer(_ path: String, _ body: Data, late held: Bool = false) {
        lock.withLock {
            answers[path] = body
            if held { late.insert(path) }
        }
    }

    /// Has what waits answered, and what is asked from now on at once.
    func open() {
        let waited = lock.withLock { () -> [@Sendable () -> Void] in
            defer { waiting = [] }
            late = []
            return waiting
        }
        for answer in waited { answer() }
    }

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
            let send: @Sendable () -> Void = {
                connection.send(content: Data(lines.utf8) + (body ?? Data()), completion: .contentProcessed { _ in connection.cancel() })
            }
            let waits = self.lock.withLock { () -> Bool in
                guard self.late.contains(path) else { return false }
                self.waiting.append(send)
                return true
            }
            if !waits { send() }
        }
    }
}

/// Packs of emoji and stickers that come from somewhere else than the room itself: from the
/// space it belongs to (RoomPacks.swift), and from other services (OutsidePacks.swift), for
/// which this test answers itself. As the web's packs.spec.ts and Android's PacksTest. (A
/// room's own packs, and those behind a link, are PickerTests'.)
///
/// Pictures: `packs-of-space`, `space-packs`, `emoji-server-asked`, `server-emoji`,
/// `server-emoji-for-whom`, `signal-link`, `signal-stickers`, `pack-photos-added`.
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

    /// One's own pack, which older versions kept with the account, moves with the first change
    /// to a room of one's own, for other apps to find; it stays one's own pack here, and the
    /// room is in no list: not among the conversations, not found, not offered to forward to.
    func testOnesOwnEmojiMoveToARoomThatIsShownNowhere() async throws {
        let lab = try Lab()
        let run = Lab.run
        let mine = try await lab.register("mae\(run)", "packs-secret-1", signedIn: true)
        let (room, other) = ("Kiln \(run)", "Shed \(run)")
        let roomId = try await mine.createRoom(named: room, invite: [])
        _ = try await mine.createRoom(named: other, invite: [])
        try await mine.send("the kiln is cooling", to: roomId)
        let url = try await mine.uploadMedia(pngOf(.systemOrange, width: 32, height: 32), mime: "image/png")
        try await mine.setAccountData("im.ponies.user_emotes", ["images": ["cup": ["url": url, "body": "cup"], "wheel": ["url": url, "body": "wheel"]]])
        signIn(lab, "mae\(run)", "packs-secret-1")
        touch(app.buttons["room \(room)"], until: message("the kiln is cooling"), "the room")
        touch(element("emoji-button"), until: element("tab-Stickers"), "the picker")
        element("tab-Stickers").tap()
        let sticker = { (name: String) in self.app.buttons.matching(NSPredicate(format: "identifier == 'sticker' AND label == %@", name)).firstMatch }
        XCTAssertTrue(sticker("cup").waitForExistence(timeout: 30), "one's own, where it was")
        XCTAssertTrue(app.staticTexts["My stickers"].exists, "under the name of one's own pack")
        let before = try await mine.joinedRooms()
        XCTAssertEqual(before.count, 2, "nothing moved by looking")

        press(sticker("cup"), until: element("sticker-take-out"), "what a long press on it offers")
        element("sticker-take-out").tap()
        let asked = app.alerts.firstMatch
        XCTAssertTrue(asked.waitForExistence(timeout: 10), "asked first")
        asked.buttons["Take out"].tap()
        XCTAssertTrue(sticker("cup").waitForNonExistence(timeout: 30), "gone")
        XCTAssertTrue(sticker("wheel").exists, "the other still there")
        try await eventually("the rest in a room of one's own, and the old place empty") {
            let names = await mine.ownPacks().flatMap { (($0["images"] as? [String: Any]) ?? [:]).keys }
            let left = await mine.accountData("im.ponies.user_emotes")?["images"] as? [String: Any] ?? [:]
            return names == ["wheel"] && left.isEmpty
        }
        let after = try await mine.joinedRooms()
        XCTAssertEqual(after.count, 3)
        element("tab-Emoji").tap()
        XCTAssertTrue(app.buttons[":wheel:"].waitForExistence(timeout: 30), "among the emoji too")
        shot("own-emoji-moved")
        element("emoji-button").tap()

        // To forward to there is the other room alone.
        press(message("the kiln is cooling"), until: element("action-forward"), "sending on offered")
        element("action-forward").tap()
        XCTAssertTrue(element("forward-to \(other)").waitForExistence(timeout: 15), "the other room")
        XCTAssertFalse(element("forward-to My emoji").exists, "not the room of one's own emoji")
        element("forward-cancel").tap()
        back()
        XCTAssertTrue(app.buttons["room \(other)"].waitForExistence(timeout: 30), "the list of rooms")
        XCTAssertFalse(app.buttons["room My emoji"].exists, "not among the conversations")
        tap(app.buttons["search-open"], until: element("search"), "the search")
        write("My emoji", in: "search")
        XCTAssertTrue(showing("No conversation by that name.").waitForExistence(timeout: 30), "not found by its name")
        element("search").typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 8) + "Shed")
        XCTAssertTrue(element("chat \(other)").waitForExistence(timeout: 30), "where a room is by its own")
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
        // Into the box, and out of it again, a character at a time: the keyboard is not there for that.
        app.buttons[":celadon:"].tap()
        let box = element("composer")
        try await eventually("its name in the box") { (box.value as? String)?.hasSuffix(":celadon:") == true }
        element("erase").tap()
        try await eventually("its last character gone") { (box.value as? String)?.hasSuffix(":celadon") == true }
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

    /// The same picture in the room's pack and in its space's: in both of them, but a search
    /// finds it once.
    func testAPictureInTwoPacksIsFoundOnce() async throws {
        let lab = try Lab()
        let run = Lab.run
        let mine = try await lab.register("dua\(run)", "packs-secret-1", signedIn: true)
        let kit = try await lab.register("kot\(run)", "kit-secret-1", signedIn: true)
        let room = "Rack \(run)"
        let rack = try await kit.createRoom(named: room, invite: [mine.userId])
        let kiln = try await kit.createSpace(named: "Kiln", invite: [mine.userId], children: [rack])
        try await kit.setState("m.space.parent", key: kiln, ["via": [kit.server], "canonical": true], in: rack)
        let url = try await kit.uploadMedia(pngOf(.systemOrange, width: 32, height: 32), mime: "image/png")
        for (name, place) in [("Glazes", kiln), ("Racks", rack)] {
            try await kit.setState("m.room.image_pack", key: "pots", ["pack": ["display_name": name], "images": ["celadon": ["url": url]]], in: place)
        }
        for id in [kiln, rack] { try await mine.join(id) }
        try await kit.send("the rack is full", to: rack)

        signIn(lab, "dua\(run)", "packs-secret-1")
        touch(app.buttons["room \(room)"], until: message("the rack is full"), "the room")
        touch(element("emoji-button"), until: element("tab-Emoji"), "the picker")
        element("tab-Emoji").tap()
        let own = app.descendants(matching: .any).matching(identifier: "own-emoji")
        try await eventually("in both packs") { own.count == 2 }
        write("celadon", in: "emoji-search")
        try await eventually("found once") { own.count == 1 }
        XCTAssertEqual(own.firstMatch.label, ":celadon:")
        shot("emoji-found-once")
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
        XCTAssertEqual(element("page-title").label, "Emoji of \(name)", "whose they are, whole at the head of the page")
        bowl.tap()
        app.buttons[":gone:"].tap()
        XCTAssertEqual(element("outside-chosen").label, "2 chosen")
        XCTAssertTrue(bowl.isSelected)
        shot("server-emoji")
        reach(element("outside-room"), "for whom")
        element("outside-room").tap()
        reach(element("outside-name"), "the name of the pack")
        // (It is called as its server is, until it is given another name.)
        let called = element("outside-name")
        XCTAssertEqual(called.value as? String, name)
        called.tap()
        called.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: name.count + 2) + "Clay things")
        XCTAssertEqual(called.value as? String, "Clay things")
        called.typeText("\n")  // (Done: a drag that begins on the keyboard draws nothing up.)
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

    /// Has the account keep one emoji of its own, where older versions kept them: anything put
    /// in one's own pack would move it from there.
    private func keepOne(_ mine: Someone) async throws {
        let url = try await mine.uploadMedia(pngOf(.systemOrange, width: 32, height: 32), mime: "image/png")
        try await mine.setAccountData("im.ponies.user_emotes", ["images": ["wheel": ["url": url, "body": "wheel"]]])
    }

    /// What `server` held back comes now: an import that went on would have all it wants, and
    /// write its pack. There is none, in the room or in one's own.
    private func nothingCame(of server: StandIn, _ mine: Someone, _ roomId: String) async throws {
        server.open()
        try await Task.sleep(for: .seconds(3))
        let packs = try await mine.events(in: roomId).filter { $0["type"] as? String == "m.room.image_pack" }
        XCTAssertTrue(packs.isEmpty, "no pack in the room: \(packs)")
        let own = await mine.ownPacks()
        XCTAssertTrue(own.isEmpty, "nothing moved: \(own)")
        let kept = await mine.accountData("im.ponies.user_emotes")?["images"] as? [String: Any]
        XCTAssertEqual(kept.map { Array($0.keys) }, ["wheel"], "one's own as it was")
    }

    /// Waits until the import says that it is this far. (Pictures that wait are given up after
    /// 20 seconds: no pictures of the screen meanwhile.)
    private func isAt(_ words: String) async throws {
        let line = element("loading-inline")
        try await eventually(words, seconds: 15) { line.exists && line.label.contains(words) }
    }

    /// An import that goes on says how far it is, and the way back ends it with nothing written.
    /// (Two pictures come at once, and the others not before it was left.)
    func testAnImportThatIsLeftWritesNothing() async throws {
        let server = try await StandIn()
        defer { server.stop() }
        let names = (0..<6).map { "cup\($0)" }
        let list: [[String: Any]] = names.map { ["shortcode": $0, "url": "\(server.address)/\($0).png", "visible_in_picker": true] }
        server.answer("/api/v1/custom_emojis", try JSONSerialization.data(withJSONObject: list))
        for (at, name) in names.enumerated() {
            server.answer("/\(name).png", pngOf(.systemBlue, width: 32, height: 32), late: at >= 2)
        }
        let (mine, roomId) = try await openPicker("leave", tab: "tab-Emoji")
        try await keepOne(mine)
        touch(element("add-emoji"), until: element("emoji-picture-pick"), "the question")
        reach(element("emoji-from-server"), "the way to a server's")
        touch(element("emoji-from-server"), until: element("emoji-server"), "the page for its name")
        writeAtOnce(server.address, in: "emoji-server")
        element("emoji-server-ask").tap()
        XCTAssertTrue(app.buttons[":cup5:"].waitForExistence(timeout: 30), "its emoji")
        element("outside-all").tap()
        XCTAssertEqual(element("outside-chosen").label, "6 chosen")
        reach(element("outside-room"), "for whom")
        element("outside-room").tap()
        // (The line that says how far it is comes above this one.)
        reach(element("outside-another"), "the foot of the page")
        element("outside-add").tap()
        try await isAt("Importing emoji, 2 of 6…")
        let bar = app.navigationBars["Emoji of \(server.address.dropFirst("http://".count))"]
        bar.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(bar.waitForNonExistence(timeout: 10), "the page gone")
        XCTAssertTrue(element("emoji-from-server").waitForExistence(timeout: 10), "back where it was asked for")
        try await nothingCame(of: server, mine, roomId)
    }

    /// The same of a sticker pack of Signal's, whose sheet is swiped away.
    func testASheetThatIsSwipedAwayEndsItsImport() async throws {
        let server = try await StandIn()
        defer { server.stop() }
        let id = "0123456789abcdef0123456789abcdef"
        for (file, locked) in signalPack {
            server.answer("/stickers/\(id)/\(file)", Data(base64Encoded: locked)!, late: ["full/1", "full/2"].contains(file))
        }
        let (mine, roomId) = try await openPicker("swipe", tab: "tab-Stickers")
        try await keepOne(mine)
        touch(element("stickers-from-signal"), until: element("signal-link"), "the page for the link")
        writeAtOnce("\(server.address)/addstickers/#pack_id=\(id)&pack_key=\(String(repeating: "a1", count: 32))", in: "signal-link")
        element("signal-link-ask").tap()
        XCTAssertTrue(element("signal-title").waitForExistence(timeout: 30), "its title")
        reach(element("outside-another"), "the foot of the page")
        element("outside-add").tap()
        try await isAt("Importing stickers, 1 of 3…")
        let bar = app.navigationBars["Stickers from Signal"]
        // (On a busy Mac a swipe now and then does nothing.)
        for _ in 0..<3 where bar.exists {
            bar.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
                .press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98)),
                       withVelocity: .fast, thenHoldForDuration: 0)
            if bar.waitForNonExistence(timeout: 5) { break }
        }
        XCTAssertTrue(bar.waitForNonExistence(timeout: 5), "the sheet gone")
        try await nothingCame(of: server, mine, roomId)
    }

    /// An emoji that is no sticker is taken out of its pack by a long press among the emoji,
    /// asked first.
    func testAnEmojiIsTakenOutOfItsPack() async throws {
        let lab = try Lab()
        let run = Lab.run
        let mine = try await lab.register("take\(run)", "packs-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await mine.createRoom(named: room, invite: [])
        try await mine.send("the kiln is cooling", to: roomId)
        let url = try await mine.uploadMedia(pngOf(.systemOrange, width: 32, height: 32), mime: "image/png")
        try await mine.setState("m.room.image_pack", ["images": ["cup": ["url": url, "usage": ["emoticon"]], "wheel": ["url": url]]], in: roomId)
        signIn(lab, "take\(run)", "packs-secret-1")
        touch(app.buttons["room \(room)"], until: message("the kiln is cooling"), "the room")
        touch(element("emoji-button"), until: element("tab-Emoji"), "the picker")
        element("tab-Emoji").tap()
        let cup = app.buttons[":cup:"]
        XCTAssertTrue(cup.waitForExistence(timeout: 30), "the room's own emoji")
        press(cup, until: element("emoji-take-out"), "what a long press on it offers")
        element("emoji-take-out").tap()
        let asked = app.alerts.firstMatch
        XCTAssertTrue(asked.waitForExistence(timeout: 10), "asked first")
        shot("emoji-take-out")
        asked.buttons["Take out"].tap()
        XCTAssertTrue(cup.waitForNonExistence(timeout: 30), "gone")
        XCTAssertTrue(app.buttons[":wheel:"].exists, "the other still there")
        try await eventually("and from the room's pack") {
            let images = try await mine.state("m.room.image_pack", in: roomId)?["images"] as? [String: Any] ?? [:]
            return Array(images.keys) == ["wheel"]
        }
    }

    /// Photos of the library go into a pack smaller, whatever kind the camera made them (among
    /// those of the test's library are a JPEG of 3000 by 2000 and HEIC ones), and the pack says
    /// of each what went up.
    func testPhotosGoIntoAPackSmaller() async throws {
        let (mine, _) = try await openPicker("photos", tab: "tab-Stickers")
        let photos = app.images.matching(identifier: "PXGGridLayout-Info")
        let add = app.buttons.matching(identifier: "sticker-add").firstMatch
        tap(add, until: photos.firstMatch, "the photos of the library")
        photos.element(boundBy: 0).tap()
        photos.element(boundBy: 1).tap()
        // (iOS's picker's own button: the packs' own ways to add say "Add" too, under it.)
        let picker = app.buttons.matching(NSPredicate(format: "identifier != 'sticker-add'"))
        let done = picker["Add"].exists ? picker["Add"] : picker["Done"]
        XCTAssertTrue(done.waitForExistence(timeout: 10), "the picker's button to add what was chosen")
        done.tap()
        var images: [String: [String: Any]] = [:]
        try await eventually("both in the pack of one's own", seconds: 60) {
            images = await mine.ownPacks().first?["images"] as? [String: [String: Any]] ?? [:]
            return images.count == 2
        }
        XCTAssertTrue(app.buttons.matching(identifier: "sticker").element(boundBy: 1).waitForExistence(timeout: 30), "both stickers now")
        shot("pack-photos-added")
        for (name, image) in images {
            let info = image["info"] as? [String: Any] ?? [:]
            XCTAssertEqual(info["mimetype"] as? String, "image/jpeg", "a kind every app shows: \(name)")
            XCTAssertEqual(max(info["w"] as? Int ?? 0, info["h"] as? Int ?? 0), 512, "made smaller: \(name) \(info)")
            let there = try await mine.media(try XCTUnwrap(image["url"] as? String))
            XCTAssertEqual(info["size"] as? Int, there.count, "what went up: \(name)")
            XCTAssertEqual([UInt8](there.prefix(2)), [0xff, 0xd8], "a JPEG: \(name)")
        }
    }

    /// A sticker pack of Signal's, by its link: seen first, and then with me in every room, its
    /// author named.
    func testAStickerPackOfSignalsIsSeenAndThenTakenAlong() async throws {
        let server = try await StandIn()
        defer { server.stop() }
        let id = "0123456789abcdef0123456789abcdef"
        for (file, locked) in signalPack { server.answer("/stickers/\(id)/\(file)", Data(base64Encoded: locked)!) }
        _ = try await openPicker("signal", tab: "tab-Stickers")
        touch(element("stickers-from-signal"), until: element("signal-link"), "the page for the link")
        XCTAssertFalse(element("signal-link-ask").isEnabled, "no link yet")
        XCTAssertEqual(element("page-title").label, "Stickers from Signal", "whole at the head of the page")
        writeAtOnce("\(server.address)/addstickers/#pack_id=\(id)&pack_key=\(String(repeating: "a1", count: 32))", in: "signal-link")
        shot("signal-link")
        XCTAssertEqual(server.asked, [], "nothing asked yet")
        element("signal-link-ask").tap()
        let title = element("signal-title")
        XCTAssertTrue(title.waitForExistence(timeout: 30), "its title")
        XCTAssertEqual(title.label, "Clay cups")
        XCTAssertEqual(element("signal-author").label, "3 pictures · Ada Potter")
        XCTAssertTrue(element("signal-sticker").waitForExistence(timeout: 30), "its stickers")
        shot("signal-stickers")
        XCTAssertTrue(element("outside-mine").isSelected, "for myself, as it opens")
        element("outside-add").tap()
        // (The third opens, and is no picture.)
        let partly = element("outside-partly")
        XCTAssertTrue(partly.waitForExistence(timeout: 60), "what could not be used")
        XCTAssertEqual(partly.label, "Added 2. 1 could not be had or used.")
        element("outside-close").tap()
        let sticker = app.buttons.matching(NSPredicate(format: "identifier == 'sticker' AND label == '\u{1F431}'")).firstMatch
        XCTAssertTrue(sticker.waitForExistence(timeout: 30), "the sticker in my own pack")
        XCTAssertTrue(app.staticTexts["Ada Potter"].exists, "whom it is owed to")
        for header in ["\r\ncookie:", "\r\nauthorization:", "\r\nreferer:"] { XCTAssertFalse(server.headers.contains(header), header) }
    }
}

/// `tests/fixtures/signal`: a pack locked as Signal's are, by the script beside it.
private let signalPack = [
    "manifest.proto": "C7I/Q/evtMHLBB5zdmtKFPI0yyjgp+s8aROm1jVViz/l14fJ7mHSrin9S0eGaaZYTVWigKu+7Rp0gAacpOcmA9VlIhapo73FiZN++QZNNPEuMB"
        + "HkePyIFqbmhjmMagArDaEe4OtN2v/aouwr7ZUc2Q==",
    "full/0": "X+zrZv/IbzjZUnhsbWlseRNgEP/jGHstwAShfpo+BgLDTw1zMsjmkaI1lPWlydXxCZ5vomuK2Uu9+bUZ1I+Kq4Maj/bAhXQJyJt10eUZOhDL6u"
        + "wQODSqQ0c9cV0dikcrhD+IuRmYMbHk5bCGWO83a6yiYgPLlFasB4mLWRty3Ixgqd3kiYdT0S/mqcqVY3R+UIyAd3DpFLCbcI7dsm0DQLac8lzh"
        + "73F48Oh0DuzQJ/A=",
    "full/1": "a4ayc/80/OGda4BO/1o/V7cswq73WQR8deYFaJH56ai9p2Gabz7l1MsTRDso4pPwP+2AT5nKvw/iJAW1ksTcAaW0e5l5lqca9VuHO1ND2ll1KP"
        + "rBZbQOTTfBlvHsqN3yAdMZ+Rp7sqv5oec2Vb10e1212TnuwjN/KocfEHu+MU7xXfpRapWvuHYCCuPgVOxGPlu/bB7GoMTwMLlAPjoWiRv8FdHI"
        + "TAjHtv/YToKhBw0=",
    "full/2": "1HNeOiZeFu7gP1lxi5tdA/TuH85pXOili07zY6/QFe1O2uRUKuRxA+ndIeJE39PMOvTMJPTSX8JkzC4+Wk+h2g==",
]
