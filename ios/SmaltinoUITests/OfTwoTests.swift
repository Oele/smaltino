import XCTest

/// In a conversation of two nobody's name or picture stands at what they wrote, nor is room kept for
/// a picture; VoiceOver is told who begins, and a quote names whom it quotes. Once a third one is
/// asked in the names and pictures are there, at what was written before as well (as on Android and
/// the web).
final class OfTwoTests: RoomTest {
    func testAConversationOfTwoHasNoNamesOrPicturesUntilAThirdComesIn() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1", signedIn: true)
        let jan = try await lab.register("jan\(run)", "jan-secret-1", signedIn: true)
        let kim = try await lab.register("kim\(run)", "kim-secret-1", signedIn: true)
        let talk = try await jan.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(talk)
        try await mine.setAccountData("m.direct", [jan.userId: [talk]])
        try await jan.send("the clay is wedged", to: talk)
        let asked = try await jan.send("and the wheel is free", to: talk)
        try await mine.send("then I throw", to: talk)
        try await jan.sayInThread("which clay?", under: asked, in: talk)

        app.launchArguments += ["-brightness", "light"]
        signIn(lab, me, "ida-secret-1")
        let row = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'room ' AND identifier CONTAINS %@", "jan\(run)")).firstMatch
        touch(row, until: element("composer"), "the conversation")
        let first = message("the clay is wedged"), second = message("and the wheel is free")
        XCTAssertTrue(message("then I throw").waitForExistence(timeout: 60), "the own message")
        XCTAssertTrue(first.waitForExistence(timeout: 30), "his messages")
        settle()
        // Said once, at the first of the two; drawn nowhere among them.
        XCTAssertTrue(first.label.contains("jan\(run)"), "who begins, for VoiceOver: \(first.label)")
        XCTAssertFalse(second.label.contains("jan\(run)"), "said twice: \(second.label)")
        XCTAssertFalse(recognised(in: first.frame).contains("jan"), "his name over what he wrote: \(recognised(in: first.frame))")
        XCTAssertTrue(recognised(in: first.frame).contains("clay"), "its words are read: \(recognised(in: first.frame))")
        let alone = first.frame.height
        shot("two-no-names")

        // The same in a thread.
        touch(element("thread-under"), until: element("thread-title"), "the thread")
        XCTAssertTrue(message("which clay?").waitForExistence(timeout: 30), "its answer")
        settle()
        XCTAssertFalse(recognised(in: second.frame).contains("jan"), "his name in the thread")
        shot("two-no-names-thread")
        back()
        XCTAssertTrue(first.waitForExistence(timeout: 30), "the conversation again")

        // A third one is asked in: names, at what was written before too.
        try await jan.invite(kim.userId, to: talk)
        try await eventually("room for his name over what he wrote", seconds: 60) { first.exists && first.frame.height > alone + 8 }
        settle()
        XCTAssertTrue(recognised(in: first.frame).contains("jan"), "his name: \(recognised(in: first.frame))")
        shot("two-and-a-third")
    }
}
