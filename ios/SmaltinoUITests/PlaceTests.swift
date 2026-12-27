import CoreLocation
import XCTest

/// Places: where the device is, sent from the "+" beside the box with words of its own, and
/// a pin put elsewhere; shown on a map, but in an encrypted room only once maps are switched
/// on for such rooms. And one's place shared as it changes, and stopped. As Android's "a
/// place is sent and shown on a map where that is allowed" and "a place is shared as it
/// changes and stopped". Where the device is, the test says (as `xcrun simctl location`
/// does), and iOS finds it there.
final class PlaceTests: FurnitureTest {
    func testAPlaceIsSentAndShownOnAMapWhereThatIsAllowed() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ana\(run)"
        // Ana through the API as well: another device of hers, which makes her rooms.
        let ana = try await lab.register(me, "ana-secret-1", signedIn: true)
        let yard = "Yard \(run)"
        let kiln = "Kiln \(run)"
        let yardId = try await ana.createRoom(named: yard, invite: [])
        _ = try await ana.createSealedRoom(named: kiln)
        device(at: 52.3702, 4.8952)

        signIn(lab, me, "ana-secret-1")
        tap(app.buttons["room \(yard)"], until: element("composer"), "the conversation of \(yard)")

        // The map opens where the device is, once iOS has been allowed to say; that goes
        // out as where she is, with her words for it.
        openLocation()
        let map = element("map")
        try await eventually("the map, where the device is", seconds: 60) { map.value as? String == "52.37020° N, 4.89520° E" }
        XCTAssertTrue(showing("The map comes from Apple").exists, "whose map it is")
        shot("location")
        write("The kiln", in: "location-words")
        app.buttons["send-my-location"].tap()
        let degrees = element("place-degrees")
        XCTAssertTrue(degrees.waitForExistence(timeout: 30), "the place, in the conversation")
        XCTAssertTrue(degrees.label.hasPrefix("52.37020° N, 4.89520° E"), degrees.label)
        XCTAssertTrue(showing("The kiln").exists, "its words")
        // A room the server can read: on a map.
        let drawn = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'place-map' AND label == %@", "Map of The kiln")).firstMatch
        XCTAssertTrue(drawn.waitForExistence(timeout: 30), "the map of the kiln")
        XCTAssertTrue(element("place-open").exists, "the way to open it in a map")
        try await eventually("the place at the server") {
            guard let sent = try await places(in: yardId, seenBy: ana).first else { return false }
            XCTAssertTrue((sent["geo_uri"] as? String ?? "").hasPrefix("geo:52.370200,4.895200"), "\(sent)")
            XCTAssertTrue(written(sent).contains("\"m.self\""), "where she is: \(written(sent))")
            XCTAssertTrue(written(sent).contains("The kiln"), "her words: \(written(sent))")
            return true
        }
        shot("place")

        // A pin put elsewhere: the map drawn down under a finger, so further north.
        openLocation()
        try await eventually("the map again", seconds: 60) { map.value as? String == "52.37020° N, 4.89520° E" }
        map.swipeDown()
        var north = ""
        try await eventually("the map moved north") {
            north = map.value as? String ?? ""
            return (Double(north.prefix { $0 != "°" }) ?? 0) > 52.3703
        }
        // (Once it lies still.)
        try await Task.sleep(for: .seconds(2))
        north = map.value as? String ?? ""
        app.buttons["send-place"].tap()
        XCTAssertTrue(showing(north).waitForExistence(timeout: 30), "the pin's place, in the conversation: \(north)")
        XCTAssertTrue(showing("Map of Place").waitForExistence(timeout: 30), "called a place")
        try await eventually("the pin at the server") {
            let sent = try await places(in: yardId, seenBy: ana)
            guard sent.count == 2, let pin = sent.last else { return false }
            XCTAssertTrue(written(pin).contains("\"m.pin\""), "a pin she placed: \(written(pin))")
            let latitude = Double((pin["geo_uri"] as? String ?? "").dropFirst(4).prefix { $0 != "," }) ?? 0
            XCTAssertGreaterThan(latitude, 52.3703, "\(pin)")
            return true
        }

