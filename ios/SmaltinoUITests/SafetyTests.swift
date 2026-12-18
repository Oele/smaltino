import XCTest

/// What both app stores ask of an app where people write to each other, as the web's and
/// Android's tests have it: the community rules agreed to once per account before the rooms
/// (asked by the store builds alone: iOS, and Android's Google Play build); where to write and
/// where help is, under About; and the server's room directory without the rooms marked as
/// for adults unless asked. (Reporting messages, people and rooms, and ignoring people:
/// MessageActionTests, PersonTests, RoomInfoTests.)
final class SafetyTests: AppTest {
    /// Signs in through the form, without waiting for the rooms: the rules come first.
    private func signInToRules(_ lab: Lab, _ name: String, _ password: String) {
        app.launch()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        server.typeText(lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText(name)
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText(password)
        app.buttons["sign-in"].tap()
        let agree = app.buttons["rules-agree"]
        for _ in 0..<3 where !agree.waitForExistence(timeout: 20) { notNowToSavingThePassword(seconds: 0) }
        XCTAssertTrue(agree.waitForExistence(timeout: 30), "the community rules")
        notNowToSavingThePassword(seconds: 2)
    }

    /// Whether the server lists the rooms that `sought` finds: the lab's Synapse lists only its
    /// admins' rooms. (Asked a few times: a server may take a moment to list a new room.)
    private func lists(_ lab: Lab, _ sought: String, token: String?) async throws -> Bool {
        for _ in 0..<10 {
            let answer = try? await lab.call("POST", "/_matrix/client/v3/publicRooms",
                                             ["limit": 5, "filter": ["generic_search_term": sought]], token: token)
            if !((answer?["chunk"] as? [Any]) ?? []).isEmpty { return true }
            try await Task.sleep(for: .milliseconds(300))
        }
        return false
    }

    /// After the first sign-in, before the rooms; agreed, kept with the account and not asked
    /// again after a new start.
    func testTheCommunityRulesComeOncePerAccountBeforeTheRooms() async throws {
        let lab = try Lab()
        let me = "ann\(Lab.run)"
        try await lab.register(me, "ann-secret-1", agreed: false)
        signInToRules(lab, me, "ann-secret-1")
        for words in [
            "Community rules", "Be kind",
            "Smaltino has no tolerance for objectionable content or abusive users.",
            "You can report messages, people and rooms, and ignore people: you then no longer see what they write.",
            "Reports go to the moderators of your server, who decide what to do.",
        ] {
            XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch.exists, words)
        }
        XCTAssertEqual(element("rules-page").label, "Read the full community rules")
        XCTAssertFalse(app.buttons["start"].exists, "no rooms before the rules are agreed to")
        shot("community-rules")
        app.buttons["rules-agree"].tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 60), "the rooms")
        // Kept with the account, for its other devices.
        let mine = try await lab.call("POST", "/_matrix/client/v3/login", [
            "type": "m.login.password", "identifier": ["type": "m.id.user", "user": me], "password": "ann-secret-1",
        ])
        let token = mine["access_token"] as! String
        let userId = (mine["user_id"] as! String).addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        let kept = try await lab.call("GET", "/_matrix/client/v3/user/\(userId)/account_data/\(Lab.rulesType)", token: token)
        XCTAssertEqual(kept["version"] as? Int, 1, "the agreement, kept with the account")
        // Not asked again after a new start.
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 60), "the rooms again")
        XCTAssertFalse(app.buttons["rules-agree"].exists, "the rules not asked again")
    }

    /// Not agreed to: the way back is signing out, to the form.
    func testTheCommunityRulesCanBeLeftBySigningOut() async throws {
        let lab = try Lab()
        let me = "bea\(Lab.run)"
        try await lab.register(me, "bea-secret-1", agreed: false)
        signInToRules(lab, me, "bea-secret-1")
        app.buttons["rules-sign-out"].tap()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 60), "the sign-in form")
        XCTAssertFalse(app.buttons["start"].exists, "no rooms")
    }

    /// Under About in the account's screen: a mail to the project, its help, the rules, the version.
    func testAboutSaysWhereToWriteAndWhereHelpIs() async throws {
        let lab = try Lab()
        let me = "cas\(Lab.run)"
        try await lab.register(me, "cas-secret-1")
        signIn(lab, me, "cas-secret-1")
        openAccount()
        reach(element("about-rules"), "the rules, under About")
        // The app and its UI tests share CURRENT_PROJECT_VERSION and the generated Build.swift.
        let number = try XCTUnwrap(Bundle(for: SafetyTests.self).object(forInfoDictionaryKey: "CFBundleVersion") as? String)
        let version = Build.version == "dev" ? "dev" : "\(number) (\(Build.version))"
        for (id, words) in [("about-version", ["Version", version]), ("about-contact", ["Contact", "hello@smaltino.org"]),
                            ("about-help", ["Help", "smaltino.org/help"]),
                            ("about-rules", ["Community rules", "smaltino.org/terms"])] {
            let label = element(id).label
            for word in words { XCTAssertTrue(label.contains(word), "\(id) says \(word): \(label)") }
        }
        shot("about")
    }

    /// The server's room directory leaves out rooms whose name, topic or address marks them as
    /// for adults, until they are asked for in the settings (kept with the account). Only where
    /// the server lists the rooms made here (not the lab's Synapse).
    func testTheRoomDirectoryLeavesOutRoomsMarkedAsAdultUnlessAsked() async throws {
        let lab = try Lab()
        let run = Lab.run
        let dot = try await lab.register("dot\(run)", "dot-secret-1", signedIn: true)
        let eli = try await lab.register("eli\(run)", "eli-secret-1", signedIn: true)
        for (name, alias, topic) in [("Glaze \(run) NSFW", "glaze-nsfw-\(run)", "Glazes"), ("Glaze \(run) night", "glaze-night-\(run)", "Chat 18+"),
                                     ("Glaze \(run) club", "glaze-club-\(run)", "Buckets of glaze")] {
            _ = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
                "name": name, "topic": topic, "preset": "public_chat", "room_alias_name": alias, "visibility": "public",
            ], token: dot.token)
        }
        guard try await lists(lab, "Glaze \(run) club", token: dot.token) else {
            throw XCTSkip("this server lists no public rooms made by others than its admins")
        }
        signIn(lab, "eli\(run)", "eli-secret-1")
        func search() {
            let plus = app.buttons["start"]
            XCTAssertTrue(plus.waitForExistence(timeout: 30), "the + over the rooms")
            tap(plus, until: app.buttons["start-join"], "what the + starts")
            app.buttons["start-join"].tap()
            write("Glaze \(run)\n", in: "join-sought")
            XCTAssertTrue(element("public Glaze \(run) club").waitForExistence(timeout: 30), "the room for all")
        }
        search()
        XCTAssertFalse(element("public Glaze \(run) NSFW").exists, "the room marked NSFW left out")
        XCTAssertFalse(element("public Glaze \(run) night").exists, "the room marked 18+ left out")
        element("cancel").tap()

        openSettings()
        let adult = toggle("adult-rooms")
        XCTAssertFalse(isOn(adult), "off, as an account comes")
        XCTAssertTrue(adult.label.contains("Show rooms marked as adult in the directory"), adult.label)
        XCTAssertTrue(adult.label.contains("are left out of the server's room directory"), adult.label)
        flip("adult-rooms")
        try await eventually("what it means, on") {
            app.switches["adult-rooms"].label.contains("On: the server's room directory also shows rooms marked as for adults.")
        }
        shot("adult-rooms")
        try await eventually("kept with the account") {
            let user = eli.userId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
            let kept = try? await lab.call("GET", "/_matrix/client/v3/user/\(user)/account_data/net.oele.smaltino.directory", token: eli.token)
            return kept?["adult_rooms"] as? Bool == true
        }
        closeAccount()
        search()
        XCTAssertTrue(element("public Glaze \(run) NSFW").waitForExistence(timeout: 30), "the room marked NSFW")
        XCTAssertTrue(element("public Glaze \(run) night").waitForExistence(timeout: 30), "the room marked 18+")
    }
}
