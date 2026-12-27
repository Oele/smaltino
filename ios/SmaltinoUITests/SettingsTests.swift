import UIKit
import XCTest

/// The settings, from the person over the rooms: the language, light, dark and black, the size
/// of the text, read receipts kept to oneself, what is heard of across the account, hiding
/// pictures from strangers, photos sent as they are, and whether push works. What is kept
/// with the account is looked for on another device of it, signed in from the test with the
/// core itself (`Peer`), and with the server.
final class SettingsTests: AppTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// The app follows the device's language until one is chosen in the settings: then
    /// every screen speaks it at once, and still does after a new start.
    func testTheLanguageIsChosenInTheApp() async throws {
        let lab = try Lab()
        let me = "nel\(Lab.run)"
        try await lab.register(me, "nel-secret-1")

        signIn(lab, me, "nel-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")
        openSettings("notifications")
        // (A build for the simulator has no push, and the settings say so.)
        XCTAssertTrue(element("push").label.contains("has no push"), "no push in this build: \(element("push").label)")
        shot("settings")
        openSettings("language")
        reach(element("language-nl"), "the languages")
        XCTAssertTrue(element("language-device").isSelected, "the device's language, until one is chosen")
        element("language-nl").tap()
        XCTAssertTrue(app.navigationBars["Taal"].waitForExistence(timeout: 10), "the settings, in Dutch at once")
        XCTAssertTrue(element("language-nl").isSelected, "Dutch is the one chosen")
        XCTAssertTrue(showing("Zoals het apparaat is ingesteld").exists, "the other choice, in Dutch")
        shot("settings-dutch")
        closeAccount()
        XCTAssertTrue(showing("Nog geen gesprekken.").waitForExistence(timeout: 10), "the rooms, in Dutch")
        XCTAssertTrue(app.navigationBars["Kamers"].exists, "and what is over them")

        // Kept over a new start.
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(showing("Nog geen gesprekken.").waitForExistence(timeout: 60), "Dutch, after a new start")

        // And back to the device's language.
        openSettings("language")
        reach(element("language-device"), "the languages")
        element("language-device").tap()
        XCTAssertTrue(app.navigationBars["Language"].waitForExistence(timeout: 10), "the settings, in English again")
        closeAccount()
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 10), "the rooms, in English again")
    }

    /// Light, dark or black whatever the device is set to, and larger text, everywhere;
    /// both kept over a new start.
    func testLightDarkAndBlackAndLargerText() async throws {
        let lab = try Lab()
        let me = "ola\(Lab.run)"
        try await lab.register(me, "ola-secret-1")

        signIn(lab, me, "ola-secret-1")
        openSettings("appearance")
        let appearance = app.segmentedControls["appearance"]
        let sizes = app.segmentedControls["text-size"]
        reach(sizes, "the choices of how the app looks")
        // What is behind the page, beside its rows.
        let ground = { self.colour(at: CGPoint(x: 3, y: appearance.frame.midY)) }
        XCTAssertTrue(appearance.buttons["System"].isSelected, "as the device is set, until something is chosen")

        appearance.buttons["Dark"].tap()
        try await eventually("a dark page") { ground().red < 90 }
        shot("dark")
        appearance.buttons["Black"].tap()
        try await eventually("a page of pure black") { ground() == (0, 0, 0) }
        shot("black")
        appearance.buttons["Light"].tap()
        try await eventually("a light page") { ground().red > 200 }

        // Larger text: what is written grows with each step.
        // (The page grows with its text, and the choice of a size is at its end: found again
        // each time.)
        let heading = element("text-size-heading")
        let written = { () -> CGFloat in
            self.reach(sizes, "the sizes of text")
            return heading.exists ? heading.frame.height : 0
        }
        let normal = written()
        XCTAssertGreaterThan(normal, 0, "the heading over the sizes")
        sizes.buttons["Larger"].tap()
        try await eventually("larger text") { written() > normal }
        let larger = written()
        sizes.buttons["Largest"].tap()
        try await eventually("the largest text") { written() > larger }
        shot("largest")

        // Both kept over a new start: black from the first moment, and the largest text.
        reach(appearance, "the choice of light or dark")
        appearance.buttons["Black"].tap()
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "the rooms, after a new start")
        shot("rooms-black-largest")
        openSettings("appearance")
        reach(sizes, "the choices, after a new start")
        XCTAssertTrue(appearance.buttons["Black"].isSelected, "black, still")
        XCTAssertTrue(sizes.buttons["Largest"].isSelected, "the largest text, still")
        let kept = ground()
        XCTAssertTrue(kept == (0, 0, 0), "the page is black after a new start: \(kept)")
        XCTAssertGreaterThan(written(), larger, "and its text the largest")
    }

    /// Read receipts kept to oneself: others do not see how far one has read, one's own
    /// devices do; switched on again, others see it.
    func testReadReceiptsAreKeptToOneself() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "rae\(run)"
        // Rae through the API as well: another device of hers, which is told what she read.
        let rae = try await lab.register(me, "rae-secret-1", signedIn: true)
        let sol = try await lab.register("sol\(run)", "sol-secret-1", signedIn: true)
        let room = "Bisque \(run)"
        let roomId = try await sol.createRoom(named: room, invite: [rae.userId])
        try await sol.send("the bisque is out", to: roomId)

        // Each conversation's timeline at hand only a while after its first items are shown,
        // as on a busy server: it is read all the same (RoomView.swift, `ReadAlong`). Once,
        // it was not, and no receipt went at all (2026-12-12).
        app.launchArguments.append("--timeline-late")
        signIn(lab, me, "rae-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        // Off, before anything is read.
        openSettings("privacy")
        XCTAssertTrue(isOn(toggle("read-receipts")), "others are told, as an account comes")
        flip("read-receipts")
        XCTAssertTrue(showing("Off: others do not see how far you have read.").exists, "what that means")
        shot("read-receipts-off")
        closeAccount()

        tap(accept, until: message("the bisque is out"), "Sol's message")
        try await eventually("Rae's own devices know how far she read") {
            try await rae.receipts(in: roomId).contains { $0.user == rae.userId && $0.type == "m.read.private" }
        }
        let seen = try await sol.receipts(in: roomId)
        XCTAssertFalse(seen.contains { $0.user == rae.userId }, "Sol sees nothing of how far Rae read: \(seen)")

        // On again: what she reads next is told to all.
        app.navigationBars.buttons.firstMatch.tap()
        openSettings("privacy")
        flip("read-receipts")
        XCTAssertTrue(isOn(toggle("read-receipts")), "on again")
        closeAccount()
        try await sol.send("and the glaze is mixed", to: roomId)
        tap(app.buttons["room \(room)"], until: message("and the glaze is mixed"), "Sol's next message")
        try await eventually("Sol sees how far Rae read") {
            try await sol.receipts(in: roomId).contains { $0.user == rae.userId && $0.type == "m.read" }
        }
    }

    /// What one tells others (how far one has read, being online) is switched for the
    /// account: another smaltino device of it has what was chosen here.
    func testWhatOthersAreToldIsTheSameOnEveryDeviceOfTheAccount() async throws {
        let lab = try Lab()
        let me = "pim\(Lab.run)"
        try await lab.register(me, "pim-secret-1")

        signIn(lab, me, "pim-secret-1")
        let other = try await Peer.signIn(lab, me, "pim-secret-1")
        openSettings("privacy")
        XCTAssertTrue(isOn(toggle("online-status")), "seen online, as an account comes")
        flip("online-status")
        XCTAssertTrue(showing("Off: you appear offline to others.").exists, "what that means")
        try await eventually("the other device keeps the online status to itself too") { await !other.client.privacy().presence }
        let receipts = await other.client.privacy().readReceipts
        XCTAssertTrue(receipts, "read receipts are apart from it")
        flip("read-receipts")
        try await eventually("the other device keeps read receipts to itself too") { await !other.client.privacy().readReceipts }
    }

    /// What is heard of across the account: every message or only mentions for groups,
    /// messages to everyone, invitations and keywords of one's own, each kept on the server:
    /// another device of the account has them.
    func testWhatIsHeardOfIsKeptWithTheAccount() async throws {
        let lab = try Lab()
        let me = "tess\(Lab.run)"
        try await lab.register(me, "tess-secret-1")

        signIn(lab, me, "tess-secret-1")
        let other = try await Peer.signIn(lab, me, "tess-secret-1")
        openSettings("notifications")
        let mentions = element("hearing-groups-mentions")
        reach(mentions, "what is heard of in groups")
        XCTAssertTrue(element("hearing-groups-all").isSelected, "every message, as an account comes")
        XCTAssertTrue(element("hearing-one-to-one-all").isSelected, "in conversations of two as well")
        mentions.tap()
        try await eventually("mentions only, in groups") { mentions.isSelected }
        try await eventually("the other device knows it") { try await other.client.hearing().groups == .mentions }
        let two = try await other.client.hearing().oneToOne
        XCTAssertEqual(two, .all, "conversations of two are apart from groups")

        flip("room-mentions")
        try await eventually("messages to everyone no longer heard of as mentions") { try await !other.client.hearing().roomMentions }
        flip("invitations")
        try await eventually("invitations no longer heard of") { try await !other.client.hearing().invitations }

        // A keyword of one's own, and taken out again.
        reach(element("keyword-entry"), "the box for a keyword")
        write("kiln", in: "keyword-entry")
        app.buttons["keyword-add"].tap()
        XCTAssertTrue(element("keyword").waitForExistence(timeout: 30), "the keyword, listed")
        // (Its name what a touch does, as on Android and the web.)
        XCTAssertEqual(element("keyword").label, "Remove kiln")
        try await eventually("the other device has the keyword") { try await other.client.hearing().keywords == ["kiln"] }
        shot("hearing")
        // (A touch on a keyword's chip takes it out, as on Android.)
        element("keyword").tap()
        XCTAssertTrue(element("keyword").waitForNonExistence(timeout: 30), "the keyword, gone")
        try await eventually("the other device has it no longer") { try await other.client.hearing().keywords.isEmpty }
    }

    /// Hiding pictures from strangers: never shown by themselves, each waits to be asked
    /// for; in private rooms only, one in a room anyone may join still waits. Kept with the
    /// account: another device has it.
    func testOthersPicturesWaitToBeAskedFor() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "uli\(run)"
        let uli = try await lab.register(me, "uli-secret-1", signedIn: true)
        let vera = try await lab.register("vera\(run)", "vera-secret-1", signedIn: true)
        let (studio, fair) = ("Studio \(run)", "Fair \(run)")
        let studioId = try await vera.createRoom(named: studio, invite: [uli.userId])
        try await uli.join(studioId)
        let fairId = try await vera.createPublicRoom(named: fair, alias: "fair\(run)")
        try await uli.join(fairId)
        try await vera.sendPicture(plain(.systemTeal), named: "bowl.png", to: studioId)
        try await vera.sendPicture(plain(.systemOrange), named: "stall.png", to: fairId)

        signIn(lab, me, "uli-secret-1")
        // As an account comes (in private rooms only): shown by itself in the private room.
        let studioRow = app.buttons["room \(studio)"]
        XCTAssertTrue(studioRow.waitForExistence(timeout: 60), "the room, in the list")
        tap(studioRow, until: element("media"), "Vera's picture, shown by itself")
        // (It has no caption: who cannot see it hears its file's name.)
        XCTAssertEqual(element("media").label, "picture: bowl.png")
        XCTAssertFalse(element("media-hidden").exists, "nothing waits")
        app.navigationBars.buttons.firstMatch.tap()

        // Never by themselves: it waits to be asked for, and is shown when asked.
        openSettings("conversations")
        // (One of three segments, as on Android.)
        let shown = app.segmentedControls["show-media"]
        let never = shown.buttons["Never"]
        reach(shown, "when pictures show")
        XCTAssertTrue(shown.buttons["In private rooms"].isSelected, "in private rooms, as an account comes")
        never.tap()
        try await eventually("never by themselves") { never.isSelected }
        shot("pictures-never")
        closeAccount()
        tap(studioRow, until: element("media-hidden"), "the picture, waiting to be asked for")
        XCTAssertFalse(element("media").exists, "not shown before it is asked for")
        XCTAssertTrue(element("media-hidden").label.contains("Show the picture"), "what the button says: \(element("media-hidden").label)")
        shot("picture-waiting")
        element("media-hidden").tap()
        XCTAssertTrue(element("media").waitForExistence(timeout: 30), "the picture, asked for")
        app.navigationBars.buttons.firstMatch.tap()

        // In private rooms only: a new one in the room not anyone may join shows by itself,
        // the one in the room anyone may join waits.
        openSettings("conversations")
        let inPrivate = shown.buttons["In private rooms"]
        reach(shown, "when pictures show")
        inPrivate.tap()
        try await eventually("in private rooms only") { inPrivate.isSelected }
        closeAccount()
        try await vera.sendPicture(plain(.systemPink), named: "jug.png", to: studioId)
        tap(studioRow, until: element("media"), "the room not anyone may join")
        try await eventually("both pictures shown by themselves there") {
            app.descendants(matching: .any).matching(identifier: "media").count == 2
        }
        XCTAssertFalse(element("media-hidden").exists, "nothing waits there")
        app.navigationBars.buttons.firstMatch.tap()
        tap(app.buttons["room \(fair)"], until: element("media-hidden"), "the picture in the room anyone may join, waiting")
        XCTAssertFalse(element("media").exists, "not shown there before it is asked for")
        try await vera.sendPicture(plain(.systemBlue), named: "counter.png", to: fairId)
        let hidden = app.descendants(matching: .any).matching(identifier: "media-hidden")
        try await eventually("both pictures wait") { hidden.count == 2 }
        hidden.element(boundBy: 1).tap()
        XCTAssertTrue(element("media").waitForExistence(timeout: 30))
        tap(element("media"), until: element("picture-alone"), "only the requested picture")
        XCTAssertFalse(element("media-previous").exists || element("media-next").exists, "no way to swipe to the hidden picture")
        element("picture-close").tap()
        XCTAssertTrue(hidden.firstMatch.waitForExistence(timeout: 15))
        XCTAssertEqual(hidden.count, 1, "the other picture still waits")
        app.navigationBars.buttons.firstMatch.tap()

        // Kept with the account.
        let other = try await Peer.signIn(lab, me, "uli-secret-1")
        try await eventually("another device of the account has it") { try await other.client.pictureRules().media == .privateRooms }
    }

    /// An invitation shows the picture of its room, or initials where the account says that
    /// invitations show no pictures.
    func testInvitationsShowNoPicturesWhereTheAccountSaysSo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "yuki\(run)"
        let yuki = try await lab.register(me, "yuki-secret-1", signedIn: true)
        let zeno = try await lab.register("zeno\(run)", "zeno-secret-1", signedIn: true)
        let room = "Raku \(run)"
        // A room whose picture is of one colour that no initial is drawn on.
        _ = try await zeno.createRoom(named: room, picture: plain(.magenta), invite: [yuki.userId])

        signIn(lab, me, "yuki-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        // Where the room's picture is: at the start of the invitation's row, 16 points in and
        // 40 across, over the row's middle (ListRow.swift; at the top of the row's three lines,
        // the third its sender's Matrix ID, it still reaches down past the middle). It is
        // looked for along the line across it there, in one picture of the screen. Magenta as
        // it is drawn, (255, 0, 255), and nothing near it: iOS's purple, which one room in eight gets for its
        // initial (Palette.of), is drawn (202, 46, 223), and was taken for the picture once
        // the picture was gone (Synapse, 2026-11-22).
        let magenta = { (colour: (red: Int, green: Int, blue: Int)) in colour.red > 240 && colour.green < 40 && colour.blue > 240 }
        let picture = {
            let row = self.app.descendants(matching: .any).matching(identifier: "invitation \(room)").firstMatch.frame
            let screen = XCUIScreen.main.screenshot().image
            return stride(from: 20.0, through: 52.0, by: 4.0).contains {
                magenta(self.colour(at: CGPoint(x: row.minX + $0, y: row.midY), in: screen))
            }
        }
        try await eventually("the room's picture on its invitation") { picture() }
        shot("invitation-with-picture")

        openSettings("conversations")
        XCTAssertTrue(isOn(toggle("invite-pictures")), "pictures, as an account comes")
        flip("invite-pictures")
        XCTAssertTrue(showing("Off: an invitation shows initials").exists, "what that means")
        closeAccount()
        try await eventually("initials in place of the picture") { !picture() }
        shot("invitation-without-picture")
        let other = try await Peer.signIn(lab, me, "yuki-secret-1")
        try await eventually("another device of the account has it") { try await !other.client.pictureRules().invitePictures }
    }

    /// With "Send pictures smaller" switched off a photo goes as it is: at its full size.
    /// (MediaTests has it going smaller. scripts/ios.sh puts ios/TestMedia/Kiln.jpg, 3000 by
    /// 2000 pixels, in the simulator's library.)
    func testAPhotoGoesAsItIsWhenSwitchedOff() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "jet\(run)"
        let jet = try await lab.register(me, "jet-secret-1", signedIn: true)
        let ivo = try await lab.register("ivo\(run)", "ivo-secret-1", signedIn: true)
        let room = "Kiln photos \(run)"
        let roomId = try await ivo.createRoom(named: room, invite: [jet.userId])
        try await jet.join(roomId)
        try await ivo.send("show me the kiln, all of it", to: roomId)

        signIn(lab, me, "jet-secret-1")
        openSettings("conversations")
        XCTAssertTrue(isOn(toggle("send-smaller")), "smaller, unless switched off")
        // Videos too, and the switch says so (as on Android and the web).
        XCTAssertTrue(showing("Videos larger than 720p go as 720p.").exists, "what that means for videos")
        flip("send-smaller")
        XCTAssertFalse(showing("Videos larger than 720p go as 720p.").exists, "nothing of videos while off")
        XCTAssertTrue(showing("Off: pictures are sent at their full size. What the camera wrote into them, such as where they were taken, is still left out.").exists, "what that means")
        shot("send-smaller-off")
        closeAccount()

        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        tap(row, until: message("show me the kiln, all of it"), "Ivo's message")
        tap(element("attach"), until: element("attach-pictures"), "what can be attached")
        element("attach-pictures").tap()
        let photo = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        XCTAssertTrue(photo.waitForExistence(timeout: 30), "a photo in the library")
        photo.tap()
        let chosen = app.buttons["Done"]
        XCTAssertTrue(chosen.waitForExistence(timeout: 10), "the picker's Done")
        chosen.tap()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the photo, ready to go")
        app.buttons["send"].tap()

        // At Ivo: the picture as it was taken, with a small version beside it.
        try await eventually("the photo at Ivo", seconds: 90) {
            guard let sent = try await ivo.events(in: roomId).first(where: { ($0["content"] as? [String: Any])?["msgtype"] as? String == "m.image" })
            else { return false }
            let info = (sent["content"] as? [String: Any])?["info"] as? [String: Any] ?? [:]
            XCTAssertEqual(info["mimetype"] as? String, "image/jpeg")
            XCTAssertEqual(info["w"] as? Int, 3000, "as wide as it was taken")
            XCTAssertEqual(info["h"] as? Int, 2000, "and as high")
            XCTAssertNotNil(info["thumbnail_info"], "a small version")
            return true
        }
    }

    /// Whether push works, said in the settings: nothing while notifications are off; that
    /// the homeserver wakes this device once they are on; what came of a test notification;
    /// and that the homeserver does not know the device once it was made to forget it.
    /// (Apple is stood in for, as in PushTests: a token given to the app, and a gateway
    /// that is nowhere, which is what the test notification then says.)
    func testWhetherPushWorksIsSaidInTheSettings() async throws {
        let lab = try Lab()
        let me = "wes\(Lab.run)"
        let wes = try await lab.register(me, "wes-secret-1", signedIn: true)
        let gateway = "https://push.invalid/_matrix/push/v1/notify"
        let token = String(repeating: "d4", count: 32)

        app.launchArguments += ["--push-gateway", gateway, "--push-token", token]
        signIn(lab, me, "wes-secret-1")
        XCTAssertTrue(app.buttons["notice Turn on"].waitForExistence(timeout: 60), "the notice that offers notifications")
        openSettings("notifications")
        let notify = toggle("notify")
        XCTAssertFalse(isOn(notify), "off until asked for")
        XCTAssertFalse(element("push").exists, "nothing of push while notifications are off")

        // On, here: iOS asks its own question once.
        notify.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 10) { allow.tap() }
        try await eventually("notifications on") { isOn(notify) }
        try await eventually("the homeserver knows how to wake this device") {
            try await wes.pushers().contains { $0["pushkey"] as? String == token }
        }
        let push = element("push")
        XCTAssertTrue(push.waitForExistence(timeout: 30), "word of push")
        try await eventually("word that push works") { push.label.contains("Push works") }
        shot("push-works")

        // A test notification, sent the way the homeserver would.
        let test = app.buttons["push-test"]
        reach(test, "the test")
        test.tap()
        let result = element("push-test-result")
        XCTAssertTrue(result.waitForExistence(timeout: 60), "what came of the test")
        XCTAssertTrue(result.label.contains("The push gateway could not be reached"), "a gateway that is nowhere: \(result.label)")
        shot("push-test")

        // The homeserver forgets the device: the settings say so when they are opened again.
        try await wes.forgetPusher(token, app: "net.oele.smaltino.ios.dev")
        closeAccount()
        openSettings("notifications")
        try await eventually("word that the homeserver does not know this device") {
            push.exists && push.label.contains("The homeserver does not know this device")
        }
        XCTAssertFalse(app.buttons["notice Turn on"].exists, "the notice is not offered again")
    }

    // (The same test with Apple in it: PushStatusTests.)

    /// A picture of one colour, as PNG.
    private func plain(_ colour: UIColor) -> Data {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: CGSize(width: 96, height: 96), format: format).pngData { context in
            colour.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 96, height: 96))
        }
    }
}

