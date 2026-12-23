import XCTest

/// Siri itself on the test iPhone (scripts/ios-device.sh; skipped in a simulator), asked about
/// Smaltino's messages and nothing else: what CarTests tries through the app's handlers of
/// Siri's intents alone, here asked by Siri. Siri hears what it is asked as words
/// (`XCUISiriService.activate(voiceRecognitionText:)`), in the language it speaks, which the app
/// asks iOS for (CarLab.swift, `siri status`), each request in a few ways.
///
/// What Siri does is told by the lab (the answer sent, the room read) and by what the app's
/// handlers were asked and answered (`siri-heard`, SiriHeard in Siri.swift): the messages a
/// search gave Siri, who wrote each, where, and its words. Siri's voice is heard by no test.
/// What Siri's own screen shows is read as words, and kept only where they are about
/// Smaltino's messages; no picture is taken while Siri is up (docs/IOS-DEVICE.md, "Privacy").
///
/// Where Siri takes none of the requests to the app, the test skips and says so: Siri took none
/// there in December 2026, in Dutch ("Daar zie ik geen app voor") or in English, although the
/// app may be used with Siri, has the phrases (AppIntentVocabulary.plist) and tells Siri its
/// names (Smaltino-Info.plist). In the car, where a touch on a conversation hands it to Siri,
/// Siri does ask the app (PhoneCarPlayTests).
///
/// First, and whatever comes of it, Siri is asked to open the app by its name, the app out of
/// sight (`siri-open`): whether Siri knows the app by that name at all, apart from its
/// messages. It did not then: in Dutch and in English Siri searched the web. Whether it only took
/// Siri a while to learn the name of the app just installed, a probe of its own asks long after
/// the install (`testSiriOpensTheAppByNameAWhileAfterItsInstall`, only where asked).
final class PhoneSiriTests: AppTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// What Siri is asked, in the language it speaks, each in a few ways (the app's own example
    /// first): open the app, read out what is new, send an answer, say yes to sending it, mark
    /// as read. What Tom writes, in that language too (Siri leaves out the words of a message it
    /// takes for another language), and a word of the answer as it arrives. And the phrases of
    /// the app's App Shortcut (Shortcuts.swift) that are none of Siri's own commands for opening
    /// an app ("Open …", "Start …"), which may come before an App Shortcut: whether Siri knows
    /// the app's App Shortcuts at all (only the probe below asks them). And the control's
    /// (`control`, only where asked): two of Apple's apps by name (`others`, in that order),
    /// then Smaltino in a few ways.
    private struct Phrases {
        let open: [String]
        let shortcut: [String]
        let control: [String]
        let read: [String]
        let send: [String]
        let yes: [String]
        let mark: [String]
        let written: String
        let answered: String

        static func of(_ language: String) -> Phrases? {
            switch language.prefix(2) {
            case "en":
                Phrases(open: ["Open Smaltino", "Start Smaltino"],
                        shortcut: ["Chat with Smaltino", "Messages in Smaltino"],
                        control: ["Open Settings", "Open Clock", "Open Smaltino", "Open the app Smaltino", "Launch Smaltino"],
                        read: ["Read my new messages in Smaltino", "Read my Smaltino messages"],
                        send: ["Tell Tom Baker on Smaltino that I am on my way",
                               "Send a message to Tom Baker with Smaltino saying I am on my way"],
                        yes: ["Send", "Yes"], mark: ["Mark my Smaltino messages as read"],
                        written: "I will be there in ten minutes.", answered: "on my way")
            case "nl":
                Phrases(open: ["Open Smaltino", "Start Smaltino"],
                        shortcut: ["Chat met Smaltino", "Berichten in Smaltino"],
                        control: ["Open Instellingen", "Open Klok", "Open Smaltino", "Open de app Smaltino", "Smaltino openen"],
                        read: ["Lees mijn nieuwe berichten in Smaltino voor", "Lees mijn Smaltino-berichten voor"],
                        send: ["Zeg tegen Tom Baker via Smaltino dat ik eraan kom",
                               "Stuur een bericht naar Tom Baker met Smaltino: ik kom eraan",
                               "Stuur een Smaltino-bericht naar Tom Baker: ik kom eraan"],
                        yes: ["Versturen", "Ja"], mark: ["Markeer mijn Smaltino-berichten als gelezen"],
                        written: "Ik ben er over tien minuten.", answered: "eraan")
            default: nil
            }
        }
    }

    func testSiriReadsOutTheWordsSendsAnAnswerAndMarksAsRead() async throws {
        try Phone.needed()
        let lab = try Lab()
        let run = Lab.run
        let me = "ada\(run)"
        let ada = try await lab.register(me, "ada-secret-1", signedIn: true)
        let tom = try await lab.register("tom\(run)", "tom-secret-1", signedIn: true)
        let him = "Tom Baker"
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(escaped(tom.userId))/displayname",
                               ["displayname": him], token: tom.token)
        let direct = try await tom.createConversationForCalls(with: ada.userId, encrypted: false)
        try await ada.join(direct)
        _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(escaped(ada.userId))/account_data/m.direct",
                               [tom.userId: [direct]], token: ada.token)

        app.launchArguments += ["--car-lab"]
        signIn(lab, me, "ada-secret-1")
        XCTAssertTrue(app.buttons["room \(him)"].waitForExistence(timeout: 60), "the conversation with Tom, in the list")

        // Siri may use the app (iOS asks once), and the language it speaks (and the device's).
        let status = try await ask("siri allow")
        Phone.keep("siri-status", status)
        XCTAssertTrue(status.contains("user: authorized"), status)
        let language = Self.language(status)
        guard let say = Phrases.of(language) else {
            return XCTFail("no words for Siri in its language: \(status)")
        }

        // Whether Siri opens the app by its name: only kept (siri-open), not asserted.
        Phone.keep("siri-open", opened(say.open))
        let sent = try await tom.send(say.written, to: direct)
        XCTAssertTrue(showing(say.written).waitForExistence(timeout: 60), "Tom's message, in the list")

        // (a, c) Read out, then marked as read: the steps of the app's handlers.
        let (reading, readAs) = await siri(say.read, note: "siri-read") { steps in steps.contains { $0.hasPrefix("mark ") } }
        // (b) An answer, said to Siri; where Siri asks whether to send it: yes.
        let (sending, sentAs) = await siri(say.send, note: "siri-send", away: .betweenTries) { steps in
            steps.contains { $0.hasPrefix("send ") || $0.hasPrefix("confirm ") }
        }
        if sentAs != nil, !sending.steps.contains(where: { $0.hasPrefix("send ") }) {
            _ = await siri(say.yes, note: "siri-yes", away: .never) { steps in steps.contains { $0.hasPrefix("send ") } }
        }
        done()
        Phone.keep("siri-heard", steps().joined(separator: "\n"))
        guard readAs != nil || sentAs != nil else {
            throw XCTSkip("Siri (\(language)) took none of the requests to Smaltino (siri-read, siri-send)")
        }

        // What Siri was given to read out: who wrote, in a conversation of two (no group), and
        // the words. And the conversation read at the lab: Siri marks what it read, or is asked.
        let search = reading.steps.first { $0.hasPrefix("search ") }
        XCTAssertTrue(search?.contains("\(him) in - (type ") == true && search?.contains(say.written) == true,
                      "the message Siri was given, with who wrote it and its words: \(search ?? "Siri asked nothing (siri-read)")")
        var read = try await isRead(sent, by: ada, in: direct, within: 20)
        if !read, readAs != nil {
            _ = await siri(say.mark, note: "siri-mark") { steps in steps.contains { $0.hasPrefix("mark ") } }
            read = try await isRead(sent, by: ada, in: direct, within: 20)
        }
        XCTAssertTrue(read, "the conversation, read at the lab")

        XCTAssertNotNil(sentAs, "Siri took no request to send an answer to Smaltino (siri-send)")
        try await eventually("the answer said to Siri, at the lab") {
            try await tom.events(in: direct).contains { event in
                let body = (event["content"] as? [String: Any])?["body"] as? String ?? ""
                return event["sender"] as? String == ada.userId
                    && body.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).contains(say.answered)
            }
        }
    }

    /// Siri asked to open the app by its name a while after the app was put on the phone (by
    /// this run, as xcodebuild does for every run): whether Siri only took a while to learn the
    /// name of a newly installed app, which the test above, minutes after the install, cannot
    /// tell. The phone is left alone meanwhile, the app in front. Then each phrase once, a
    /// minute apart (`siri-open-1`…), and then the App Shortcut's phrases that are none of Siri's
    /// own commands, in Siri's language (`Phrases.shortcut`); where none brought the app to the
    /// front, "Open Smaltino" and those once more later (`siri-open-again`). Kept, not asserted.
    /// "Open Smaltino" and "Start Smaltino" are also the App Shortcut's phrases (Shortcuts.swift,
    /// in English and Dutch alike): each note says whether that ran. It takes half an hour or
    /// more, so it runs only where asked: SMALTINO_SIRI_OPEN_WAIT=MINUTES[,MINUTES AGAIN] for
    /// scripts/ios-device.sh.
    ///
    /// With SMALTINO_SIRI_OPEN_CONTROL=1 as well, a control in its place: whether Siri, asked
    /// this way (the words injected), opens any app by its name on this phone. After the same
    /// wait it asks `Phrases.control` once each, a minute apart (`siri-control-1`…): two of
    /// Apple's apps (`others`: Settings, Clock), then Smaltino in a few ways; and says after
    /// each which of Smaltino and those came to the front. Of Apple's apps only that is looked
    /// at (`state`): where one comes, the home button sends it away at once and it is closed,
    /// nothing in it read, touched or pictured. No retry. Kept, not asserted.
    /// SMALTINO_SIRI_OPEN_PHRASES="A;B;…" asks those instead of `Phrases.control`.
    /// With SMALTINO_SIRI_OPEN_READ=1 the app is signed in to the lab first, with one new
    /// message from a made-up Tom Baker, and after the control Siri is asked once to read out
    /// the new messages in Smaltino (`Phrases.read`'s first, `siri-read`): whether Siri asked
    /// the app's handler at all is in `siri-heard`. (The control runs best with the UI tests'
    /// runner called something without "Smaltino": scripts/ios-device.sh,
    /// SMALTINO_IOS_UITESTS_NAME.)
    /// Either way the app says Siri's status once more at the end (`siri-status-end`).
    func testSiriOpensTheAppByNameAWhileAfterItsInstall() async throws {
        try Phone.needed()
        let wait = (ProcessInfo.processInfo.environment["SMALTINO_SIRI_OPEN_WAIT"] ?? "")
            .split(separator: ",").compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
        guard let first = wait.first else {
            throw XCTSkip("a probe that waits: only with SMALTINO_SIRI_OPEN_WAIT=MINUTES[,MINUTES AGAIN]")
        }
        let environment = ProcessInfo.processInfo.environment
        let control = environment["SMALTINO_SIRI_OPEN_CONTROL"] == "1"
        let reading = control && environment["SMALTINO_SIRI_OPEN_READ"] == "1"
        let chosen = (environment["SMALTINO_SIRI_OPEN_PHRASES"] ?? "").split(separator: ";")
            .map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        let began = Date()
        let clock = Date.FormatStyle(date: .omitted, time: .standard).locale(Locale(identifier: "en_GB"))
        func when() -> String {
            "at \(Date().formatted(clock)), \(Int(Date().timeIntervalSince(began) / 60)) min after the test began"
        }
        app.launchArguments += ["--car-lab"]
        // (To be read out: one new message, from Tom to Ada, in a conversation of the two.)
        var tom: Someone?
        var direct = ""
        if reading {
            let lab = try Lab()
            let me = "ada\(Lab.run)"
            let ada = try await lab.register(me, "ada-secret-1", signedIn: true)
            let him = try await lab.register("tom\(Lab.run)", "tom-secret-1", signedIn: true)
            _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(escaped(him.userId))/displayname",
                                   ["displayname": "Tom Baker"], token: him.token)
            direct = try await him.createConversationForCalls(with: ada.userId, encrypted: false)
            try await ada.join(direct)
            _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(escaped(ada.userId))/account_data/m.direct",
                                   [him.userId: [direct]], token: ada.token)
            // (No picture: the probe keeps words only.)
            signIn(lab, me, "ada-secret-1", picture: false)
            XCTAssertTrue(app.buttons["room Tom Baker"].waitForExistence(timeout: 60), "the conversation with Tom, in the list")
            tom = him
        } else {
            app.launch()
        }
        XCTAssertTrue(element("siri-heard").waitForExistence(timeout: 60), "the car lab")
        Phone.keep("siri-open-wait", "began \(began.formatted(clock)); waits \(first) min, then "
                   + (control ? "the control (no retry)" + (reading ? ", then the read-out" : "")
                      : "\(wait.dropFirst().first ?? 0) min"))
        let status = try await ask("siri status")
        Phone.keep("siri-status", status)
        let say = Phrases.of(Self.language(status))
        let shortcut = say?.shortcut ?? []
        if let tom, let say {
            _ = try await tom.send(say.written, to: direct)
            XCTAssertTrue(showing(say.written).waitForExistence(timeout: 60), "Tom's message, in the list")
        }

        try await Task.sleep(for: .seconds(first * 60))
        if control {
            let phrases = chosen.isEmpty ? say?.control ?? [] : chosen
            if phrases.isEmpty { Phone.keep("siri-control-1", "no control phrases in Siri's language: \(status)") }
            for (n, phrase) in phrases.enumerated() {
                if n > 0 { try await Task.sleep(for: .seconds(60)) }
                if app.state != .runningForeground { Phone.wake(); app.activate() }
                let asked = when()
                Phone.keep("siri-control-\(n + 1)", "asked \(asked)\n\(opened([phrase], watching: Self.others))")
            }
            if reading, let say {
                try await Task.sleep(for: .seconds(60))
                if app.state != .runningForeground { Phone.wake(); app.activate() }
                let asked = when()
                let before = steps().count
                let (heard, _) = await siri([say.read[0]], note: "siri-read") { steps in steps.contains { $0.hasPrefix("search ") } }
                let new = Array(steps().dropFirst(before))
                Phone.keep("siri-read-asked", "asked \(asked): \(say.read[0])\n"
                           + "the app's handlers were asked: \(heard.steps.isEmpty && new.isEmpty ? "no (no step within 20 s)" : "yes")\n"
                           + new.map { "step: \($0)" }.joined(separator: "\n"))
                Phone.keep("siri-heard", steps().joined(separator: "\n"))
            }
            if app.state != .runningForeground { Phone.wake(); app.activate() }
            let asked = when()
            let end = try await ask("siri status")
            Phone.keep("siri-status-end", "asked \(asked)\n\(end)")
            return
        }
        var came = false
        for (n, phrase) in (["Open Smaltino", "Start Smaltino", "Open Smaltino app"] + shortcut).enumerated() {
            if n > 0 { try await Task.sleep(for: .seconds(60)) }
            if app.state != .runningForeground { Phone.wake(); app.activate() }
            let asked = when()
            let said = opened([phrase])
            came = came || said.contains("came to the front: yes")
            Phone.keep("siri-open-\(n + 1)", "asked \(asked)\n\(said)")
        }
        if !came, let again = wait.dropFirst().first, again > 0 {
            try await Task.sleep(for: .seconds(again * 60))
            if app.state != .runningForeground { Phone.wake(); app.activate() }
            let asked = when()
            Phone.keep("siri-open-again", "asked \(asked)\n\(opened(["Open Smaltino"] + shortcut))")
        }
        if app.state != .runningForeground { Phone.wake(); app.activate() }
        let asked = when()
        let end = try await ask("siri status")
        Phone.keep("siri-status-end", "asked \(asked)\n\(end)")
    }

    /// The language Siri speaks, as the car lab's `siri status` gives it ("nl-NL").
    private static func language(_ status: String) -> String {
        status.components(separatedBy: " | ").first { $0.hasPrefix("language: ") }
            .map { String($0.dropFirst("language: ".count)) } ?? ""
    }

    // MARK: Siri

    /// What came of a request to Siri: the handlers' steps it led to, and the words Siri's
    /// screen showed about it (and how many other lines it showed, and of them how many were
    /// where a web result comes from).
    private struct Heard {
        let steps: [String]
        let shown: [String]
        let other: Int
        let web: Int

        var said: String {
            (steps.map { "step: \($0)" } + shown.map { "siri showed: \($0)" } + Self.untold(other, web))
                .joined(separator: "\n")
        }

        /// What is said of the lines that were not kept: how many, and how many of them were
        /// where a web result comes from (Siri searched the web).
        static func untold(_ other: Int, _ web: Int) -> [String] {
            (other > 0 ? ["siri showed \(other) more line(s) not about Smaltino: not kept"] : [])
                + (web > 0 ? ["of them, \(web) where a web result comes from (Siri searched the web)"] : [])
        }
    }

    /// When Siri is sent away: after each try (`always`); after a try it did not take to the app
    /// only, as it may ask something that is answered next (`betweenTries`); not at all, while
    /// it waits for that answer (`never`).
    private enum Away { case always, betweenTries, never }

    /// Asks Siri in each of `phrases` in turn until it takes one to the app (a step of the
    /// app's handlers comes within 20 s), and follows that one until `enough` holds of the
    /// steps; Siri is sent away as `away` says. Each try is kept as `note`; the phrase Siri took
    /// to the app is given.
    private func siri(_ phrases: [String], note: String, away: Away = .always,
                      until enough: ([String]) -> Bool) async -> (Heard, String?) {
        var tries: [String] = []
        var last = Heard(steps: [], shown: [], other: 0, web: 0)
        var taken: String?
        for phrase in phrases {
            last = await siri(phrase, until: enough)
            tries.append(last.said)
            if !last.steps.isEmpty {
                taken = phrase
                break
            }
            if away != .never { done() }
        }
        if taken != nil, away == .always { done() }
        Phone.keep(note, tries.joined(separator: "\n--\n"))
        return (last, taken)
    }

    /// Has Siri hear `words`, as if they were said, and follows what comes of it: the steps of
    /// the app's handlers (none within 20 s: Siri did not take it to the app), until `enough`
    /// holds of them, and 5 s more (or 75 s in all); and what Siri's screen showed in words.
    private func siri(_ words: String, until enough: ([String]) -> Bool) async -> Heard {
        let before = steps().count
        let asked = Date()
        XCUIDevice.shared.siriService.activate(voiceRecognitionText: words)
        var shown: [String] = ["(asked: \(words))"]
        var other = 0
        var web = 0
        var got: [String] = []
        var enoughAt: Date?
        while Date().timeIntervalSince(asked) < 75 {
            got = Array(steps().dropFirst(before))
            let seen = siriWords()
            for text in seen.kept where !shown.contains(text) { shown.append(text) }
            other = max(other, seen.other)
            web = max(web, seen.web)
            if got.isEmpty, Date().timeIntervalSince(asked) > 20 { break }
            if enoughAt == nil, enough(got) { enoughAt = Date() }
            if let at = enoughAt, Date().timeIntervalSince(at) > 5 { break }
            try? await Task.sleep(for: .milliseconds(500))
        }
        return Heard(steps: got, shown: shown, other: other, web: web)
    }

    /// Apple's own apps the control asks Siri to open (SMALTINO_SIRI_OPEN_CONTROL), as iOS knows
    /// them. Of each only whether it is in front is asked (`state`): nothing in it is read,
    /// touched or pictured.
    private static let others: [(name: String, bundle: String)] = [
        (name: "Settings", bundle: "com.apple.Preferences"), (name: "Clock", bundle: "com.apple.mobiletimer"),
    ]

    /// Asks Siri to open the app, out of sight (the home screen in front), in each of
    /// `phrases`: whether the app came to the front within 15 s, whether the app's App Shortcut
    /// for it ran (Shortcuts.swift, its step in `siri-heard`) or iOS opened it in a way of its
    /// own, and what Siri's screen showed about it. The app is in front again after each.
    /// Whether one of `others` (the control's) came to the front instead is said as well: that
    /// one is sent away at once (the home button), before anything else is looked at, and closed.
    private func opened(_ phrases: [String], watching others: [(name: String, bundle: String)] = []) -> String {
        let watched = others.map { (name: $0.name, app: XCUIApplication(bundleIdentifier: $0.bundle)) }
        var tries: [String] = []
        for phrase in phrases {
            // (The steps are read with the app in front: after the try before, it is again.)
            if app.state != .runningForeground { done() }
            let before = steps().count
            // (Where Siri is still up over the app, the first press only sends Siri away.)
            for _ in 0..<3 where app.state == .runningForeground {
                XCUIDevice.shared.press(.home)
                let away = Date().addingTimeInterval(5)
                while app.state == .runningForeground, Date() < away { Thread.sleep(forTimeInterval: 0.3) }
            }
            guard app.state != .runningForeground else {
                tries.append("(asked: \(phrase))\nnot asked: the app stayed in front after the home button")
                continue
            }
            Thread.sleep(forTimeInterval: 1)
            let asked = Date()
            XCUIDevice.shared.siriService.activate(voiceRecognitionText: phrase)
            var shown: [String] = ["(asked: \(phrase))"]
            var other = 0
            var web = 0
            var front: TimeInterval?
            var instead: (name: String, app: XCUIApplication, after: TimeInterval)?
            while Date().timeIntervalSince(asked) < 15 {
                if let one = watched.first(where: { $0.app.state == .runningForeground }) {
                    instead = (name: one.name, app: one.app, after: Date().timeIntervalSince(asked))
                    XCUIDevice.shared.press(.home)
                    break
                }
                let seen = siriWords()
                for text in seen.kept where !shown.contains(text) { shown.append(text) }
                other = max(other, seen.other)
                web = max(web, seen.web)
                if app.state == .runningForeground {
                    front = Date().timeIntervalSince(asked)
                    break
                }
                Thread.sleep(forTimeInterval: 0.5)
            }
            var came = [front.map { "Smaltino came to the front: yes, after \(Int($0.rounded())) s" }
                ?? "Smaltino came to the front: no (within 15 s)"]
            for one in watched {
                if let instead, instead.name == one.name {
                    Thread.sleep(forTimeInterval: 1)
                    came.append("\(one.name) came to the front: yes, after \(Int(instead.after.rounded())) s;"
                                + " sent away at once (home button), \(close(one.app))")
                } else {
                    came.append("\(one.name) came to the front: no (within 15 s)")
                }
            }
            done()
            // (The car's lab shows the steps anew each second.)
            var shortcut: [String] = []
            let until = Date().addingTimeInterval(3)
            repeat {
                shortcut = steps().dropFirst(before).filter { $0.hasPrefix("shortcut ") }
                if shortcut.isEmpty { Thread.sleep(forTimeInterval: 0.5) }
            } while shortcut.isEmpty && Date() < until
            let ran = shortcut.isEmpty ? "the App Shortcut ran: no"
                : "the App Shortcut ran: yes (\(shortcut.joined(separator: "; ")))"
            tries.append((shown.map { "siri showed: \($0)" } + came + [ran] + Heard.untold(other, web))
                .joined(separator: "\n"))
        }
        return tries.joined(separator: "\n--\n")
    }

    /// Closes one of Apple's apps that the control had Siri open, already sent away, and says
    /// whether it is. Where iOS does not let the tests close it, it is only sent away, and the
    /// test goes on.
    private func close(_ other: XCUIApplication) -> String {
        continueAfterFailure = true
        defer { continueAfterFailure = false }
        let options = XCTExpectedFailure.Options()
        options.isStrict = false
        XCTExpectFailure("closing one of Apple's apps may not be allowed: then it is only sent away", options: options) {
            other.terminate()
        }
        return other.state == .notRunning ? "closed" : "not closed (state \(other.state.rawValue))"
    }

    /// Siri sent away (the home button) and the app in front again.
    private func done() {
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 1)
        app.activate()
        _ = element("siri-heard").waitForExistence(timeout: 10)
    }

    /// The steps of the app's handlers so far (`siri-heard`).
    private func steps() -> [String] {
        let label = element("siri-heard").label
        return label.isEmpty || label == "none" ? [] : label.components(separatedBy: " ¶¶ ")
    }

    /// Words of Siri's that are about Smaltino's messages: they name the app (`namesTheApp`),
    /// Tom or what he or Ada wrote, say that Siri found no app or person for the request, or
    /// are one of Siri's buttons. Nothing else Siri shows is kept, only counted: were Siri to
    /// show another app's messages, none of them would be kept.
    private static let about = ["tom baker", "tien minuten", "ten minutes", "eraan", "on my way",
                                "geen app voor", "an app for that", "in je contacten", "in your contacts"]

    /// The words before the app's name in what Siri is asked or answers, though written with a
    /// capital: a verb or a word at the start ("Open Smaltino", "In Smaltino").
    private static let leading: Set<String> = ["Open", "Opening", "Openen", "Start", "Starting", "Lees", "Read", "Stuur",
                                              "Send", "Zeg", "Tell", "Markeer", "Mark", "In", "Met", "With", "Via"]

    /// Whether `words` name the app, rather than someone of that name: Siri may show web results
    /// (asked "Open Smaltino" in Dutch, December 2026), people among them ("Firstname Smaltino",
    /// "firstnamesmaltino"), which are not kept. The app's name as it is written, not after a
    /// first name; or the app's own site.
    private static func namesTheApp(_ words: String) -> Bool {
        if words.contains("smaltino.org") { return true }
        var from = words.startIndex
        while let at = words.range(of: "Smaltino", range: from..<words.endIndex) {
            let word = words[..<at.lowerBound].split(separator: " ").last.map(String.init) ?? ""
            let capitalized = word.first?.isUppercase == true && word.dropFirst().allSatisfy(\.isLowercase)
            if !capitalized || leading.contains(word) { return true }
            from = at.upperBound
        }
        return false
    }
    private static let buttons: Set<String> = ["Open Messages", "Berichten openen", "Open", "Send", "Cancel", "Versturen",
                                               "Verstuur", "Annuleer", "Annuleren", "Stuur", "Ja", "Nee", "Yes", "No"]

    /// What Siri's own screen (com.apple.siri, where it is up) says in words: those about
    /// Smaltino's messages, how many others there are, and how many of those say where a web
    /// result comes from ("site.org › page"). From one snapshot of its elements (their labels,
    /// never an image), which may fail as Siri goes: then nothing.
    private func siriWords() -> (kept: [String], other: Int, web: Int) {
        let siri = XCUIApplication(bundleIdentifier: "com.apple.siri")
        guard [.runningForeground, .runningBackground].contains(siri.state), let tree = try? siri.snapshot() else {
            return ([], 0, 0)
        }
        var kept: [String] = []
        var other = 0
        var web = 0
        let wordy: Set<XCUIElement.ElementType> = [.staticText, .button, .textView, .textField]
        func walk(_ node: XCUIElementSnapshot, depth: Int) {
            guard depth < 40 else { return }
            var words = node.label
            if words.isEmpty { words = node.value as? String ?? "" }
            words = words.trimmingCharacters(in: .whitespacesAndNewlines)
            if !words.isEmpty, wordy.contains(node.elementType) {
                let folded = words.lowercased()
                if Self.namesTheApp(words) || Self.about.contains(where: folded.contains) || Self.buttons.contains(words) {
                    kept.append(words)
                } else {
                    other += 1
                    if words.contains(" › ") { web += 1 }
                }
            }
            for child in node.children { walk(child, depth: depth + 1) }
        }
        walk(tree, depth: 0)
        return (kept, other, web)
    }

    /// Whether `someone` has read `roomId` up to `eventId` (or later) at the lab, within `seconds`.
    private func isRead(_ eventId: String, by someone: Someone, in roomId: String, within seconds: Double) async throws -> Bool {
        let until = Date().addingTimeInterval(seconds)
        repeat {
            let marks = try await someone.receipts(in: roomId).filter { $0.user == someone.userId && $0.type == "m.read" }
            if !marks.isEmpty {
                let events = try await someone.events(in: roomId).compactMap { $0["event_id"] as? String }
                let at = events.firstIndex(of: eventId)
                // (Newest first: a mark on a later event stands before it.)
                if marks.contains(where: { mark in
                    mark.event == eventId || (at.map { (events.firstIndex(of: mark.event) ?? .max) < $0 } ?? false)
                }) {
                    return true
                }
            }
            try await Task.sleep(for: .seconds(1))
        } while Date() < until
        return false
    }

    /// Writes what the car's lab is to do (CarLab.swift) in its field, answers iOS's question
    /// whether Siri may use the app ("OK") should it come meanwhile, and gives what the app answered.
    private func ask(_ request: String, timeout: TimeInterval = 60) async throws -> String {
        let field = element("siri-asked")
        XCTAssertTrue(field.waitForExistence(timeout: 30), "the car lab's field")
        for _ in 0..<3 {
            notNowToSavingThePassword(seconds: 0)
            field.tap()
            if field.value(forKey: "hasKeyboardFocus") as? Bool == true { break }
        }
        field.typeText(request + "\n")
        let said = element("siri-said")
        let start = "\(request) => "
        let until = Date().addingTimeInterval(timeout)
        while Date() < until {
            let alert = springboard.alerts.firstMatch
            if alert.exists, alert.label.localizedCaseInsensitiveContains("Siri") {
                for answer in ["OK", "Allow", "Toestaan"] where alert.buttons[answer].exists {
                    alert.buttons[answer].tap()
                    break
                }
            }
            let label = said.label
            if label.hasPrefix(start), !label.hasSuffix("=> …") { return String(label.dropFirst(start.count)) }
            try await Task.sleep(for: .milliseconds(300))
        }
        XCTFail("no answer within \(Int(timeout)) s to: \(request) (\(said.label))")
        return ""
    }

    private func escaped(_ part: String) -> String {
        part.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
    }
}