        // An encrypted room: the place in words, without a map, which would show who draws
        // it where it is.
        back()
        tap(app.buttons["room \(kiln)"], until: element("composer"), "the conversation of \(kiln)")
        openLocation()
        try await eventually("the map, in the encrypted room", seconds: 60) { map.value as? String == "52.37020° N, 4.89520° E" }
        app.buttons["send-my-location"].tap()
        XCTAssertTrue(element("place-plain").waitForExistence(timeout: 30), "the place, without a map")
        XCTAssertTrue(degrees.label.hasPrefix("52.37020° N, 4.89520° E"), degrees.label)
        XCTAssertFalse(element("place-map").exists, "no map in an encrypted room")
        shot("place-plain")

        // Maps switched on for encrypted rooms: there is the map.
        back()
        openSettings("privacy")
        XCTAssertFalse(isOn(toggle("maps")), "off, as it comes")
        flip("maps")
        XCTAssertTrue(showing("Apple, which draws the map, then learns roughly where it is.").exists, "what that means")
        shot("maps-setting")
        closeAccount()
        tap(app.buttons["room \(kiln)"], until: element("composer"), "the conversation of \(kiln), again")
        XCTAssertTrue(element("place-map").waitForExistence(timeout: 30), "the map, now that it is allowed")
        XCTAssertFalse(element("place-plain").exists, "and not the place without one")
        shot("place-sealed")
    }

    /// One's place shared as it changes (live location), from the location sheet, for an
    /// hour: the room is told, and where it moved to; a bar over the room says it is shared,
    /// with Stop, after which it is over on both sides.
    func testAPlaceIsSharedAsItChangesAndStopped() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "kai\(run)"
        // Kai through the API as well: another device of hers, which makes the room (a share
        // is kept in the room's state, which is for who runs the room to write).
        let kai = try await lab.register(me, "kai-secret-1", signedIn: true)
        let lou = try await lab.register("lou\(run)", "lou-secret-1", signedIn: true)
        let myId = kai.userId
        let room = "Walk \(run)"
        let roomId = try await kai.createRoom(named: room, invite: [lou.userId])
        try await lou.join(roomId)
        try await lou.send("where are you now?", to: roomId)
        device(at: 52.3702, 4.8952)

        signIn(lab, me, "kai-secret-1")
        tap(app.buttons["room \(room)"], until: message("where are you now?"), "the conversation of \(room)")
        openLocation()
        let map = element("map")
        try await eventually("the map, where the device is", seconds: 60) { map.value as? String == "52.37020° N, 4.89520° E" }
        // (How long: segments, as on Android and the web.)
        let lasting = app.segmentedControls["share-for"]
        reach(lasting, "how long to share for")
        let hour = lasting.buttons["1 hour"]
        hour.tap()
        XCTAssertTrue(hour.isSelected, "an hour, chosen")
        shot("live-location-sheet")
        app.buttons["share-live"].tap()
        let bar = element("sharing-here")
        XCTAssertTrue(bar.waitForExistence(timeout: 30), "the bar that says it is shared")
        XCTAssertTrue(showing("You share your location here until").exists, "until when")

        // At Lou: the share, for an hour, and where Kai is.
        try await eventually("the share at Lou") { try await share(of: myId, in: roomId, seenBy: lou)?["live"] as? Bool == true }
        let shared = try await share(of: myId, in: roomId, seenBy: lou)
        XCTAssertEqual(shared?["timeout"] as? Int, 60 * 60 * 1000)
        try await eventually("the place at Lou") {
            try await beacons(in: roomId, seenBy: lou).contains { $0.hasPrefix("geo:52.370200,4.895200") }
        }
        // Moved: there a little later (a place goes out every ten seconds at most), on the
        // same item here.
        device(at: 52.3809, 4.9027)
        try await eventually("the new place at Lou", seconds: 60) {
            try await beacons(in: roomId, seenBy: lou).contains { $0.hasPrefix("geo:52.380900,4.902700") }
        }
        let place = element("live-location-place")
        try await eventually("the new place here") { place.exists && place.label.hasPrefix("52.38090° N, 4.90270° E") }
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "live-location-place").count, 1, "on the one item")
        XCTAssertTrue(element("live-location-state").label.hasPrefix("Shared until"), element("live-location-state").label)
        XCTAssertTrue(element("live-location-stop").exists, "the way to stop it on her own item")
        shot("live-location")

        // Stopped, from the bar: over on both sides, and nothing more to stop.
        app.buttons["sharing-here-stop"].tap()
        XCTAssertTrue(bar.waitForNonExistence(timeout: 30), "the bar gone")
        try await eventually("over at Lou") { try await share(of: myId, in: roomId, seenBy: lou)?["live"] as? Bool == false }
        try await eventually("over here") { element("live-location-state").label.hasPrefix("No longer shared") }
        XCTAssertFalse(element("live-location-stop").exists, "nothing more to stop")
        shot("live-location-stopped")
    }

    /// The sheet for a place in each look, the app started anew in it, pictured as
    /// `step9d-place-<look>` (design step 9d): its pin at the map's middle in the theme's
    /// error colour (#BA1A1A by day, #FFB4AB by night), as Android's and the pin of a place in
    /// the conversation, not iOS's red.
    func testThePlacesSheetInEachLook() async throws {
        // (Every look pictured, even where something before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = "ula\(run)"
        let ula = try await lab.register(me, "ula-secret-1", signedIn: true)
        let yard = "Yard \(run)"
        _ = try await ula.createRoom(named: yard, invite: [])
        device(at: 52.3702, 4.8952)

        signIn(lab, me, "ula-secret-1")
        let row = app.buttons["room \(yard)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        let map = element("map")
        for look in ["light", "dark", "black"] {
            startAgain(in: look)
            tap(row, until: element("composer"), "\(look): the conversation of \(yard)")
            openLocation()
            try await eventually("\(look): the map, where the device is", seconds: 60) { map.value as? String == "52.37020° N, 4.89520° E" }
            settle()
            shot("step9d-place-\(look)")
            // (The pin, 34 points high, stands with its point at the map's middle.)
            let middle = map.frame
            let pin = CGRect(x: middle.midX - 8, y: middle.midY - 34, width: 16, height: 30)
            let error = look == "light" ? Colour(red: 0xBA, green: 0x1A, blue: 0x1A) : Colour(red: 0xFF, green: 0xB4, blue: 0xAB)
            XCTAssertTrue(anyPixel(in: pin) { $0.near(error) }, "\(look): the pin in the theme's error colour, not iOS's red")
            app.buttons["Cancel"].tap()
            XCTAssertTrue(map.waitForNonExistence(timeout: 10), "\(look): the sheet, gone")
        }
    }

    /// Says where the device is: iOS finds it there.
    private func device(at latitude: Double, _ longitude: Double) {
        XCUIDevice.shared.location = XCUILocation(location: CLLocation(latitude: latitude, longitude: longitude))
    }

    /// Opens the sheet for a place from the "+" beside the box, and lets iOS say where the
    /// device is when it asks whether it may (it asks the first time only). (The place in the
    /// menu touched as `tap` does: iOS's offer to keep the password came over the open menu
    /// half a minute after the sign-in and took the touch, 2026-11-28.)
    private func openLocation() {
        tap(element("attach"), until: element("attach-location"), "what can be attached")
        tap(element("attach-location"), until: element("map"), "the map", timeout: 30)
        let asked = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow While Using App"]
        if asked.waitForExistence(timeout: 5) {
            asked.tap()
            _ = asked.waitForNonExistence(timeout: 10)
        }
    }

    /// What a message holds, written out.
    private func written(_ content: [String: Any]) -> String {
        (try? JSONSerialization.data(withJSONObject: content, options: [.sortedKeys, .withoutEscapingSlashes]))
            .map { String(decoding: $0, as: UTF8.self) } ?? ""
    }

    /// The places sent in a room, oldest first, as `someone` sees them: what each message holds.
    private func places(in roomId: String, seenBy someone: Someone) async throws -> [[String: Any]] {
        try await someone.events(in: roomId).reversed().compactMap { event in
            guard let content = event["content"] as? [String: Any], content["msgtype"] as? String == "m.location" else { return nil }
            return content
        }
    }

    /// What the room's state says of `userId` sharing their place there.
    private func share(of userId: String, in roomId: String, seenBy someone: Someone) async throws -> [String: Any]? {
        for type in ["org.matrix.msc3672.beacon_info", "m.beacon_info"] {
            if let found = try await someone.state(type, key: userId, in: roomId) { return found }
        }
        return nil
    }

    /// The places that were told to a room in a share, as `geo:` addresses, as `someone` sees them.
    private func beacons(in roomId: String, seenBy someone: Someone) async throws -> [String] {
        try await someone.events(in: roomId).compactMap { event in
            guard (event["type"] as? String)?.hasSuffix("beacon") == true, let content = event["content"] as? [String: Any] else { return nil }
            let location = content["org.matrix.msc3488.location"] as? [String: Any] ?? content["m.location"] as? [String: Any]
            return location?["uri"] as? String
        }
    }
}
