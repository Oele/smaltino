import UIKit
import XCTest

/// The choice of when pictures and videos show, offered once by the latest one that waits
/// (MediaOffer.swift): to an account that keeps no such choice, in a room anyone may join,
/// with someone else's pictures. "Always show" or "Keep as is" keeps the choice with the
/// account, under both names of its config (Matrix 1.20's and MSC4278's), and the offer is
/// gone, after a new start and on another device too; "More choices" opens the setting; a
/// choice made by another client, before or while the offer shows, counts as one. As on
/// Android (MediaOfferTest.kt) and the web (chat.spec.ts).
final class MediaOfferTests: RoomTest {
    private static let words = "Pictures and videos from others in public rooms wait until you tap them, for your privacy."
    private static let stable = "m.media_preview_config"
    private static let unstable = "io.element.msc4278.media_preview_config"

    func testTheChoiceOfWhenPicturesShowIsOfferedOnceByTheLatestThatWaits() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ada\(run)"
        let (ada, room) = try await publicRoomWithPictures(me, "ada-secret-1", room: "Kiln yard \(run)", alias: "kilnyard\(run)",
                                                          pictures: ["first.png", "second.png"])

        signIn(lab, me, "ada-secret-1")
        open(room)
        let waiting = app.descendants(matching: .any).matching(identifier: "media-hidden")
        try await eventually("both pictures wait") { waiting.count == 2 }
        let offers = app.descendants(matching: .any).matching(identifier: "media-offer")
        try await eventually("the choice, offered") { offers.count == 1 }
        let offer = offers.firstMatch
        // By the latest picture that waits: under the second, the last in the conversation.
        let latest = waiting.allElementsBoundByIndex.map(\.frame).max { $0.minY < $1.minY }!
        XCTAssertGreaterThanOrEqual(offer.frame.minY, latest.maxY - 1, "the offer under the latest picture that waits")
        XCTAssertTrue(offer.descendants(matching: .any).matching(NSPredicate(format: "label == %@", Self.words)).firstMatch.exists,
                      "what it says")
        // Its ways, in this order: the way to more choices at the start, the two answers at the end.
        let (more, always, keep) = (element("media-offer-more"), element("media-offer-always"), element("media-offer-keep"))
        XCTAssertEqual(more.label, "More choices")
        XCTAssertEqual(always.label, "Always show")
        XCTAssertEqual(keep.label, "Keep as is")
        XCTAssertLessThan(more.frame.minX, always.frame.minX, "more choices first")
        XCTAssertLessThan(always.frame.minX, keep.frame.minX, "always show before keep as is")
        try await Task.sleep(for: .milliseconds(600))
        shot("media-offer")

        // In the room's files too, by the latest picture there, which comes first.
        touch(app.buttons["room-title"], until: element("files-row"), "the room's info")
        let files = app.descendants(matching: .any).matching(identifier: "room-file")
        touch(element("files-row"), until: files.firstMatch, "the room's files")
        XCTAssertTrue(offer.waitForExistence(timeout: 30), "the offer among the files")
        XCTAssertEqual(offers.count, 1, "once")
        XCTAssertTrue(files.firstMatch.label.contains("second.png"), "the latest first: \(files.firstMatch.label)")
        XCTAssertGreaterThanOrEqual(offer.frame.minY, files.firstMatch.frame.maxY - 1, "under the latest picture")
        XCTAssertLessThan(offer.frame.maxY, files.element(boundBy: 1).frame.minY + 1, "over the other")
        try await Task.sleep(for: .milliseconds(600))
        shot("media-offer-files")
        back()
        back()

        // More choices: the settings, at the choice of when pictures show.
        XCTAssertTrue(more.waitForExistence(timeout: 30), "the offer again")
        let choice = app.segmentedControls["show-media"]
        tap(more, until: choice, "the settings, at the choice")
        try await eventually("the choice in sight") { choice.isHittable }
        XCTAssertTrue(app.navigationBars["Settings"].exists, "the settings")
        XCTAssertTrue(choice.buttons["In private rooms"].isSelected, "as an account comes")
        closeAccount()
        XCTAssertTrue(offer.waitForExistence(timeout: 30), "still offered: nothing was chosen")