extension Someone {
    /// Who read how far in the room, as the server tells this account: each mark with its
    /// kind (`m.read`, or `m.read.private` for one's own that others are not told of). Asked
    /// in new words each time, as `typists`.
    func receipts(in roomId: String) async throws -> [(user: String, type: String, event: String)] {
        let nowhere = "!\(UUID().uuidString):nowhere.invalid"
        let filter = #"{"room":{"rooms":["\#(roomId)"],"not_rooms":["\#(nowhere)"],"timeline":{"limit":1},"state":{"types":[]},"ephemeral":{"types":["m.receipt"]}},"presence":{"types":[]},"account_data":{"types":[]}}"#
        let answer = try await lab.call("GET", "/_matrix/client/v3/sync?timeout=0&filter=\(quoted(filter))", token: token)
        let room = ((answer["rooms"] as? [String: Any])?["join"] as? [String: Any])?[roomId] as? [String: Any]
        let events = (room?["ephemeral"] as? [String: Any])?["events"] as? [[String: Any]] ?? []
        var marks: [(user: String, type: String, event: String)] = []
        for event in events where event["type"] as? String == "m.receipt" {
            for (eventId, kinds) in event["content"] as? [String: Any] ?? [:] {
                for (kind, users) in kinds as? [String: Any] ?? [:] {
                    for user in (users as? [String: Any] ?? [:]).keys { marks.append((user, kind, eventId)) }
                }
            }
        }
        return marks
    }

