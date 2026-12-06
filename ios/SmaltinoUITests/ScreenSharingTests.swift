import Foundation
import XCTest

/// Showing one's screen in a call, and seeing the others': as Android's
/// `aScreenIsShownToTheOthersAndStopped`, as far as the simulator goes. A broadcast of the
/// screen does not run in the simulator (it has no Control Center to show iOS's picker in),
/// so the extension's side of it (ios/SmaltinoBroadcast) is played here: it tells the app that
/// a broadcast began or ended, and hears the app ask it to end, through the very Darwin
/// notifications LiveKit's `LKSampleHandler` and `BroadcastManager` use; and pictures made in
/// the app stand in for the screen's, in the very track the broadcast's go to (`--no-microphone`,
/// as for the camera). What the app does with them is its own code. The other side of the call
/// is the app's call code (ios/CallMedia) with a second device's core, which shows a screen of
/// pictures made on the spot; on the lab asaroton, which has an SFU.
final class ScreenSharingTests: RoomTest {
    func testAScreenIsShownToTheOthersAndStopped() async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let room = "Easel \(run)"
        let roomId = try await bob.client.createRoom(name: room, invite: [mine.userId], encrypted: true, space: nil)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation, with the way into a call")
        start.tap()
        let screen = element("call-screen")
        try await eventually("the call's own screen", seconds: 30) { screen.exists }
        let told = element("call-told")
        try await eventually("the SFU reached") { self.value(of: told).contains("connected") }
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        try await eventually("bob in the call, at ann", seconds: 60) { told.exists && told.label == "In the call with bob\(run)." }
        try await atBob.eventually("ann in the call, at bob", seconds: 60, in: self) {
            atBob.state?.members.count == 2 && atBob.state?.connected == true
        }

        // Her own: the button touches iOS's broadcast picker. (In the simulator ReplayKit
        // takes the touch, and asks for Control Center's recording view, which the simulator
        // does not have: its log says "RPSystemBroadcastPickerView buttonPressed:" and
        // "openControlCenterSystemRecordingView", and nothing shows. Until a broadcast
        // begins, nothing changes in the call.)
        let share = element("call-share-screen")
        XCTAssertTrue(share.exists, "the way to show her screen")
        XCTAssertEqual(share.label, "Show your screen")
        XCTAssertFalse(share.isSelected, "not lit")
        shot("screen-button")
        share.tap()
        try await Task.sleep(for: .seconds(2))
        XCTAssertTrue(share.isHittable, "the call as it was, after the picker was asked for")
        XCTAssertEqual(share.label, "Show your screen", "not shown before a broadcast begins")
        XCTAssertEqual(told.label, "In the call with bob\(run).", "nothing wrong said")
        try await atBob.eventually("nothing of hers at bob yet", in: self) { atBob.state?.pictures.isEmpty == true }

        // A broadcast begins, as the extension says when the user has started one: her
        // screen goes to the call, and the button is lit, to stop it.
        let played = BroadcastPlayed()
        func hersAtBob() -> Bool { atBob.state?.pictures.contains { $0.screen } == true }
        BroadcastPlayed.tell(BroadcastPlayed.started)
        try await eventually("the button, lit, to stop showing her screen", seconds: 30) {
            share.label == "Stop showing your screen" && share.isSelected
        }
        try await atBob.eventually("her screen, at bob", seconds: 30, in: self) { hersAtBob() }
        shot("screen-shown")
        // Stopped by iOS's own controls (the red mark in the status bar, Control Center): the
        // extension says so, and the screen is taken out of the call.
        BroadcastPlayed.tell(BroadcastPlayed.stopped)
        try await eventually("the button as before, once the broadcast ended", seconds: 30) {
            share.label == "Show your screen" && !share.isSelected
        }
        try await atBob.eventually("her screen gone, at bob", seconds: 30, in: self) { !hersAtBob() }
        XCTAssertEqual(played.stopsAsked, 0, "nothing asked of a broadcast that ended by itself")

        // Begun again, and stopped from the call: the screen is taken out, and the extension
        // is asked to end the broadcast (which it says it has, in its turn).
        BroadcastPlayed.tell(BroadcastPlayed.started)
        try await eventually("her screen shown again", seconds: 30) { share.label == "Stop showing your screen" }
        try await atBob.eventually("her screen again, at bob", seconds: 30, in: self) { hersAtBob() }
        share.tap()
        try await eventually("the extension asked to end the broadcast", seconds: 30) { played.stopsAsked == 1 }
        try await eventually("the button as before, stopped from the call", seconds: 30) { share.label == "Show your screen" }
        try await atBob.eventually("her screen gone again, at bob", seconds: 30, in: self) { !hersAtBob() }
        BroadcastPlayed.tell(BroadcastPlayed.stopped)

