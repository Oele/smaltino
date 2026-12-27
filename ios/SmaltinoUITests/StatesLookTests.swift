import UIKit
import XCTest

/// Banners (Banner.swift, design step 7), as Android's StatesTest has them: drawn without a
/// server (StatesLab.swift, `--states-lab`), each tone on its own ground in light, dark and
/// black, one line of words beside an action 56 high and a line without one 40, the words
/// and the drawing one element with the actions apart, the way out first and the main one
/// last, filled only in the box's place; and the connection's banner changing in place.
///
/// And where they stand: over the room list, the notices (not verified: amber; notifications
/// offered: the info tone) and the connection (offline, then catching up); over and under a
/// conversation, who ask to join and the messages chosen. Each kept as a picture in light,
/// dark and black (`step7-…`).
final class StatesLookTests: RoomTest {
    /// Every screen pictured is looked over for accessibility as well (Audit.swift).
    override var audited: Bool { true }

    /// The very same two addresses at each size. Keep the pictures as well as the
    /// accessibility labels. Check the last visible glyph in each picture.
    func testMembersAddressesAtTheBoundaryOfAccessibilitySizes() async throws {
        let lab = try Lab()
        let me = "ivo\(Lab.run)"
        let host = "pim\(Lab.run)"
        let fresh = UUID().uuidString.lowercased()
        let ivo = try await lab.register(me, fresh)
        let pim = try await lab.register(host, UUID().uuidString.lowercased(), signedIn: true)
        let title = "Glazes \(Lab.run)"
        let room = try await pim.createRoom(named: title, invite: [ivo.userId])
        try await pim.send("Welcome", to: room)
        signIn(lab, me, fresh)
        accept(title, saying: "Welcome")

        let initial = app.launchArguments.filter { $0 != "--forget-everything" }
        let sizes = [
            ("usual", ""), ("xxxl", UIContentSizeCategory.extraExtraExtraLarge.rawValue),
            ("ax1", UIContentSizeCategory.accessibilityMedium.rawValue),
            ("ax5", UIContentSizeCategory.accessibilityExtraExtraExtraLarge.rawValue), ("again", ""),
        ]
        var heights: [CGFloat] = []
        for (size, category) in sizes {
            if size != "usual" {
                app.terminate()
                app.launchArguments = initial + (category.isEmpty ? [] : ["-UIPreferredContentSizeCategoryName", category])
                app.launch()
                let entry = app.buttons["room \(title)"]
                XCTAssertTrue(entry.waitForExistence(timeout: 60), "the joined room")
                reach(entry, "the way to the conversation")
                touch(entry, until: message("Welcome"), "the same conversation")
            }
            touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
            reach(element("people-row"), "the way to the people")
            touch(element("people-row"), until: element("people-search"), "the room's people")
            let creator = element("member \(host)")
            let member = element("member \(me)")
            try await eventually("both members after the full list arrived") {
                creator.exists && member.exists && !self.element("loading-inline").exists
                    && !self.element("loading-rows").exists
            }
            settle()
            let height = element("people-search").frame.height
            heights.append(height)
            note("people \(size) search height \(height)")
            let screen = app.windows.firstMatch.frame
            for (row, address, role) in [(creator, pim.userId, "Creator"), (member, ivo.userId, "You")] {
                reach(row, "the member and the complete address")
                settle()
                // A tall row can already be touched with its last line below the window.
                // Draw the list up only as far as needed, stopping the finger before lifting it.
                for attempt in 1...2 {
                    let before = row.frame
                    guard before.maxY > screen.maxY, row.isHittable,
                          row.label.contains(address), row.label.contains(role) else { break }
                    let distance = min(screen.height / 5, before.maxY - screen.maxY + 36)
                    note("draw \(size) \(role) \(attempt) from \(before) by \(distance) in \(screen)")
                    let finger = app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.78))
                    finger.press(forDuration: 0.05, thenDragTo: finger.withOffset(CGVector(dx: 0, dy: -distance)),
                                 withVelocity: .slow, thenHoldForDuration: 0.3)
                    settle()
                    still(row)
                }
                let frame = row.frame
                note("people \(size) \(role) frame \(frame)")
                XCTAssertTrue(shot("step7b-id-\(size)-\(role.lowercased())-light"))
                XCTAssertTrue(row.label.contains(address) && row.label.contains(role), "the address and role read together")
                XCTAssertTrue(row.isHittable && frame.minY >= screen.minY && frame.maxY <= screen.maxY)
                standsStill(row, at: frame, "the \(size) \(role) row stayed put for the picture")
                let header = showing(role == "Creator" ? "Admins (1)" : "Members (1)")
                XCTAssertTrue(header.exists, "the group above the \(size) \(role) row")
                XCTAssertLessThanOrEqual(header.frame.maxY, frame.minY + 0.1, "the header clear of the \(size) \(role) row")
                if category.isEmpty { XCTAssertEqual(frame.height, 72, accuracy: 1) }
            }
            if size != "again" {
                back()
                XCTAssertTrue(element("people-row").waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(app.buttons["room \(title)"].waitForExistence(timeout: 30))
            }
        }
        XCTAssertTrue(heights[0] < heights[1] && heights[1] < heights[2] && heights[2] < heights[3],
                      "the same body text grew at each step")
        XCTAssertEqual(heights[4], heights[0], accuracy: 1)
    }

    /// One person with both marks. Compare the last letters of the address and
    /// the role in the pictures as well as its accessibility label.
    func testMyLongAddressInARoomICreated() async throws {
        let lab = try Lab()
        let login = "wwwwww\(Lab.run)"
        let password = UUID().uuidString.lowercased()
        let me = try await lab.register(login, password, signedIn: true)
        XCTAssertTrue(me.userId.hasPrefix("@\(login):"))
        let user = try XCTUnwrap(me.userId.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(user)/displayname", ["displayname": "Jo"], token: me.token)
        let title = "Ink \(Lab.run)"
        let room = try await me.createRoom(named: title, invite: [])
        try await me.send("Ochre", to: room)
        signIn(lab, login, password)
        let entry = app.buttons["room \(title)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 60))
        let initial = app.launchArguments.filter { $0 != "--forget-everything" }
        let window = app.windows.firstMatch.frame
        var heights: [CGFloat] = []
        for (size, category) in [("xxxl", UIContentSizeCategory.extraExtraExtraLarge),
                                 ("ax1", UIContentSizeCategory.accessibilityMedium)] {
            app.terminate()
            app.launchArguments = initial + ["-UIPreferredContentSizeCategoryName", category.rawValue]
            app.launch()
            XCTAssertTrue(entry.waitForExistence(timeout: 60))
            reach(entry, "the same room")
            touch(entry, until: message("Ochre"), "the conversation")
            touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
            reach(element("people-row"), "the way to the people")
            let search = element("people-search")
            touch(element("people-row"), until: search, "the room's people")
            let row = app.buttons["member Jo"]
            let marks = "You · Creator"
            let person = element("person-id")
            for phase in ["before", "back"] {
                try await eventually("the creator in the full list") {
                    search.exists && row.exists && !self.element("loading-inline").exists
                        && !self.element("loading-rows").exists && !person.exists
                }
                settle()
                let frame = row.frame
                let screen = app.windows.firstMatch.frame
                let header = showing("Admins (1)")
                note("creator \(size) \(phase) screen \(screen) row \(frame) search height \(search.frame.height)")
                XCTAssertTrue(shot("step7b-creator-\(size)-\(phase)-light"))
                standsStill(row, at: frame, "the creator stayed put for the picture")
                XCTAssertEqual(screen.width, window.width, accuracy: 0.1)
                XCTAssertTrue(row.label.contains("Jo") && row.label.contains(me.userId) && row.label.contains(marks))
                XCTAssertTrue(row.isHittable && screen.contains(frame))
                XCTAssertTrue(header.exists)
                XCTAssertLessThanOrEqual(header.frame.maxY, frame.minY + 0.1)
                guard phase == "before" else { continue }
                heights.append(search.frame.height)

                // One touch towards the marks, beside the words or under them.
                let point = size == "xxxl" ? CGVector(dx: 0.79, dy: 0.5) : CGVector(dx: 0.34, dy: 0.81)
                row.coordinate(withNormalizedOffset: point).tap()
                XCTAssertTrue(person.waitForExistence(timeout: 30))
                XCTAssertEqual(person.label, me.userId)
                XCTAssertEqual(element("person-name").label, "Jo")
                let role = element("person-marks")
                XCTAssertTrue(role.waitForExistence(timeout: 30))
                XCTAssertEqual(role.label, marks)
                back()
            }
            if size == "xxxl" {
                back()
                XCTAssertTrue(element("people-row").waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(entry.waitForExistence(timeout: 30))
            }
        }
        XCTAssertGreaterThan(heights[1], heights[0], "the same body text grew from XXXL to AX1")
    }

    /// The Spanish admin mark is longer than the English one. Look for its last
    /// letter and the end of the address in the pictures, before and after a visit.
    func testMyLongAddressAsAnAdminInSpanish() async throws {
        let lab = try Lab()
        let login = "wwwwww\(Lab.run)"
        let password = UUID().uuidString.lowercased()
        let me = try await lab.register(login, password, signedIn: true)
        XCTAssertTrue(me.userId.hasPrefix("@\(login):"))
        let user = try XCTUnwrap(me.userId.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(user)/displayname", ["displayname": "Jo"], token: me.token)

        // The creator leaves so the admin is the first row even at AX5.
        let host = try await lab.register("pim\(Lab.run)", UUID().uuidString.lowercased(), signedIn: true)
        let title = "Ink \(Lab.run)"
        let room = try await host.createRoom(named: title, invite: [me.userId])
        try await me.join(room)
        try await host.promote(me.userId, in: room)
        let id = try XCTUnwrap(room.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(id)/leave", [:], token: host.token)
        try await eventually("only Jo, an admin, remains") {
            let joined = try await me.joined(in: room)
            let power = try await me.power(of: me.userId, in: room)
            return joined == [me.userId] && power == 100
        }
        try await me.send("Ochre", to: room)
        signIn(lab, login, password)
        let entry = app.buttons["room \(title)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 60))
        openSettings("language")
        let spanish = element("language-es")
        reach(spanish, "the languages")
        spanish.tap()
        XCTAssertTrue(app.navigationBars["Idioma"].waitForExistence(timeout: 10))
        XCTAssertTrue(spanish.isSelected)
        closeAccount()

        let initial = app.launchArguments.filter { $0 != "--forget-everything" }
        let window = app.windows.firstMatch.frame
        let marks = "Tú · Administrador"
        var heights: [CGFloat] = []
        for (size, category) in [("xxxl", UIContentSizeCategory.extraExtraExtraLarge),
                                 ("ax5", UIContentSizeCategory.accessibilityExtraExtraExtraLarge)] {
            app.terminate()
            app.launchArguments = initial + ["-UIPreferredContentSizeCategoryName", category.rawValue]
            app.launch()
            XCTAssertTrue(entry.waitForExistence(timeout: 60))
            reach(entry, "the same room")
            touch(entry, until: message("Ochre"), "the conversation")
            touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
            reach(element("people-row"), "the way to the people")
            let search = element("people-search")
            touch(element("people-row"), until: search, "the room's people")
            let row = app.buttons["member Jo"]
            let header = showing("Administradores (1)")
            let person = element("person-id")
            var before: String?
            for phase in ["before", "back"] {
                try await eventually("the admin in the full list in Spanish") {
                    search.exists && header.exists && row.exists && !person.exists
                        && !self.element("loading-inline").exists && !self.element("loading-rows").exists
                }
                settle()
                let frame = row.frame
                let screen = app.windows.firstMatch.frame
                let label = row.label
                note("admin es \(size) \(phase) screen \(screen) row \(frame) header \(header.frame) search \(search.frame)")
                XCTAssertTrue(shot("step7b-admin-es-\(size)-\(phase)-light"))
                standsStill(row, at: frame, "the admin stayed put for the picture")
                XCTAssertEqual(screen.width, window.width, accuracy: 0.1)
                XCTAssertTrue(row.isHittable && screen.contains(frame))
                XCTAssertLessThanOrEqual(header.frame.maxY, frame.minY + 0.1)
                XCTAssertTrue(label.contains("Jo") && label.contains(me.userId) && label.contains(marks))
                if let before {
                    XCTAssertEqual(label, before)
                    continue
                }
                before = label
                heights.append(search.frame.height)

                let point = size == "xxxl" ? CGVector(dx: 0.79, dy: 0.5) : CGVector(dx: 0.34, dy: 0.81)
                row.coordinate(withNormalizedOffset: point).tap()
                XCTAssertTrue(person.waitForExistence(timeout: 30))
                XCTAssertEqual(person.label, me.userId)
                XCTAssertEqual(element("person-name").label, "Jo")
                let role = element("person-marks")
                XCTAssertTrue(role.waitForExistence(timeout: 30))
                XCTAssertEqual(role.label, marks)
                back()
            }
            if size == "xxxl" {
                back()
                XCTAssertTrue(element("people-row").waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(entry.waitForExistence(timeout: 30))
            }
        }
        XCTAssertGreaterThan(heights[1], heights[0], "the same body text grew from XXXL to AX5")
    }

    /// Two marks on someone else. Inspect the end of both the address and
    /// “Administrador · Invitación enviada” beside it at XXXL and below it at AX1.
    func testAnInvitedAdminInSpanish() async throws {
        let lab = try Lab()
        let login = "paz\(Lab.run)"
        let password = UUID().uuidString.lowercased()
        let owner = try await lab.register(login, password, signedIn: true)
        let filter = "nube"
        let guest = "\(filter)wwww\(Lab.run)"
        let invited = try await lab.register(guest, UUID().uuidString.lowercased(), signedIn: true)
        XCTAssertTrue(invited.userId.hasPrefix("@\(guest):"))
        let user = try XCTUnwrap(invited.userId.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(user)/displayname", ["displayname": "Sol"], token: invited.token)
        let title = "Azul \(Lab.run)"
        let room = try await owner.createRoom(named: title, invite: [invited.userId])
        try await owner.promote(invited.userId, in: room)
        func stillInvited() async throws {
            try await eventually("one creator and one invited admin") {
                let joined = try await owner.joined(in: room)
                let pending = try await owner.invited(in: room)
                let power = try await owner.power(of: invited.userId, in: room)
                return joined == [owner.userId] && pending == [invited.userId] && power == 100
            }
        }
        try await stillInvited()
        // The name on the invitation, or the local part if the server omitted it.
        let invitation = try await owner.state("m.room.member", key: invited.userId, in: room)
        XCTAssertEqual(invitation?["membership"] as? String, "invite")
        let name = invitation?["displayname"] as? String ?? guest
        XCTAssertTrue(name == "Sol" || name == guest)
        try await owner.send("Cobalto", to: room)
        signIn(lab, login, password)
        let entry = app.buttons["room \(title)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 60))

        // Sign in at the defaults. Each new test starts with --forget-everything.
        openSettings("language")
        let spanish = element("language-es")
        reach(spanish, "the languages")
        XCTAssertTrue(element("language-device").isSelected)
        spanish.tap()
        XCTAssertTrue(app.navigationBars["Idioma"].waitForExistence(timeout: 10))
        XCTAssertTrue(spanish.isSelected)
        openSettings("appearance")
        let menu = element("font-interface")
        reach(menu, "the interface typeface")
        // Read the choice in one query. Asking for .label on a missing
        // element would fail the test before the next poll.
        func chosen(_ face: String) -> XCUIElement {
            app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier == 'font-interface-chosen' AND label == %@", face))
                .firstMatch
        }
        XCTAssertTrue(chosen("Roboto").waitForExistence(timeout: 10), "the interface starts in Roboto")
        try await chooseInterface("Roboto Mono", menu: menu, chosen: chosen)
        closeAccount()
        XCTAssertTrue(app.navigationBars["Salas"].waitForExistence(timeout: 30))

        let initial = app.launchArguments.filter { $0 != "--forget-everything" }
        let window = app.windows.firstMatch.frame
        let marks = "Administrador · Invitación enviada"
        var heights: [CGFloat] = []
        for (size, category) in [("xxxl", UIContentSizeCategory.extraExtraExtraLarge),
                                 ("ax1", UIContentSizeCategory.accessibilityMedium)] {
            app.terminate()
            app.launchArguments = initial + ["-UIPreferredContentSizeCategoryName", category.rawValue]
            app.launch()
            XCTAssertTrue(entry.waitForExistence(timeout: 60))
            reach(entry, "the same room")
            touch(entry, until: message("Cobalto"), "the conversation")
            touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
            reach(element("people-row"), "the way to the people")
            let search = element("people-search")
            touch(element("people-row"), until: search, "the room's people")
            let clear = element("people-search-clear")
            let creator = app.buttons["member \(login)"]
            let row = app.buttons["member \(name)"]
            let rows = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'member '"))
            let header = showing("Invitación enviada (1)")
            let person = element("person-id")
            var first: CGRect?
            var filteredAt: CGRect?
            for phase in ["initial", "filtered", "returned"] {
                let filtered = phase != "initial"
                try await eventually("the invitation, with the creator only before filtering") {
                    search.exists && header.exists && row.exists && !person.exists
                        && !self.element("loading-inline").exists && !self.element("loading-rows").exists
                        && rows.count == (filtered ? 1 : 2) && clear.exists == filtered && creator.exists != filtered
                }
                settle()
                XCTAssertFalse(app.keyboards.firstMatch.exists)
                let screen = app.windows.firstMatch.frame
                let field = search.frame
                let heading = header.frame
                let frame = row.frame
                let label = row.label
                note("invite es mono \(size) \(phase) screen \(screen) search \(field) header \(heading) row \(frame)")
                XCTAssertTrue(shot("step7b-invite-es-\(size)-\(phase)-light"))
                standsStill(search, at: field, "search through capture")
                standsStill(header, at: heading, "invitation heading through capture")
                standsStill(row, at: frame, "invited admin through capture")
                XCTAssertEqual(screen.width, window.width, accuracy: 0.1)
                XCTAssertEqual(frame.width, screen.width, accuracy: 0.1)
                XCTAssertTrue(search.isHittable && screen.contains(field) && !field.isEmpty)
                XCTAssertTrue(!heading.isEmpty && screen.contains(heading) && field.maxY <= heading.minY + 0.1)
                XCTAssertTrue(!frame.isEmpty && screen.contains(frame) && row.isHittable)
                XCTAssertLessThanOrEqual(heading.maxY, frame.minY + 0.1)
                XCTAssertTrue(label.contains(invited.userId) && label.contains(marks))
                XCTAssertTrue(label.replacingOccurrences(of: invited.userId, with: "").contains(name))
                XCTAssertFalse(label.contains(owner.userId) || label.contains("Tú ·"))
                if let first {
                    XCTAssertEqual(frame.height, first.height, accuracy: 0.1)
                } else {
                    first = frame
                    heights.append(field.height)
                }
                if phase == "initial" {
                    // The search's hint, cut short in the field at XXXL in this typeface (a field
                    // of one line), whole to VoiceOver: as the field's name, or as its hint.
                    let hint = "Buscar a alguien en esta sala"
                    XCTAssertTrue(search.label == hint || search.placeholderValue == hint,
                                  "\(size): the search's hint whole to VoiceOver: \(search.label), \(search.placeholderValue ?? "-")")
                    XCTAssertTrue(creator.label.contains(owner.userId) && !creator.label.contains(marks))
                    XCTAssertLessThanOrEqual(creator.frame.maxY, heading.minY + 0.1)
                    write(filter, in: "people-search")
                    settle()
                    if search.value(forKey: "hasKeyboardFocus") as? Bool == true { search.typeText("\n") }
                    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 10))
                } else if phase == "filtered" {
                    filteredAt = frame
                    let point = size == "xxxl" ? CGVector(dx: 0.79, dy: 0.5) : CGVector(dx: 0.34, dy: 0.81)
                    row.coordinate(withNormalizedOffset: point).tap()
                    XCTAssertTrue(person.waitForExistence(timeout: 30))
                    XCTAssertEqual(person.label, invited.userId)
                    XCTAssertEqual(element("person-name").label, name)
                    let role = element("person-marks")
                    XCTAssertTrue(role.waitForExistence(timeout: 30))
                    XCTAssertEqual(role.label, marks)
                    back()
                } else {
                    standsStill(row, at: try XCTUnwrap(filteredAt), "same invitation after the visit")
                }
            }
            // Leave the returned invitation on screen at AX1 for the final sizing audit.
            if size == "xxxl" {
                back()
                XCTAssertTrue(element("people-row").waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(entry.waitForExistence(timeout: 30))
            }
        }
        XCTAssertGreaterThan(heights[1], heights[0], "the same body text grew from XXXL to AX1")
        try await stillInvited()
    }

    /// Chooses `face` for the interface in the settings, which are open at the choice (`menu`),
    /// until the choice says it (`chosen` finds that). The typeface comes to every word of the
    /// page at once, which lays the settings out again, taller: the choice moves down, out of
    /// sight on a small screen or at a large size, and a list holds no row out of sight, so
    /// its words are not to be found there. Under load that comes seconds after the touch,
    /// after a look that still found the row: then the words were waited for where they no
    /// longer were (30 s, in a whole suite on 2026-12-19). So: the list of typefaces gone
    /// first, then the choice brought into sight again, as often as it moves, before its words
    /// are looked for; and chosen again where the touch on the typeface was lost (the list
    /// still opening, under load).
    private func chooseInterface(_ face: String, menu: XCUIElement, chosen: (String) -> XCUIElement) async throws {
        let item = app.buttons[face]
        for attempt in 1...3 {
            tap(menu, until: item, "the typefaces (\(attempt))")
            item.tap()
            _ = item.waitForNonExistence(timeout: 10)
            let until = Date().addingTimeInterval(20)
            while Date() < until {
                if !(menu.exists && menu.isHittable) { reach(menu, "the interface typeface after the change") }
                if chosen(face).waitForExistence(timeout: 2) { return }
            }
            note("\(face) not chosen after attempt \(attempt): the choice \(menu.exists ? "at \(menu.frame), hittable \(menu.isHittable)" : "not found"), it says \(element("font-interface-chosen").exists ? element("font-interface-chosen").label : "-")")
        }
        XCTFail("not chosen in three attempts: \(face) for the interface")
    }

    /// The app's words stay English. Check that the page really turned around,
    /// with a Hebrew name, a long address and both marks in the same row.
    func testMyLongAddressInARightToLeftPeopleList() async throws {
        let lab = try Lab()
        let login = "wwwwww\(Lab.run)"
        let password = UUID().uuidString.lowercased()
        let me = try await lab.register(login, password, signedIn: true)
        XCTAssertTrue(me.userId.hasPrefix("@\(login):"))
        let user = try XCTUnwrap(me.userId.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
        let name = "בו"
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(user)/displayname", ["displayname": name], token: me.token)
        let title = "Ink \(Lab.run)"
        let room = try await me.createRoom(named: title, invite: [])
        try await me.send("Ochre", to: room)
        signIn(lab, login, password)
        let entry = app.buttons["room \(title)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 60))
        let initial = app.launchArguments.filter { $0 != "--forget-everything" }
        let window = app.windows.firstMatch.frame
        var heights: [CGFloat] = []
        for (size, category) in [("xxxl", UIContentSizeCategory.extraExtraExtraLarge),
                                 ("ax5", UIContentSizeCategory.accessibilityExtraExtraExtraLarge)] {
            app.terminate()
            app.launchArguments = initial + [
                "-AppleTextDirection", "YES", "-NSForceRightToLeftWritingDirection", "YES",
                "-UIPreferredContentSizeCategoryName", category.rawValue,
            ]
            app.launch()
            XCTAssertTrue(entry.waitForExistence(timeout: 60))
            reach(entry, "the same room")
            touch(entry, until: message("Ochre"), "the conversation")
            touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
            reach(element("people-row"), "the way to the people")
            let search = element("people-search")
            touch(element("people-row"), until: search, "the room's people")
            let row = app.buttons["member \(name)"]
            let marks = "You · Creator"
            let person = element("person-id")
            for phase in ["before", "back"] {
                try await eventually("the creator with the Hebrew name in the full list") {
                    search.exists && row.exists && !self.element("loading-inline").exists
                        && !self.element("loading-rows").exists && !person.exists
                }
                settle()
                let wayBack = app.navigationBars.buttons.element(boundBy: 0)
                let frame = row.frame
                let screen = app.windows.firstMatch.frame
                let header = showing("Admins (1)")
                note("mirrored \(size) \(phase) screen \(screen) row \(frame) back \(wayBack.frame) search \(search.frame)")
                XCTAssertTrue(shot("step7b-rtl-\(size)-\(phase)-light"))
                standsStill(row, at: frame, "the mirrored creator frame held steady")
                XCTAssertEqual(screen.width, window.width, accuracy: 0.1)
                XCTAssertTrue(row.label.contains(name) && row.label.contains(me.userId) && row.label.contains(marks))
                XCTAssertTrue(wayBack.isHittable && wayBack.frame.minX > screen.midX
                              && search.isHittable && search.frame.midX < screen.midX,
                              "the back button on the right and the search text to the left")
                XCTAssertTrue(row.isHittable && screen.contains(frame))
                XCTAssertTrue(header.exists)
                XCTAssertLessThanOrEqual(header.frame.maxY, frame.minY + 0.1)
                guard phase == "before" else { continue }
                heights.append(search.frame.height)

                // Towards the marks, on the left at XXXL and below the words at AX5.
                let point = size == "xxxl" ? CGVector(dx: 0.21, dy: 0.5) : CGVector(dx: 0.66, dy: 0.81)
                row.coordinate(withNormalizedOffset: point).tap()
                XCTAssertTrue(person.waitForExistence(timeout: 30))
                XCTAssertEqual(person.label, me.userId)
                XCTAssertEqual(element("person-name").label, name)
                let role = element("person-marks")
                XCTAssertTrue(role.waitForExistence(timeout: 30))
                XCTAssertEqual(role.label, marks)
                back()
            }
            if size == "xxxl" {
                back()
                XCTAssertTrue(element("people-row").waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(entry.waitForExistence(timeout: 30))
            }
        }
        XCTAssertGreaterThan(heights[1], heights[0], "the same body text grew from XXXL to AX5")
    }

    /// A long name in the People list is whole, on as many lines as it takes, as the address
    /// under it is: at XXXL it was cut to one line beside the marks (the creator's too). Left to
    /// right and right to left, at XXXL, and on an iPhone SE where the list is run through
    /// (SMALTINO_IOS_DEVICE="iPhone SE (3rd generation)"). Measured by two people with no
    /// marks whose addresses are of the same letters: the one with the long name higher than
    /// the one with a short name, by half a line or more. The list scrolled to its last row, which is
    /// whole within the screen; VoiceOver hears each name, address and marks whole
    /// (`step7b-longname-<direction>-…`).
    func testALongNameInThePeopleListIsWholeEitherWay() async throws {
        let lab = try Lab()
        let run = Lab.run
        let password = UUID().uuidString.lowercased()
        let me = try await lab.register("wwwwww\(run)", password, signedIn: true)
        let creator = "Wilhelmina Johanna van Rijnsburg-Oosterhout"
        let long = "Zebedeus Bartholomeus van der Westhuizen-Oudshoorn"
        // (Of the same letters, so their addresses take the same room: the names alone differ.)
        let longOne = try await lab.register("memab\(run)", UUID().uuidString.lowercased(), signedIn: true)
        let shortOne = try await lab.register("memba\(run)", UUID().uuidString.lowercased(), signedIn: true)
        var others = [longOne, shortOne]
        for n in 1...4 { others.append(try await lab.register("fill\(n)x\(run)", UUID().uuidString.lowercased(), signedIn: true)) }
        // (Their names their own, before they join: the lab's asaroton gives a member event of
        // one's own the name of one's profile, whatever name it was sent with.)
        for (someone, named) in [(me, creator), (longOne, long), (shortOne, "Bo")] {
            let user = try XCTUnwrap(someone.userId.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
            _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(user)/displayname",
                                   ["displayname": named], token: someone.token)
        }
        let title = "Kiln rota \(run)"
        let room = try await me.createRoom(named: title, invite: others.map(\.userId))
        for other in others { try await other.join(room) }
        try await eventually("all seven joined, named") {
            let joined = try await me.joined(in: room)
            let named = try await me.state("m.room.member", key: longOne.userId, in: room)?["displayname"] as? String
            return joined.count == 7 && named == long
        }
        try await me.send("Ochre", to: room)
        signIn(lab, "wwwwww\(run)", password)
        let entry = app.buttons["room \(title)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 60))
        let initial = app.launchArguments.filter { $0 != "--forget-everything" }
        for (direction, mirrored) in [("ltr", false), ("rtl", true)] {
            app.terminate()
            app.launchArguments = initial + (mirrored ? ["-AppleTextDirection", "YES", "-NSForceRightToLeftWritingDirection", "YES"] : [])
                + ["-UIPreferredContentSizeCategoryName", UIContentSizeCategory.extraExtraExtraLarge.rawValue]
            app.launch()
            XCTAssertTrue(entry.waitForExistence(timeout: 60))
            reach(entry, "\(direction): the room")
            touch(entry, until: message("Ochre"), "\(direction): the conversation")
            touch(app.buttons["room-title"], until: element("people-row"), "\(direction): the room's info")
            reach(element("people-row"), "\(direction): the way to the people")
            touch(element("people-row"), until: element("people-search"), "\(direction): the room's people")
            let mine = app.buttons["member \(creator)"]
            try await eventually("\(direction): the full list") {
                mine.exists && !self.element("loading-inline").exists && !self.element("loading-rows").exists
            }
            settle()
            let window = app.windows.firstMatch.frame
            XCTAssertTrue(shot("step7b-longname-\(direction)-top-light"))
            XCTAssertTrue(mine.label.contains(creator) && mine.label.contains(me.userId) && mine.label.contains("You · Creator"),
                          "\(direction): the creator heard whole: \(mine.label)")
            // Down the list, each of the two in sight, whole: the long name a line or more higher.
            var heights: [String: CGFloat] = [:]
            for (name, someone) in [("Bo", shortOne), (long, longOne)] {
                let row = app.buttons["member \(name)"]
                // (Further down, or back up where the list's order put it before the other.)
                for _ in 0..<12 where !(row.exists && row.isHittable && window.contains(row.frame)) {
                    if row.exists && row.frame.minY < window.midY {
                        app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.4))
                            .press(forDuration: 0.05, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.65)))
                    } else {
                        app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.65))
                            .press(forDuration: 0.05, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.4)))
                    }
                    settle()
                }
                settle()
                let frame = row.frame
                note("long names \(direction): \(name) at \(frame) in \(window)")
                XCTAssertTrue(row.isHittable && window.contains(frame), "\(direction): \(name), whole within the screen")
                XCTAssertTrue(row.label.contains(name) && row.label.contains(someone.userId), "\(direction): \(name) heard whole: \(row.label)")
                heights[name] = frame.height
            }
            XCTAssertTrue(shot("step7b-longname-\(direction)-end-light"))
            let line = UIFont.preferredFont(forTextStyle: .body, compatibleWith: UITraitCollection(preferredContentSizeCategory: .extraExtraExtraLarge)).lineHeight
            // (Half a line or more: the row's least height takes up some of the line the name
            // has more. Cut to one line, the two were as high, 72 points each.)
            XCTAssertGreaterThanOrEqual(heights[long] ?? 0, (heights["Bo"] ?? .infinity) + line * 0.5,
                                        "\(direction): the long name on more lines than the short one: \(heights), a line \(line)")
            back()
            XCTAssertTrue(element("people-row").waitForExistence(timeout: 30))
            back()
            XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30))
            back()
            XCTAssertTrue(entry.waitForExistence(timeout: 30))
        }
    }

    /// A joined person with no marks, alongside a creator with two. Check the visible
    /// address endings in the pictures too. A label can outlive a clipped last line.
    func testAnUnmarkedMembersLongAddressBeforeAndAfterFiltering() async throws {
        let lab = try Lab()
        let login = "potwww\(Lab.run)"
        let password = UUID().uuidString.lowercased()
        let owner = try await lab.register(login, password, signedIn: true)
        let filter = "plain"
        let otherLogin = "\(filter)wwwwwwww\(Lab.run)"
        let other = try await lab.register(otherLogin, UUID().uuidString.lowercased(), signedIn: true)
        XCTAssertTrue(owner.userId.hasPrefix("@\(login):") && other.userId.hasPrefix("@\(otherLogin):"))
        for (one, name) in [(owner, "Jo"), (other, "Liv")] {
            let user = try XCTUnwrap(one.userId.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
            _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(user)/displayname", ["displayname": name], token: one.token)
        }

        let title = "Slip \(Lab.run)"
        let room = try await owner.createRoom(named: title, invite: [other.userId])
        try await other.join(room)
        try await eventually("both joined and no invitation left") {
            let joined = try await owner.joined(in: room)
            let invited = try await owner.invited(in: room)
            let standing = try await owner.membership(of: other.userId, in: room)
            return joined.count == 2 && Set(joined) == Set([owner.userId, other.userId])
                && invited.isEmpty && standing.0 == "join"
        }
        // A missing state response is not evidence that the member has zero power.
        let state = try await owner.state("m.room.power_levels", in: room)
        let levels = try XCTUnwrap(state)
        let users = levels["users"] as? [String: Any]
        XCTAssertTrue(levels["users"] == nil || users != nil)
        let power: Any = users?[other.userId] ?? levels["users_default"] ?? 0
        XCTAssertTrue(power as? Int == 0, "ordinary member power")
        try await owner.send("Clay slip", to: room)
        signIn(lab, login, password)
        let entry = app.buttons["room \(title)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 60))
        let initial = app.launchArguments.filter { $0 != "--forget-everything" }
        let window = app.windows.firstMatch.frame
        var heights: [CGFloat] = []
        var shortAtXXXL: [String] = []
        for (size, category) in [("xxxl", UIContentSizeCategory.extraExtraExtraLarge),
                                 ("ax1", UIContentSizeCategory.accessibilityMedium)] {
            app.terminate()
            app.launchArguments = initial + ["-UIPreferredContentSizeCategoryName", category.rawValue]
            app.launch()
            XCTAssertTrue(entry.waitForExistence(timeout: 60))
            reach(entry, "the same room")
            touch(entry, until: message("Clay slip"), "the conversation")
            touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
            reach(element("people-row"), "the way to the people")
            let search = element("people-search")
            touch(element("people-row"), until: search, "the room's people")
            let clear = element("people-search-clear")
            let creator = app.buttons["member Jo"]
            let ordinary = app.buttons["member Liv"]
            let rows = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'member '"))
            let admins = showing("Admins (1)")
            let members = showing("Members (1)")
            let person = element("person-id")
            var firstMember: CGRect?
            var firstCreator: CGRect?
            for phase in ["initial", "filtered", "returned", "cleared"] {
                let filtered = phase == "filtered" || phase == "returned"
                try await eventually("only the expected members after the full list arrived") {
                    search.exists && ordinary.exists && members.exists && !person.exists
                        && !self.element("loading-inline").exists && !self.element("loading-rows").exists
                        && rows.count == (filtered ? 1 : 2) && clear.exists == filtered
                        && creator.exists != filtered && admins.exists != filtered
                }
                settle()
                let screen = app.windows.firstMatch.frame
                let field = search.frame
                let heading = members.frame
                let frame = ordinary.frame
                let group: CGRect? = filtered ? nil : admins.frame
                let top: CGRect? = filtered ? nil : creator.frame
                let adminHeading = group.map { "\($0)" } ?? "absent"
                let ownerRow = top.map { "\($0)" } ?? "absent"
                note("plain \(size) \(phase) screen \(screen) search \(field) admins \(adminHeading) creator \(ownerRow) members \(heading) ordinary \(frame)")
                XCTAssertTrue(shot("step7b-plain-\(size)-\(phase)-light"))
                standsStill(search, at: field, "search through capture")
                standsStill(members, at: heading, "members heading through capture")
                standsStill(ordinary, at: frame, "ordinary member through capture")
                XCTAssertEqual(screen.width, window.width, accuracy: 0.1)
                XCTAssertEqual(frame.width, screen.width, accuracy: 0.1)
                XCTAssertTrue(app.navigationBars.buttons.element(boundBy: 0).frame.midX < screen.midX)
                XCTAssertTrue(search.isHittable && screen.contains(field) && !field.isEmpty)
                XCTAssertTrue(!heading.isEmpty && screen.contains(heading) && field.maxY <= heading.minY + 0.1)
                XCTAssertTrue(!frame.isEmpty && screen.contains(frame) && ordinary.isHittable)
                XCTAssertLessThanOrEqual(heading.maxY, frame.minY + 0.1)
                // At XXXL this address needs a second line on the 402-point phone. It may fit on a wider one.
                // With a second line the words extend past ListRow's usual two-line minimum.
                if size == "xxxl" && window.width <= 402 {
                    let minimum: CGFloat = 72  // RowDensity.twoLine
                    let bottomInset: CGFloat = 8  // Space.s
                    if frame.height - bottomInset <= minimum { shortAtXXXL.append(phase) }
                }
                let label = ordinary.label
                XCTAssertTrue(label.contains("Liv") && label.contains(other.userId))
                let marks = ["You", "Creator", "Admin", "Moderator", "Invited", "Verified"]
                XCTAssertFalse(marks.contains { label.contains($0) }, "no marks on the ordinary member")
                if let group, let top {
                    standsStill(admins, at: group, "admins heading through capture")
                    standsStill(creator, at: top, "creator through capture")
                    XCTAssertTrue(!group.isEmpty && screen.contains(group) && field.maxY <= group.minY + 0.1)
                    XCTAssertTrue(creator.isHittable && screen.contains(top) && group.maxY <= top.minY + 0.1)
                    XCTAssertLessThanOrEqual(top.maxY, heading.minY + 0.1)
                    let marked = creator.label
                    XCTAssertTrue(marked.contains("Jo") && marked.contains(owner.userId) && marked.contains("You · Creator"))
                    if let firstCreator { standsStill(creator, at: firstCreator, "creator restored after clearing") }
                    firstCreator = top
                } else {
                    XCTAssertTrue(search.value as? String == filter)
                }
                if let firstMember {
                    XCTAssertEqual(frame.height, firstMember.height, accuracy: 0.1)
                    if !filtered { standsStill(ordinary, at: firstMember, "ordinary member restored after clearing") }
                } else {
                    firstMember = frame
                    heights.append(field.height)
                }
                if phase == "initial" {
                    write(filter, in: "people-search")
                } else if phase == "filtered" {
                    ordinary.tap()
                    XCTAssertTrue(person.waitForExistence(timeout: 30))
                    settle()
                    XCTAssertTrue(person.label == other.userId && element("person-name").label == "Liv")
                    XCTAssertFalse(element("person-marks").exists || element("person-standing").exists)
                    back()
                } else if phase == "returned" {
                    clear.tap()
                }
                // Clearing puts the keyboard back. Compare the rows without it in the way.
                if phase == "initial" || phase == "returned" {
                    settle()
                    if search.value(forKey: "hasKeyboardFocus") as? Bool == true { search.typeText("\n") }
                    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 10))
                }
            }
            if size == "xxxl" {
                back()
                XCTAssertTrue(element("people-row").waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30))
                back()
                XCTAssertTrue(entry.waitForExistence(timeout: 30))
            }
        }
        XCTAssertGreaterThan(heights[1], heights[0], "the same search field grew from XXXL to AX1")
        // Keep the entire sequence of pictures even if the first row was too short.
        XCTAssertTrue(shortAtXXXL.isEmpty, "no room for a second address line at XXXL in \(shortAtXXXL)")
    }

    /// Whether the banners' looks are asserted as well as noted (false only to take pictures
    /// of the look before them, on the code before it).
    private static let checked = true

    /// The proxy's rules this test made, to be taken away again: these only, as other tests
    /// beside it have rules of their own at the same proxy. And the app's access token, once
    /// known, which each rule is then about: other tests' requests pass by it.
    private let made = MadeRules()
    private var token: String?

    /// What a look found: asserted where the looks are checked, noted either way.
    private func holds(_ holds: Bool, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        if !holds { note("not so: \(what)") }
        if Self.checked { XCTAssertTrue(holds, what, file: file, line: line) }
    }

    /// The tones' grounds (the theme's roles; Theme.swift): info, warning, error.
    private static let grounds: [(look: String, info: Colour, warning: Colour, error: Colour)] = [
        ("light", Colour(red: 0xE8, green: 0xE8, blue: 0xE8), Colour(red: 0xFF, green: 0xDD, blue: 0xB1), Colour(red: 0xFF, green: 0xDA, blue: 0xD6)),
        ("dark", Colour(red: 0x2A, green: 0x2A, blue: 0x2A), Colour(red: 0x61, green: 0x40, blue: 0x00), Colour(red: 0x93, green: 0x00, blue: 0x0A)),
        // (Black keeps the dark tones; the info tone on its own raised surface.)
        ("black", Colour(red: 0x1A, green: 0x1A, blue: 0x1A), Colour(red: 0x61, green: 0x40, blue: 0x00), Colour(red: 0x93, green: 0x00, blue: 0x0A)),
    ]

    func testBannersAreOneBandInThreeTones() async throws {
        let base = app.launchArguments
        for (look, info, warning, error) in Self.grounds {
            app.launchArguments = base + ["--states-lab", "-brightness", look]
            app.launch()
            let card = element("lab-card-warning")
            XCTAssertTrue(card.waitForExistence(timeout: 30), "the banners, drawn")
            settle()
            shot("step7-lab-\(look)")
            // Each tone on its own ground, the theme's role.
            tone(card, warning, "\(look): not verified, a card in amber")
            tone(element("lab-card-info"), info, "\(look): notifications offered, a card in the info tone")
            tone(element("catching-up"), info, "\(look): catching up, in the info tone")
            tone(element("lab-offline"), warning, "\(look): offline, in amber")
            tone(element("lab-failed"), error, "\(look): the sync failed, in the error tone")
            tone(element("lab-two-line"), error, "\(look): an identity changed since it was verified, in the error tone")
            tone(element("lab-foot"), info, "\(look): messages chosen, in the info tone")
            guard look == "light" else { continue }

            // One line of words beside an action: 56 high; without one, as high as the
            // drawing and the words are, with 8 above and under: 40.
            row(element("lab-one-line"), high: 56, "one line beside an action")
            row(element("lab-offline"), high: 40, "one line without an action")
            row(element("catching-up"), high: 40, "catching up, with its spinner")
            // The words and the drawing one element, the action apart.
            let oneLine = element("lab-one-line")
            XCTAssertEqual(element("lab-one-line-words").label, "1 person asks to join", "its words, as one")
            // (XCTest also sees what is inside an element that VoiceOver hears as one, as
            // automation elements: the drawing and the words in it are not counted here.)
            XCTAssertEqual(oneLine.buttons.count, 1, "its action, apart")
            XCTAssertTrue(element("lab-one-line-words").frame.maxX <= app.buttons["lab-view"].frame.minX,
                          "the words, then the action")
            XCTAssertEqual(element("lab-two-line-words").label,
                           "Jan's identity has changed since you verified them. Their messages carry a warning until you withdraw the verification or verify them again.",
                           "its title and words, as one")
            // Actions: words in the tone's ink, the way out first, the main one last at the
            // end, 16 in; under the words where those do not fit beside them; filled only in
            // the box's place.
            let infoCard = element("lab-card-info")
            answers(app.buttons["lab-not-now"], then: app.buttons["lab-turn-on"], endsAt: infoCard.frame.maxX - 16, "a notice's actions")
            holds(ownGround(app.buttons["lab-turn-on"]) == nil, "what a notice offers: words")
            holds(ownGround(app.buttons["lab-verify"]) == nil, "verifying, offered: words")
            let twoLine = element("lab-two-line")
            holds(app.buttons["lab-withdraw"].frame.minY >= element("lab-two-line-words").frame.maxY,
                  "an action under words that do not fit beside it")
            holds(abs(app.buttons["lab-withdraw"].frame.maxX - (twoLine.frame.maxX - 16)) < 2, "the action under the words, at the end")
            answers(app.buttons["lab-cancel"], then: app.buttons["lab-forward"], "the box's place: its actions")
            holds(ownGround(app.buttons["lab-forward"]) != nil, "the box's place: its main action filled")
            holds(ownGround(app.buttons["lab-cancel"]) == nil, "the box's place: its way out in words")

            // The connection's banner changes in place: tone and words, not one going and another coming.
            let top = element("catching-up").frame.minY
            app.buttons["lab-next"].tap()
            XCTAssertTrue(element("offline").waitForExistence(timeout: 5), "catching up, then offline")
            XCTAssertFalse(element("catching-up").exists, "the one banner, now offline")
            settle()
            tone(element("offline"), warning, "offline, in place: amber")
            holds(abs(element("offline").frame.minY - top) < 1, "offline, where catching up was")
            app.buttons["lab-next"].tap()
            XCTAssertTrue(element("sync-failed").waitForExistence(timeout: 5), "then the sync failed")
            settle()
            tone(element("sync-failed"), error, "the sync failed, in place: the error tone")
            shot("step7-lab-changed-\(look)")
        }
    }

    /// That `banner` stands on `ground`, near enough (a picture's colours, within 6 each way):
    /// looked at 6 points in from its start (a card's, or the band's at the screen's edge),
    /// halfway down, where nothing is drawn on it.
    private func tone(_ banner: XCUIElement, _ ground: Colour, _ what: String,
                      file: StaticString = #filePath, line: UInt = #line) {
        guard there(banner, what, file: file, line: line) else { return }
        let seen = colour(at: CGPoint(x: banner.frame.minX + 6, y: banner.frame.midY))
        note("\(what): \(seen.red),\(seen.green),\(seen.blue)")
        let near = abs(seen.red - ground.red) <= 6 && abs(seen.green - ground.green) <= 6 && abs(seen.blue - ground.blue) <= 6
        holds(near, "\(what): \(seen.red),\(seen.green),\(seen.blue), not \(ground.red),\(ground.green),\(ground.blue)",
              file: file, line: line)
    }

    func testBannersOverTheListAndTheConversation() async throws {
        guard let proxy = ProcessInfo.processInfo.environment["SMALTINO_PROXY"], !proxy.isEmpty else {
            throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test")
        }
        addTeardownBlock { [made] in Self.noMoreRules(proxy, made.take()) }
        let lab = try Lab()
        let run = Lab.run
        let name = "una\(run)"
        let una = try await lab.register(name, "una-secret-1", signedIn: true)
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let room = "Kiln talk \(run)"
        let roomId = try await una.createRoom(named: room, invite: [])
        try await una.setState("m.room.join_rules", ["join_rule": "knock"], in: roomId)
        for line in ["the kiln is warm", "glaze at four", "bring the tongs"] { _ = try await una.send(line, to: roomId) }
        // (A room besides, to forward to: messages are chosen only where they can be forwarded.)
        _ = try await una.createRoom(named: "Glaze notes \(run)", invite: [])
        // Her first device, which vouches for itself: the app's is then not verified.
        let first = try await Peer.signIn(lab, name, "una-secret-1")
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }

        // (A build that can be woken offers notifications over the list: told where it would
        // be woken, a place that wakes nobody.)
        app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "e5", count: 32)]
        signIn(Lab(through: proxy), name, "una-secret-1", device: .later)
        try await learnToken(proxy, name)
        let verify = app.buttons["notice Verify"]
        let turnOn = app.buttons["notice Turn on"]
        let notNow = app.buttons["dismiss Turn on"]
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "word that this device is not verified")
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the offer of notifications")
        // (iOS's offer to keep the password dims the screen while it stands.)
        notNowToSavingThePassword(seconds: 10)
        settle()
        // Words, not filled: the way out first, the main one last (step 7's Q1).
        holds(ownGround(turnOn) == nil, "what the notice offers: words, without a ground of its own")
        holds(ownGround(verify) == nil, "verifying: words, without a ground of its own")
        answers(notNow, then: turnOn, "the notice's answers")
        // Not verified: amber (primary-container); notifications offered: the info tone. Cards.
        holds(ground(beside: verify, card: true).near(Colour(red: 0xFF, green: 0xDD, blue: 0xB1)), "not verified, on amber")
        holds(ground(beside: turnOn, card: true).near(Colour(red: 0xE8, green: 0xE8, blue: 0xE8)), "notifications offered, on the info tone")
        inEachLook("step7-rooms")

        // Offline: nothing of the app's reaches the server. Then back, with a server slow to
        // answer: catching up, the same banner in another tone.
        let cut = try await rule(proxy, ["action": "fail"])
        let offline = showing("Offline. Reconnecting…")
        XCTAssertTrue(offline.waitForExistence(timeout: 60), "offline, said over the list")
        settle()
        // (Its asking whether the server is there carries no token, so it is answered: the app
        // tries again each time, and the banner is away for that moment.)
        var amber = false
        for _ in 0..<40 where !amber {
            if let shown = try? offline.snapshot().frame, !shown.isEmpty {
                amber = ground(at: shown.midY, card: true, of: "offline").near(Colour(red: 0xFF, green: 0xDD, blue: 0xB1))
            }
            if !amber { try await Task.sleep(for: .milliseconds(500)) }
        }
        holds(amber, "offline, on amber")
        inEachLook("step7-rooms-offline")
        _ = try await rule(proxy, ["action": "delay", "path": "/sync", "seconds": 5, "times": 6])
        try await noMore(proxy, cut)
        let catchingUp = element("catching-up")
        XCTAssertTrue(catchingUp.waitForExistence(timeout: 60), "catching up, said over the list")
        shot("step7-rooms-catching-up-light")
        Self.noMoreRules(proxy, made.take())
        XCTAssertTrue(catchingUp.waitForNonExistence(timeout: 60), "caught up")

        // Over the conversation: who ask to join.
        let row = app.buttons["room \(room)"]
        let open = { self.touch(row, until: self.message("bring the tongs"), "the conversation of \(room)") }
        open()
        try await bo.knock(on: roomId, saying: "I bring my own clay")
        let asking = element("join-requests")
        XCTAssertTrue(asking.waitForExistence(timeout: 60), "who ask, over the conversation")
        still(asking)
        holds(ground(beside: app.buttons["join-requests-view"]).near(Colour(red: 0xE8, green: 0xE8, blue: 0xE8)),
              "who ask, on the info tone")
        inEachLook("step7-conversation-join-requests", away: { self.back() }, again: open)

        // In the box's place: the messages chosen, the main action filled. (The conversation
        // is open again, in light.)
        let choose = {
            self.press(self.message("glaze at four"), until: self.element("action-select"), "choosing offered")
            self.tap(self.element("action-select"), until: self.element("choosing-bar"), "the bar of what is chosen")
        }
        choose()
        XCTAssertTrue(app.buttons["forward-chosen"].waitForExistence(timeout: 15), "the way to forward them")
        settle()
        holds(ownGround(app.buttons["forward-chosen"]) != nil, "forwarding, in the box's place: filled")
        holds(ownGround(app.buttons["choosing-cancel"]) == nil, "not forwarding, in the box's place: words")
        answers(app.buttons["choosing-cancel"], then: app.buttons["forward-chosen"], "choosing's actions")
        holds(ground(beside: app.buttons["forward-chosen"]).near(Colour(red: 0xE8, green: 0xE8, blue: 0xE8)),
              "messages chosen, on the info tone")
        inEachLook("step7-conversation-choosing", away: {
            self.app.buttons["choosing-cancel"].tap()
            self.back()
        }, again: {
            open()
            choose()
        })
    }

    // MARK: - Empty, loading and errors (step 7b)

    /// Lists wait in placeholder rows of the height of the rows that come in their place, as
    /// on Android (StatesLookTest): a room's threads, its files and the account's devices,
    /// each held back at the lab proxy; a room's people while the full list is fetched, on the
    /// first visit to the room, and once it has come. And
    /// what has nothing says so: a new account's room list, and a room without threads or
    /// files, each a page (`ContentUnavailableView`) with the words other tests wait for.
    func testListsWaitInRowsOfTheirHeightAndEmptyPagesSaySo() async throws {
        guard let proxy = ProcessInfo.processInfo.environment["SMALTINO_PROXY"], !proxy.isEmpty else {
            throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test")
        }
        addTeardownBlock { [made] in Self.noMoreRules(proxy, made.take()) }
        let lab = try Lab()
        let run = Lab.run
        let ivo = try await lab.register("ivo\(run)", "ivo-secret-1")
        let pim = try await lab.register("pim\(run)", "pim-secret-1", signedIn: true)
        signIn(Lab(through: proxy), "ivo\(run)", "ivo-secret-1")
        try await learnToken(proxy, "ivo\(run)")

        // A new account's list: a page that says it is empty, in the words the other tests
        // wait for.
        let empty = showing("No conversations yet.")
        XCTAssertTrue(empty.waitForExistence(timeout: 60), "the empty room list")
        holds(element("empty-state").exists, "no conversations: said as a page")
        try await inEachLook(startingAgain: "step7b-rooms-empty") {
            XCTAssertTrue(empty.waitForExistence(timeout: 60), "the empty room list, again")
        }

        // A room with a thread and a file in it, and one with neither.
        let shelf = "Shelf \(run)"
        let bare = "Bare \(run)"
        let shelfId = try await pim.createRoom(named: shelf, invite: [ivo.userId])
        let root = try await pim.send("Which shelf for the glazes?", to: shelfId)
        try await pim.say("The top one.", inThreadOf: root, in: shelfId)
        try await pim.sendFile(Data("top: glazes".utf8), named: "shelves.txt", mime: "text/plain", as: "m.file", to: shelfId)
        let bareId = try await pim.createRoom(named: bare, invite: [ivo.userId])
        try await pim.send("bare walls", to: bareId)

        // The people on the first visit to the room, while its full list is fetched from the
        // server: the people known so far (from the sync), with the rest said to be on its way
        // at their end. The conversation asks for the list as soon as it opens, so it is held
        // back from before the room is first opened: on a later visit the list is known whole
        // and the page has no loader, as once the list has come (pictured after it).
        var held = try await rule(proxy, ["action": "hold", "path": "/members"])
        accept(shelf, saying: "Which shelf for the glazes?")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        reach(element("people-row"), "the way to the people")
        touch(element("people-row"), until: element("people-search"), "the room's people")
        let people = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'member '"))
        let fetching = element("loading-inline")
        try await eventually("the people known so far, the rest said to be fetched, in sight", seconds: 30) {
            fetching.exists && fetching.label.contains("Fetching the full list…") && !fetching.frame.isEmpty
                && self.app.windows.firstMatch.frame.contains(fetching.frame) && people.count > 0
        }
        try await eventually("the list held back", seconds: 10) { try await self.holding(proxy, held) }
        settle()
        shot("step7b-people-loading-light")
        let stillHeld = try await holding(proxy, held)
        note("the people, while /members is held (\(stillHeld ? "held" : "not held")): "
             + (fetching.exists ? "a loader" : "no loader") + ", \(people.count) rows")
        holds(stillHeld && fetching.exists, "the full list held back and said to be fetched, throughout the picture")
        for index in 0..<people.count {
            let person = people.element(boundBy: index)
            note("a person's row: \(person.frame.height) high")
            holds(abs(person.frame.height - 72) <= 1, "a person's row, as high as a placeholder row")
        }
        try await noMore(proxy, held)
        holds(fetching.waitForNonExistence(timeout: 30), "the full list, without a loader")
        let everyone = [element("member pim\(run)"), element("member ivo\(run)")]
        try await eventually("both people, in place", seconds: 30) { everyone.allSatisfy { $0.exists && $0.isHittable } }
        settle()
        shot("step7b-people-ready-light")
        back()

        // The threads: rows of three lines while they come; then the one thread there is.
        reach(element("threads-row"), "the way to the threads")
        held = try await rule(proxy, ["action": "hold", "path": "/threads"])
        element("threads-row").tap()
        try await placeholdersGiveWay("threads", proxy, held, words: "Loading threads…", row: element("room-thread"))
        back()

        // The files: rows with a small square picture.
        reach(element("files-row"), "the way to the files")
        held = try await rule(proxy, ["action": "hold", "path": "/messages.*contains_url"])
        element("files-row").tap()
        try await placeholdersGiveWay("files", proxy, held, words: "Looking for files…", row: element("room-file"))
        // (To the room's info, the conversation, the list.)
        back()
        back()
        back()
        accept(bare, saying: "bare walls")
        back()

        // A room with neither: each page says so, as a page.
        let bareInfo = {
            self.touch(self.app.buttons["room \(bare)"], until: self.message("bare walls"), "the conversation of \(bare)")
            self.touch(self.app.buttons["room-title"], until: self.element("threads-row"), "the room's info")
        }
        XCTAssertTrue(app.buttons["room \(bare)"].waitForExistence(timeout: 30), "the list")
        bareInfo()
        let threads = {
            self.reach(self.element("threads-row"), "the way to the threads")
            self.tap(self.element("threads-row"), until: self.element("threads-none"), "no threads")
        }
        threads()
        XCTAssertEqual(element("threads-none").label, "No threads in this room yet.")
        holds(element("empty-state").exists, "no threads: said as a page")
        try await inEachLook(startingAgain: "step7b-threads-empty") {
            bareInfo()
            threads()
        }
        back()
        let files = {
            self.reach(self.element("files-row"), "the way to the files")
            self.tap(self.element("files-row"), until: self.element("files-none"), "no files")
        }
        files()
        XCTAssertEqual(element("files-none").label, "Nothing has been shared here yet.")
        holds(element("empty-state").exists, "no files: said as a page")
        try await inEachLook(startingAgain: "step7b-files-empty") {
            bareInfo()
            files()
        }
        back()
        back()
        back()

        // The devices, while the server is asked for them.
        XCTAssertTrue(app.buttons["room \(bare)"].waitForExistence(timeout: 30), "the list")
        held = try await rule(proxy, ["action": "hold", "path": "/devices$"])
        openSettings("devices")
        try await placeholdersGiveWay("devices", proxy, held, words: "Loading devices…", row: nil)
        XCTAssertTrue(element("devices current").waitForExistence(timeout: 60), "this device")
    }

    /// A conversation that cannot be opened says so in its place, with "Try again", which
    /// asks the server again with the spinner back at once, and then the conversation; older
    /// messages that could not be loaded say so at the top, with "Try again" there, which
    /// asks for them at once rather than when the room would again by itself.
    func testAConversationThatDoesNotOpenSaysSoAndTriesAgain() async throws {
        guard let proxy = ProcessInfo.processInfo.environment["SMALTINO_PROXY"], !proxy.isEmpty else {
            throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test")
        }
        addTeardownBlock { [made] in Self.noMoreRules(proxy, made.take()) }
        let lab = try Lab()
        let run = Lab.run
        let ivo = try await lab.register("ivo\(run)", "ivo-secret-1")
        let pim = try await lab.register("pim\(run)", "pim-secret-1", signedIn: true)
        // A room with a pinned message far back: more after it than a room brings when opened.
        let archive = "Archive \(run)"
        let roomId = try await pim.createRoom(named: archive, invite: [ivo.userId])
        let first = try await pim.send("The kiln was fired first in May", to: roomId)
        for n in 1...60 { try await pim.send("entry \(n) of the log", to: roomId) }
        try await pim.setState("m.room.pinned_events", ["pinned": [first]], in: roomId)
        signIn(Lab(through: proxy), "ivo\(run)", "ivo-secret-1")
        try await learnToken(proxy, "ivo\(run)")
        // The server refuses every page of older messages from here on.
        let older = try await rule(proxy, ["action": "answer", "path": "/messages", "status": 403,
                                           "json": ["errcode": "M_FORBIDDEN", "error": "Not now."]])
        accept(archive, saying: "entry 60 of the log")

        // Up at the top of what came: older messages could not be loaded, said there, with
        // the way to try again in place.
        let failedOlder = element("older-failed")
        let words = showing("Older messages could not be loaded.")
        let tryAgain = app.buttons["older-try-again"]
        // The lazy stack can already have the row while it is still above the screen.
        func failureInSight() -> Bool {
            failedOlder.exists && words.exists && words.isHittable && tryAgain.exists && tryAgain.isHittable
        }
        for _ in 0..<40 {
            if failureInSight() { break }
            app.swipeDown()
        }
        XCTAssertTrue(failedOlder.waitForExistence(timeout: 30), "older messages that could not be loaded, said at the top")
        settle()
        XCTAssertTrue(failureInSight(), "the older messages error and Try again in sight together")
        let retryFrame = tryAgain.frame
        note("older Try again: \(retryFrame.width) wide and \(retryFrame.height) high")
        shot("step7b-older-failed-light")
        XCTAssertGreaterThanOrEqual(retryFrame.width, 44, "Try again at least 44 points wide: \(retryFrame)")
        XCTAssertGreaterThanOrEqual(retryFrame.height, 44, "Try again at least 44 points high: \(retryFrame)")

        // "Try again" asks at once, not when the room would by itself: after five failures in
        // a row that is 15 seconds later (1, 2, 4, 8, then 15 apart). The server well again,
        // a touch on it brings them, and the words go, well before then. (Measured from a
        // failure just seen, the fifth or a later one.)
        let seen = try await hits(proxy, older)
        let fifth = Date().addingTimeInterval(60)
        var refused = seen
        while refused <= seen || refused < 5, Date() < fifth {
            try await Task.sleep(for: .milliseconds(200))
            refused = try await hits(proxy, older)
        }
        let failedFifth = Date()
        XCTAssertTrue(refused > seen && refused >= 5, "older messages asked for five times, and refused: \(refused)")
        try await noMore(proxy, older)
        XCTAssertTrue(tryAgain.exists, "the way to try again, at the top")
        tryAgain.tap()
        XCTAssertTrue(failedOlder.waitForNonExistence(timeout: 8), "the words gone, older messages loaded")
        let after = Date().timeIntervalSince(failedFifth)
        note("older messages loaded \(after) s after the fifth failure")
        XCTAssertLessThan(after, 12, "asked for at once, before the room would have asked by itself")
        // Refused again from here on, for the pinned message far back.
        let olderAgain = try await rule(proxy, ["action": "answer", "path": "/messages", "status": 403,
                                                "json": ["errcode": "M_FORBIDDEN", "error": "Not now."]])

        // The pinned message, far back, gone to: neither a page back nor the room opened at
        // it can be had. The conversation says so in its place, with "Try again".
        let opening = try await rule(proxy, ["action": "answer", "path": "/context/", "status": 404,
                                             "json": ["errcode": "M_NOT_FOUND", "error": "Event not found."]])
        touch(element("pinned-open"), until: element("pinned-message"), "the pinned message")
        tap(element("pinned-message"), until: element("error-view"), "the conversation could not be opened")
        XCTAssertTrue(showing("Could not open the conversation").exists, "said so")
        XCTAssertEqual(app.buttons.matching(identifier: "try-again").count, 1, "one way to try again")
        // Why, in the app's words, to the eye and to VoiceOver: not the core's, which named the
        // message by its ID ("timeline: target event with id $…", cut off after two lines).
        failureSaysWhyInWords(first, roomId)
        settle()
        shot("step7b-conversation-failed-light")

        // The server well again, but slow: "Try again" asks it again, with the spinner back
        // at once; then the conversation around the message.
        try await noMore(proxy, opening)
        try await noMore(proxy, olderAgain)
        let slow = try await rule(proxy, ["action": "hold", "path": "/context/"])
        app.buttons["try-again"].tap()
        // (Asked again, or refused again: then by whom, in its words.)
        let refusedAgain = element("error-view")
        let until = Date().addingTimeInterval(30)
        var asked = false
        while Date() < until {
            asked = try await holding(proxy, slow)
            if asked || refusedAgain.exists { break }
            try await Task.sleep(for: .milliseconds(200))
        }
        let instead = refusedAgain.exists
            ? refusedAgain.staticTexts.allElementsBoundByIndex.map(\.label).joined(separator: " | ")
            : "-"
        note("after Try again: \(asked ? "asked again" : "refused at once: \(instead)")")
        XCTAssertTrue(asked, "the room asked for again, not refused at once: \(instead)")
        holds(element("loading").waitForExistence(timeout: 2), "the spinner, at once")
        XCTAssertFalse(element("error-view").exists, "the error gone")
        shot("step7b-conversation-opening-light")
        try await noMore(proxy, slow)
        XCTAssertTrue(message("The kiln was fired first in May").waitForExistence(timeout: 60), "the message, in its part of the conversation")
        XCTAssertTrue(element("loading").waitForNonExistence(timeout: 10), "the spinner gone")
    }

    /// The title of a conversation that does not open (`error-view`).
    private var failureTitle: XCUIElement {
        element("error-view").staticTexts["Could not open the conversation"]
    }

    /// Why a conversation does not open, under the title: the words in the view that are
    /// neither the title nor "Try again".
    private var failureReason: XCUIElement {
        element("error-view").staticTexts.matching(NSPredicate(format: "label != %@ AND label != %@",
                                                               "Could not open the conversation", "Try again")).firstMatch
    }

    /// What a conversation that does not open says (`error-view`), now on screen: why, in the
    /// app's words, whole, to the eye and to VoiceOver; nothing of the core's (the message's
    /// ID `event`, the room's `room`, "timeline:").
    private func failureSaysWhyInWords(_ event: String, _ room: String, file: StaticString = #filePath, line: UInt = #line) {
        let failure = element("error-view")
        let reason = failureReason
        XCTAssertTrue(reason.waitForExistence(timeout: 10), "why, under the title", file: file, line: line)
        XCTAssertEqual(reason.label, "That message cannot be shown.", "why, in the app's words", file: file, line: line)
        XCTAssertTrue(failureTitle.exists, "the title", file: file, line: line)
        let labels = [failure.label] + failure.descendants(matching: .any).allElementsBoundByIndex.map(\.label)
        XCTAssertFalse(labels.contains { $0.contains(event) || $0.contains(room) || $0.contains("timeline:") || $0.contains("$") },
                       "nothing technical in the view: \(labels)", file: file, line: line)
    }

    /// A conversation that does not open says why in words that read, in every theme in light,
    /// dark and black (as ThemesTests has them): its title and its reason 4.5:1 or more on the
    /// conversation's ground, and "Try again" on its button, measured in the picture
    /// (`step7b-conversation-failed-<look>`, each audited too); the reason the app's own words,
    /// whole. At XXXL and at the largest size of text all of it is there, whole, each part
    /// within the screen or brought into it by scrolling the view (an iPhone SE too:
    /// SMALTINO_IOS_DEVICE="iPhone SE (3rd generation)"), and VoiceOver hears the title and the
    /// reason whole, and "Try again".
    func testAConversationThatDoesNotOpenReadsInEveryLookAndSize() async throws {
        guard let proxy = ProcessInfo.processInfo.environment["SMALTINO_PROXY"], !proxy.isEmpty else {
            throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test")
        }
        // (Every look measured, even where one before it was not as it should be.)
        continueAfterFailure = true
        addTeardownBlock { [made] in Self.noMoreRules(proxy, made.take()) }
        let lab = try Lab()
        let run = Lab.run
        // (Ivo with a token of his own besides the app's, to choose a theme for the account.)
        let ivo = try await lab.register("ivo\(run)", "ivo-secret-1", signedIn: true)
        let pim = try await lab.register("pim\(run)", "pim-secret-1", signedIn: true)
        // A room with a pinned message far back, which neither a page back nor the room opened
        // at it brings.
        let archive = "Archive \(run)"
        let roomId = try await pim.createRoom(named: archive, invite: [ivo.userId])
        let first = try await pim.send("The kiln was fired first in May", to: roomId)
        for n in 1...60 { try await pim.send("entry \(n) of the log", to: roomId) }
        try await pim.setState("m.room.pinned_events", ["pinned": [first]], in: roomId)
        signIn(Lab(through: proxy), "ivo\(run)", "ivo-secret-1")
        try await learnToken(proxy, "ivo\(run)")
        _ = try await rule(proxy, ["action": "answer", "path": "/messages", "status": 403,
                                   "json": ["errcode": "M_FORBIDDEN", "error": "Not now."]])
        _ = try await rule(proxy, ["action": "answer", "path": "/context/", "status": 404,
                                   "json": ["errcode": "M_NOT_FOUND", "error": "Event not found."]])
        accept(archive, saying: "entry 60 of the log")
        let failure = element("error-view")
        let title = failureTitle
        let reason = failureReason
        let again = app.buttons["try-again"]
        // From the conversation (or the room list), to the pinned message, which does not open.
        func failedAgain(_ what: String) {
            if !app.buttons["room-title"].exists {
                touch(app.buttons["room \(archive)"], until: app.buttons["room-title"], "\(what): the conversation")
            }
            touch(element("pinned-open"), until: element("pinned-message"), "\(what): the pinned message")
            tap(element("pinned-message"), until: failure, "\(what): the conversation could not be opened")
            XCTAssertTrue(reason.waitForExistence(timeout: 10), "\(what): why")
        }
        failedAgain("light")
        failureSaysWhyInWords(first, roomId)

        // Each theme in each brightness it has (as ThemesTests'), its ground the conversation's.
        let looks: [(look: String, brightness: String, theme: String)] = [
            ("smaltino-light", "light", "smaltino"), ("solarized-light", "light", "solarized"),
            ("gruvbox-light", "light", "gruvbox"), ("catppuccin-light", "light", "catppuccin"),
            ("catppuccin-dark", "dark", "catppuccin"), ("gruvbox-dark", "dark", "gruvbox"),
            ("solarized-dark", "dark", "solarized"), ("nord", "dark", "nord"), ("dracula", "dark", "dracula"),
            ("one-dark", "dark", "one-dark"), ("tokyo-night", "dark", "tokyo-night"),
            ("smaltino-dark", "dark", "smaltino"), ("smaltino-black", "black", "smaltino"),
        ]
        var brightness = "light"
        var lastGround: UInt32?
        for (look, wanted, theme) in looks {
            if wanted != brightness {
                brightness = wanted
                startAgain(in: wanted)
                failedAgain(look)
                // (Started again in the theme the account has, which is this look's: the looks
                // change brightness within a theme.)
                lastGround = nil
            }
            // Chosen for the account, as another device of it would; shown as it arrives: the
            // ground under the words another than the look's before.
            _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(ivo.userId)/account_data/net.oele.smaltino.theme",
                                   ["theme": theme, "accent": "gold"], token: ivo.token)
            var measured: [(String, (ground: UInt32, ink: UInt32, ratio: Double)?)] = []
            try await eventually("\(look): the conversation's ground") {
                guard reason.exists else { return false }
                let ground = AuditScene(app, XCUIScreen.main.screenshot()).colours(in: reason.frame, minimumPixels: 8)?.ground
                return ground != nil && ground != lastGround
            }
            settle()
            let picture = XCUIScreen.main.screenshot()
            let scene = AuditScene(app, picture)
            measured = [("title", scene.colours(in: title.frame, minimumPixels: 8)),
                        ("reason", scene.colours(in: reason.frame, minimumPixels: 8)),
                        ("Try again", scene.colours(in: again.frame.insetBy(dx: again.frame.width * 0.2, dy: again.frame.height * 0.25),
                                                    minimumPixels: 8))]
            lastGround = measured[1].1?.ground
            shot("step7b-conversation-failed-\(look)")
            for (what, found) in measured {
                let said = found.map { String(format: "%.2f:1, #%06X on #%06X", $0.ratio, $0.ink, $0.ground) } ?? "nothing measured"
                note("\(look): the failure's \(what), \(said)")
                XCTAssertGreaterThanOrEqual(found?.ratio ?? 0, 4.5, "\(look): the failure's \(what) readable, \(said)")
            }
            XCTAssertEqual(reason.label, "That message cannot be shown.", "\(look): why, whole")
        }

        // At XXXL and at the largest size, in light: all of it there, each part within the
        // screen, or brought into it by scrolling the view; whole to VoiceOver.
        let window = app.windows.firstMatch.frame
        for (size, category) in [("xxxl", UIContentSizeCategory.extraExtraExtraLarge),
                                 ("ax5", UIContentSizeCategory.accessibilityExtraExtraExtraLarge)] {
            app.terminate()
            app.launchArguments = ["--mute", "-brightness", "light", "-UIPreferredContentSizeCategoryName", category.rawValue]
            app.launch()
            XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "\(size): the app again")
            notNowToSavingThePassword(seconds: 0)
            // (The app opens again the conversation that was open: back to the list from it.)
            if app.buttons["room-title"].waitForExistence(timeout: 5) {
                back()
                _ = app.buttons["room-title"].waitForNonExistence(timeout: 10)
            }
            failedAgain(size)
            settle()
            shot("step7b-conversation-failed-\(size)-light")
            for (what, part) in [("title", title), ("reason", reason), ("Try again", again)] {
                for _ in 0..<6 where part.exists && !(part.isHittable && window.contains(part.frame)) {
                    failure.swipeUp(velocity: .slow)
                    settle()
                }
                note("\(size): the failure's \(what) at \(part.frame) in \(window)")
                XCTAssertTrue(part.exists && part.isHittable && window.contains(part.frame), "\(size): the failure's \(what), all of it in sight")
                if what == "reason" { shot("step7b-conversation-failed-\(size)-reason-light") }
            }
            XCTAssertEqual(reason.label, "That message cannot be shown.", "\(size): why, whole")
            XCTAssertEqual(title.label, "Could not open the conversation", "\(size): the title, whole")
            failureSaysWhyInWords(first, roomId)
            if size == "ax5", let heard = voiceOverSays("the failure at the largest size", until: { $0.contains("Try again") }) {
                // VoiceOver, where it can be run here: the title and the reason, each whole, and
                // the way to try again, a button.
                XCTAssertTrue(heard.contains { $0.contains("Could not open the conversation") }, "the title, heard: \(heard)")
                XCTAssertTrue(heard.contains { $0.contains("That message cannot be shown.") }, "why, heard whole: \(heard)")
                XCTAssertTrue(heard.last?.localizedCaseInsensitiveContains("button") == true, "Try again, heard as a button: \(heard)")
                XCTAssertFalse(heard.contains { $0.contains("$") || $0.contains("timeline:") }, "nothing technical heard: \(heard)")
            }
        }
    }

    /// A field's error stands under its field (the section's footer); what the server
    /// refused, in the form under the fields, as a block. Both in the theme's error colour.
    func testAFieldsErrorStandsUnderItsFieldAndABlockUnderTheForm() async throws {
        let lab = try Lab()
        let name = "olav\(Lab.run)"
        try await lab.register(name, "olav-secret-1")
        signIn(lab, name, "olav-secret-1")
        let words = "The two new passwords are not the same."
        let differ = {
            self.openSettings("account")
            self.reach(self.element("change-password"), "the way to another password")
            self.element("change-password").tap()
            self.write("not the password", in: "password-old")
            self.write("olav-secret-2", in: "password-new")
            self.write("olav-secret-3", in: "password-again")
            XCTAssertTrue(self.showing(words).waitForExistence(timeout: 10), "the field's error")
        }
        differ()
        let said = showing(words)
        let field = app.secureTextFields["password-again"]
        let begins = redBegins(in: said)
        note("the field's error from \(said.frame.minX) (ink from \(begins ?? -1)), \(said.frame.minY); the field from \(field.frame.minX) to \(field.frame.maxY)")
        holds(said.frame.minY >= field.frame.maxY - 1, "the field's error under the field")
        holds(abs((begins ?? -100) - field.frame.minX) <= 4, "the field's error begins where the field's words do")
        holds(red(in: said), "the field's error, in the error colour")
        try await inEachLook(startingAgain: "step7b-field-error", again: differ)

        // The two the same: the field's error goes; the wrong current password is refused,
        // said under the form.
        let again = app.secureTextFields["password-again"]
        again.tap()
        again.typeText(XCUIKeyboardKey.delete.rawValue + "2")
        XCTAssertTrue(showing(words).waitForNonExistence(timeout: 10), "the field's error gone")
        app.buttons["password-change"].tap()
        let refused = showing("not this account's password")
        XCTAssertTrue(refused.waitForExistence(timeout: 30), "a wrong one refused")
        holds(refused.frame.minY >= field.frame.maxY, "under the fields")
        holds(red(in: refused), "what was refused, in the error colour")
        settle()
        shot("step7b-form-error-light")
    }

    /// The placeholder rows shown now (what `held` holds back), said as `words`: then the
    /// rows held back come (the rule taken away), and where `row` finds the first of them,
    /// it is as high as a placeholder and begins where the placeholders began.
    private func placeholdersGiveWay(_ name: String, _ proxy: String, _ held: Int, words: String, row: XCUIElement?,
                                     count: Int = 3) async throws {
        try await eventually("the request held", seconds: 30) { try await self.holding(proxy, held) }
        let waiting = element("loading-rows")
        _ = waiting.waitForExistence(timeout: 5)
        settle()
        shot("step7b-\(name)-loading-light")
        holds(waiting.exists, "placeholder rows: \(words)")
        holds(waiting.exists && waiting.label == words, "placeholder rows said as \(words), not \(waiting.exists ? waiting.label : "-")")
        let frame = waiting.exists ? waiting.frame : .zero
        note("\(name): placeholder rows \(frame.height) high from \(frame.minY)")
        try await noMore(proxy, held)
        holds(waiting.waitForNonExistence(timeout: 30), "the placeholder rows gone")
        guard let row else { return }
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the rows for \(words)")
        settle()
        note("\(name): the first row \(row.frame.height) high from \(row.frame.minY)")
        holds(abs(frame.height / CGFloat(count) - row.frame.height) <= 2, "a row in the place of a placeholder, as high")
        holds(abs(frame.minY - row.frame.minY) <= 2, "where the first row begins")
    }

    /// Whether `element`'s words are drawn in the theme's error colour (#BA1A1A in light),
    /// not in iOS's red (#FF3B30): the reddest ink along its middle.
    private func red(in element: XCUIElement) -> Bool {
        let screen = XCUIScreen.main.screenshot().image
        var reddest: (red: Int, green: Int, blue: Int)?
        let frame = element.frame
        for y in stride(from: frame.minY + 2, through: frame.maxY - 2, by: 1) {
            for x in stride(from: frame.minX, through: min(frame.maxX, frame.minX + 240), by: 1) {
                let seen = colour(at: CGPoint(x: x, y: y), in: screen)
                if seen.red - seen.green > (reddest.map { $0.red - $0.green } ?? 60) { reddest = seen }
            }
        }
        guard let reddest else { return false }
        note("\(element.label.prefix(30)): reddest ink \(reddest.red),\(reddest.green),\(reddest.blue)")
        // (The error role's red is darker than iOS's: its red well under 0xFF.)
        return reddest.red < 0xE0
    }

    /// Where the first reddish ink in `element` is, from the screen's edge (its words' start).
    private func redBegins(in element: XCUIElement) -> CGFloat? {
        let screen = XCUIScreen.main.screenshot().image
        let frame = element.frame
        var begins: CGFloat?
        for y in stride(from: frame.minY + 2, through: frame.maxY - 2, by: 1) {
            for x in stride(from: frame.minX, through: min(frame.maxX, frame.minX + 120), by: 1) where x < (begins ?? .infinity) {
                let seen = colour(at: CGPoint(x: x, y: y), in: screen)
                if seen.red - seen.green > 60 {
                    begins = x
                    break
                }
            }
        }
        return begins
    }

    /// Whether the rule with that ID keeps a request waiting now.
    private func holding(_ proxy: String, _ id: Int) async throws -> Bool {
        let (data, _) = try await URLSession.shared.data(from: URL(string: proxy + "/_proxy/rules")!)
        let rules = try JSONSerialization.jsonObject(with: data) as? [[String: Any]] ?? []
        return rules.contains { $0["id"] as? Int == id && ($0["holding"] as? Int ?? 0) > 0 }
    }

    /// How many requests the rule with that ID was applied to.
    private func hits(_ proxy: String, _ id: Int) async throws -> Int {
        let (data, _) = try await URLSession.shared.data(from: URL(string: proxy + "/_proxy/rules")!)
        let rules = try JSONSerialization.jsonObject(with: data) as? [[String: Any]] ?? []
        return rules.first { $0["id"] as? Int == id }?["hits"] as? Int ?? 0
    }

    // MARK: - Helpers

    /// The ground a banner's words and actions stand on, beside `element` in it: 6 points in
    /// from where the banner begins (a card, 16 in from the screen's edge; or a band, at the
    /// edge itself), before its drawing, at `element`'s middle.
    private func ground(beside element: XCUIElement, card: Bool = false) -> Colour {
        ground(at: element.frame.midY, card: card, of: element.identifier.isEmpty ? element.label : element.identifier)
    }

    /// The same at a height on the screen, `of` what stands there.
    private func ground(at y: CGFloat, card: Bool, of name: String) -> Colour {
        let screen = XCUIScreen.main.screenshot().image
        let card = colour(at: CGPoint(x: (card ? cardInset : 0) + 6, y: y), in: screen)
        let found = Colour(red: card.red, green: card.green, blue: card.blue)
        note("\(name): ground \(found.red),\(found.green),\(found.blue)")
        return found
    }

    /// Tells the lab proxy a rule (scripts/lab-proxy.py says what one can say), about the
    /// app's requests alone where its token is known; gives its ID.
    private func rule(_ proxy: String, _ rule: [String: Any]) async throws -> Int {
        var rule = rule
        if rule["token"] == nil, let token { rule["token"] = token }
        var request = URLRequest(url: URL(string: proxy + "/_proxy/rules")!)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: rule)
        let (data, _) = try await URLSession.shared.data(for: request)
        let id = (try JSONSerialization.jsonObject(with: data) as? [String: Any])?["id"] as? Int ?? -1
        made.add(id)
        return id
    }

    /// Learns the app's access token from what it asked the proxy since it signed in as
    /// `name`: a request with that name in its path, or in its body.
    private func learnToken(_ proxy: String, _ name: String) async throws {
        for select in [["path": name], ["body": name]] {
            var request = URLRequest(url: URL(string: proxy + "/_proxy/log")!)
            request.httpMethod = "POST"
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONSerialization.data(withJSONObject: select)
            let (data, _) = try await URLSession.shared.data(for: request)
            let entries = try JSONSerialization.jsonObject(with: data) as? [[String: Any]] ?? []
            if let found = entries.compactMap({ $0["token"] as? String }).first(where: { !$0.isEmpty }) {
                token = found
                return
            }
        }
        note("the app's token not found: the proxy's rules are about every request")
    }

    /// Takes one rule away, and lets go of what it holds.
    private func noMore(_ proxy: String, _ id: Int) async throws {
        var request = URLRequest(url: URL(string: proxy + "/_proxy/rules/\(id)")!)
        request.httpMethod = "DELETE"
        _ = try await URLSession.shared.data(for: request)
    }

    /// Takes the proxy's rules `ids` away again, and lets go of what they hold. (Without the
    /// main actor: also in a teardown block.)
    private nonisolated static func noMoreRules(_ proxy: String, _ ids: [Int]) {
        for id in ids {
            var request = URLRequest(url: URL(string: proxy + "/_proxy/rules/\(id)")!)
            request.httpMethod = "DELETE"
            let done = DispatchSemaphore(value: 0)
            URLSession.shared.dataTask(with: request) { _, _, _ in done.signal() }.resume()
            _ = done.wait(timeout: .now() + 10)
        }
    }
}

/// The IDs of a test's rules at the lab proxy, for its teardown.
private final class MadeRules: @unchecked Sendable {
    private let lock = NSLock()
    private var ids: [Int] = []

    func add(_ id: Int) { lock.withLock { ids.append(id) } }

    /// All of them, forgotten here.
    func take() -> [Int] {
        lock.withLock {
            defer { ids = [] }
            return ids
        }
    }
}

/// A card over the list stands this far in from the screen's edge.
private let cardInset: CGFloat = 16

private extension Someone {
    /// Says something in the thread under the message `root`, as a client that knows threads does.
    func say(_ text: String, inThreadOf root: String, in roomId: String) async throws {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(room)/send/m.room.message/\(UUID().uuidString)", [
            "msgtype": "m.text", "body": text,
            "m.relates_to": ["rel_type": "m.thread", "event_id": root, "is_falling_back": true, "m.in_reply_to": ["event_id": root]],
        ], token: token)
    }

    /// Asks to join a room, with why.
    func knock(on roomId: String, saying reason: String) async throws {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        _ = try await lab.call("POST", "/_matrix/client/v3/knock/\(room)", ["reason": reason], token: token)
    }
}