        // In dark too, after a new start: still offered, as nothing was chosen.
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", "dark"]
        app.launch()
        if !offer.waitForExistence(timeout: 30) { open(room) }
        XCTAssertTrue(offer.waitForExistence(timeout: 60), "offered after a new start, in dark")
        try await Task.sleep(for: .milliseconds(600))
        shot("media-offer-dark")

        // Always show: both pictures at once, and the offer gone.
        always.tap()
        XCTAssertTrue(offer.waitForNonExistence(timeout: 30), "the offer, gone")
        let shown = app.descendants(matching: .any).matching(identifier: "media")
        try await eventually("both pictures shown") { shown.count == 2 }
        XCTAssertEqual(waiting.count, 0, "nothing waits")
        for type in [Self.stable, Self.unstable] {
            let kept = try await ada.lab.call("GET", accountData(ada, type), token: ada.token)
            XCTAssertEqual(kept["media_previews"] as? String, "on", "kept as \(type): \(kept)")
        }

        // Gone after a new start, and on another device of the account.
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        if !shown.firstMatch.waitForExistence(timeout: 30) { open(room, until: shown.firstMatch) }
        try await eventually("both pictures shown, after a new start") { shown.count == 2 }
        XCTAssertFalse(offer.exists, "not offered again")
        let other = try await Peer.signIn(lab, me, "ada-secret-1")
        try await eventually("another device of the account has it") {
            let rules = try await other.client.pictureRules()
            return rules.mediaChosen && rules.media == .always
        }
    }

    func testKeepingPicturesWaitingIsKeptAndNotOfferedAgain() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "cara\(run)"
        let (cara, room) = try await publicRoomWithPictures(me, "cara-secret-1", room: "Slip room \(run)", alias: "sliproom\(run)",
                                                           pictures: ["jug.png"])

        signIn(lab, me, "cara-secret-1")
        open(room)
        let offer = element("media-offer")
        XCTAssertTrue(offer.waitForExistence(timeout: 60), "the choice, offered")
        element("media-offer-keep").tap()
        XCTAssertTrue(offer.waitForNonExistence(timeout: 30), "the offer, gone")
        XCTAssertTrue(element("media-hidden").exists, "the picture still waits")
        for type in [Self.stable, Self.unstable] {
            let kept = try await cara.lab.call("GET", accountData(cara, type), token: cara.token)
            XCTAssertEqual(kept["media_previews"] as? String, "private", "kept as \(type): \(kept)")
        }

        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        if !element("media-hidden").waitForExistence(timeout: 30) { open(room) }
        XCTAssertTrue(element("media-hidden").waitForExistence(timeout: 60), "still waiting, after a new start")
        try await Task.sleep(for: .seconds(2))
        XCTAssertFalse(offer.exists, "not offered again")
    }

    /// Through "More choices", the default ("In private rooms"), shown chosen, touched again
    /// is kept as a choice, and the card goes; once a choice is kept, touching the chosen one
    /// again writes nothing (what another client kept beside it stays).
    func testTheDefaultChosenAgainInTheSettingsIsKept() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "fay\(run)"
        let (fay, room) = try await publicRoomWithPictures(me, "fay-secret-1", room: "Kiln shelf \(run)", alias: "kilnshelf\(run)",
                                                          pictures: ["shelf.png"])

        signIn(lab, me, "fay-secret-1")
        open(room)
        let offer = element("media-offer")
        XCTAssertTrue(offer.waitForExistence(timeout: 60), "the choice, offered")
        let choice = app.segmentedControls["show-media"]
        // (Once the conversation stands still: a touch while it moved went to the box under
        // the card, and on to a poll.)
        still(element("media-offer-more"))
        tap(element("media-offer-more"), until: choice, "the settings, at the choice")
        try await eventually("the choice in sight") { choice.isHittable }
        let privateRooms = choice.buttons["In private rooms"]
        XCTAssertTrue(privateRooms.isSelected, "the default, shown chosen")
        privateRooms.tap()
        try await eventually("kept under both names") {
            var kept = true
            for type in [Self.stable, Self.unstable] {
                let config = try? await fay.lab.call("GET", accountData(fay, type), token: fay.token)
                kept = kept && config?["media_previews"] as? String == "private"
            }
            return kept
        }
        XCTAssertTrue(privateRooms.isSelected, "still shown chosen")
        closeAccount()
        XCTAssertTrue(offer.waitForNonExistence(timeout: 30), "the offer, gone")
        XCTAssertTrue(element("media-hidden").exists, "the picture still waits")

        // A choice kept: the chosen one touched again writes nothing.
        _ = try await fay.lab.call("PUT", accountData(fay, Self.stable), ["media_previews": "private", "net.oele.test": "kept"],
                                   token: fay.token)
        back()
        openSettings()
        reach(choice, "when pictures show")
        privateRooms.tap()
        try await Task.sleep(for: .seconds(2))
        let config = try await fay.lab.call("GET", accountData(fay, Self.stable), token: fay.token)
        XCTAssertEqual(config["net.oele.test"] as? String, "kept", "nothing written: \(config)")
    }

    func testAChoiceMadeElsewhereBeforeIsNeverOffered() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "dan\(run)"
        let (dan, room) = try await publicRoomWithPictures(me, "dan-secret-1", room: "Glaze shed \(run)", alias: "glazeshed\(run)",
                                                          pictures: ["bowl.png"])
        // Chosen by another client, under Matrix 1.20's name only.
        _ = try await dan.lab.call("PUT", accountData(dan, Self.stable), ["media_previews": "private"], token: dan.token)

        signIn(lab, me, "dan-secret-1")
        open(room)
        XCTAssertTrue(element("media-hidden").waitForExistence(timeout: 60), "the picture waits, as chosen")
        try await Task.sleep(for: .seconds(2))
        XCTAssertFalse(element("media-offer").exists, "not offered: a choice is kept")
    }

    func testAChoiceMadeElsewhereTakesTheOfferAway() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eve\(run)"
        let (eve, room) = try await publicRoomWithPictures(me, "eve-secret-1", room: "Wheel room \(run)", alias: "wheelroom\(run)",
                                                          pictures: ["plate.png"])

        signIn(lab, me, "eve-secret-1")
        open(room)
        let offer = element("media-offer")
        XCTAssertTrue(offer.waitForExistence(timeout: 60), "the choice, offered")
        // Chosen by another client meanwhile, under MSC4278's name only.
        _ = try await eve.lab.call("PUT", accountData(eve, Self.unstable), ["media_previews": "off"], token: eve.token)
        XCTAssertTrue(offer.waitForNonExistence(timeout: 30), "the offer, gone")
        XCTAssertTrue(element("media-hidden").exists, "the picture still waits")
    }

    /// Registers `name` (signed in, for what the account keeps) and someone else, who makes a
    /// room anyone may join, which `name` joins, and sends `pictures` into it.
    private func publicRoomWithPictures(_ name: String, _ password: String, room: String, alias: String,
                                        pictures: [String]) async throws -> (Someone, String) {
        let lab = try Lab()
        let reader = try await lab.register(name, password, signedIn: true)
        let sender = try await lab.register("bea\(alias)", "bea-secret-1", signedIn: true)
        let roomId = try await sender.createPublicRoom(named: room, alias: alias)
        try await reader.join(roomId)
        for (index, picture) in pictures.enumerated() {
            try await sender.sendFile(pngOf(index % 2 == 0 ? .systemTeal : .systemOrange), named: picture, mime: "image/png",
                                      as: "m.image", info: ["w": 120, "h": 80], to: roomId)
        }
        return (reader, room)
    }

    /// Opens `room` from the list: until a picture waits in it, or `until`.
    private func open(_ room: String, until: XCUIElement? = nil) {
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        tap(row, until: until ?? element("media-hidden"), "the conversation of \(room)")
    }

    /// Where the account keeps `type`.
    private func accountData(_ who: Someone, _ type: String) -> String {
        let user = who.userId.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
        return "/_matrix/client/v3/user/\(user)/account_data/\(type)"
    }
}