        // Bob shows his screen: on hers, named as his screen, its pictures decrypted and
        // drawn (the stand-in is never dark; what cannot be decrypted is not drawn at all).
        bobs.share(true)
        let his = picture("Screen of bob\(run)")
        try await eventually("his screen, on hers", seconds: 30) { his.exists }
        try await atBob.eventually("his screen shown, at bob", in: self) { atBob.state?.screen == true }
        try await eventually("his screen's pictures, decrypted and drawn", seconds: 30) {
            let middle = self.colour(at: CGPoint(x: his.frame.midX, y: his.frame.midY))
            return max(middle.red, middle.green, middle.blue) > 60
        }
        // With his camera on too: the screen above it, with twice its room.
        bobs.film(true)
        let camera = picture("Camera of bob\(run)")
        try await eventually("his camera too", seconds: 30) { camera.exists }
        try await eventually("his screen above his camera, larger") {
            his.frame.maxY <= camera.frame.minY + 1 && his.frame.height > camera.frame.height * 1.5
        }
        shot("screen-of-another")
        // Over the conversation too, beside his camera.
        element("call-back").tap()
        try await eventually("his screen over the conversation", seconds: 30) { !screen.exists && his.exists && camera.exists }
        shot("screen-of-another-over-the-conversation")
        element("call-show").tap()
        try await eventually("the call's screen again", seconds: 30) { screen.exists }
        // He stops showing it; his camera stays. Then he turns his camera off as well: of two
        // pictures taken off the SFU one after the other, the second goes too, as the first
        // did. (The stand-in takes its camera off the SFU; the app's own is kept dark, not
        // taken off.)
        bobs.share(false)
        try await atBob.eventually("his screen no longer shown, at bob", in: self) { atBob.state?.screen == false }
        try await eventually("his screen gone, his camera still there", seconds: 30) { !his.exists && camera.exists }
        bobs.film(false)
        try await atBob.eventually("his camera off, at bob", in: self) { atBob.state?.camera == false }
        try await eventually("his camera gone too, after his screen", seconds: 30) { !camera.exists }

        // Shown, and the call left: the extension is asked to end the broadcast too.
        BroadcastPlayed.tell(BroadcastPlayed.started)
        try await atBob.eventually("her screen once more, at bob", seconds: 30, in: self) { hersAtBob() }
        let out = element("call-leave")
        still(out)
        out.tap()
        try await eventually("the extension asked to end the broadcast, at leaving", seconds: 30) { played.stopsAsked == 2 }
        try await atBob.eventually("bob alone in the call, with nothing of hers", seconds: 30, in: self) {
            atBob.state?.members.count == 1 && !hersAtBob()
        }
        BroadcastPlayed.tell(BroadcastPlayed.stopped)
        bobs.leave()
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
    }

    /// A picture of the call, by whose it is.
    private func picture(_ label: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'call-picture' AND label == %@", label)).firstMatch
    }

    /// Skips where the lab server has no SFU (the lab Synapse).
    private func needsAnSfu() throws {
        guard let port = ProcessInfo.processInfo.environment["SMALTINO_SFU"], !port.isEmpty else {
            throw XCTSkip("no SFU at this lab server: calls with pictures are tried against the lab asaroton")
        }
    }

    /// What an element says of itself besides its words: the call's bar says "connected"
    /// and "heard" there.
    private func value(of element: XCUIElement) -> String {
        element.exists ? (element.value as? String) ?? "" : ""
    }
}

/// The extension that broadcasts the screen, played: what it tells the app, and what the app
/// asks of it, are Darwin notifications (system-wide on the device, the simulator's here),
/// named as LiveKit's library names them (`DarwinNotification` in its
/// Broadcast/Support/DarwinNotificationCenter.swift).
final class BroadcastPlayed: @unchecked Sendable {
    static let started = "iOS_BroadcastStarted"
    static let stopped = "iOS_BroadcastStopped"
    static let askedToStop = "iOS_BroadcastRequestStop"

    private let lock = NSLock()
    private var asked = 0

    /// How often the app asked the broadcast to end since this was made.
    var stopsAsked: Int { lock.withLock { asked } }

    init() {
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), Unmanaged.passUnretained(self).toOpaque(),
                                        { _, observer, _, _, _ in
                                            guard let observer else { return }
                                            Unmanaged<BroadcastPlayed>.fromOpaque(observer).takeUnretainedValue().heardAStop()
                                        },
                                        Self.askedToStop as CFString, nil, .deliverImmediately)
    }

    deinit {
        CFNotificationCenterRemoveEveryObserver(CFNotificationCenterGetDarwinNotifyCenter(), Unmanaged.passUnretained(self).toOpaque())
    }

    private func heardAStop() {
        let now = lock.withLock {
            asked += 1
            return asked
        }
        NSLog("smaltino-call: (the test) the app asked the broadcast to end, %d times", now)
    }

    /// Says what the extension says when a broadcast begins or ends.
    static func tell(_ name: String) {
        CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(name as CFString), nil, nil, true)
    }
}
