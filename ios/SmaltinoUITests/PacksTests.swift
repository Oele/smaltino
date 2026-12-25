import XCTest

/// Packs of emoji and stickers that come from somewhere else than the room itself: from the
/// space it belongs to (RoomPacks.swift). As the web's packs.spec.ts and Android's PacksTest. (A
/// room's own packs, and those behind a link, are PickerTests'.)
///
/// Pictures: `packs-of-space`, `space-packs`.
final class PacksTests: RoomTest {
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
}