    /// Uploads a picture, and gives the address the server keeps it at.
    func upload(_ picture: Data, named name: String) async throws -> String {
        let uploaded = try await lab.bytes("POST", "/_matrix/media/v3/upload?filename=\(quoted(name))", picture, type: "image/png", token: token)
        return (try JSONSerialization.jsonObject(with: uploaded) as? [String: Any])?["content_uri"] as! String
    }

    /// Sends a picture (a PNG of 96 pixels a side) into a room.
    func sendPicture(_ picture: Data, named name: String, to roomId: String) async throws {
        let address = try await upload(picture, named: name)
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(quoted(roomId))/send/m.room.message/\(UUID().uuidString)", [
            "msgtype": "m.image", "body": name, "url": address,
            "info": ["mimetype": "image/png", "size": picture.count, "w": 96, "h": 96],
        ], token: token)
    }

    /// Makes a room that has a picture, without encryption, and invites `invite` to it.
    func createRoom(named name: String, picture: Data, invite: [String]) async throws -> String {
        let address = try await upload(picture, named: "room.png")
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "private_chat", "invite": invite,
            "initial_state": [["type": "m.room.avatar", "state_key": "", "content": ["url": address]]],
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Has the homeserver forget how it wakes a device of this account.
    func forgetPusher(_ pushkey: String, app: String) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/pushers/set", ["pushkey": pushkey, "kind": NSNull(), "app_id": app], token: token)
    }
}
