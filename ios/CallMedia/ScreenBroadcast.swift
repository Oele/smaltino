import Combine
import Foundation
import LiveKit
import ReplayKit
import UIKit

/// Showing one's screen in a call, on iOS: an app can only capture itself, so the screen of
/// the device, whatever app is on it, comes from a broadcast upload extension of the app's own
/// (ios/SmaltinoBroadcast, `net.oele.smaltino.broadcast`), which iOS starts when the user
/// chooses smaltino in its "Screen Broadcast" picker and stops by its own controls (the red
/// mark in the status bar, Control Center). The extension hands each picture of the screen to
/// the app through the app group's folder, and the app sends them to the call as its screen
/// (`CallSession.share`). This is LiveKit's Broadcast Capture (its Swift SDK's
/// Docs/ios-screen-sharing.md).
///
/// From iOS 27 Apple offers ScreenCaptureKit's picker instead and calls the broadcast picker
/// deprecated; LiveKit's library would take that way by itself there. The app keeps to the
/// extension on every version (`CallSession`'s room options say so), so that there is one
/// way, which works from iOS 17 on and can also be begun from Control Center.
@MainActor
enum ScreenBroadcast {
    /// The extension, by its bundle: the app's own with ".broadcast", as LiveKit's library
    /// expects it.
    static let extensionId = "net.oele.smaltino.broadcast"

    /// Whether this build carries the extension. (The tests' own side of a call has none:
    /// it shows pictures made on the spot instead, `CallSession.share`.)
    static let here: Bool = {
        guard let plugIns = Bundle.main.builtInPlugInsURL else { return false }
        return FileManager.default.fileExists(atPath: plugIns.appending(path: "SmaltinoBroadcast.appex").path)
    }()

    /// Whether a broadcast of the extension's is going on, as it last told.
    static var going: Bool { BroadcastManager.shared.isBroadcasting }

    /// LiveKit's library would show the screen in every call it is connected to by itself
    /// as soon as a broadcast begins: through every SFU of a call (ours and those of members
    /// on other homeservers), and even with no call at all. The app does that itself, through
    /// its own SFU only (`watch`, Calls.swift). Done before any connection is made.
    static func takeOver() {
        BroadcastManager.shared.shouldPublishTrack = false
    }

    /// Shows iOS's "Screen Broadcast" picker with the extension chosen in it: the user starts
    /// the broadcast there, or does not. Nothing is said of what they chose; a broadcast that
    /// begins is told through `watch`.
    ///
    /// The picker is a button of iOS's own (`RPSystemBroadcastPickerView`) that only opens
    /// when touched, and is drawn as iOS draws it: one is made here, not shown, and its button
    /// touched, as LiveKit's library does (`BroadcastManager.requestActivation`), so that the
    /// call's button can look as the others do.
    static func pick() {
        let picker = RPSystemBroadcastPickerView(frame: CGRect(x: 0, y: 0, width: 44, height: 44))
        picker.preferredExtension = extensionId
        picker.showsMicrophoneButton = false
        guard let button = firstButton(in: picker) else {
            return NSLog("smaltino-call: iOS's broadcast picker has no button to touch")
        }
        button.sendActions(for: .touchUpInside)
    }

    private static func firstButton(in view: UIView) -> UIButton? {
        for child in view.subviews {
            if let button = child as? UIButton { return button }
            if let button = firstButton(in: child) { return button }
        }
        return nil
    }

    /// Asks the extension to end its broadcast (nothing happens if there is none). It tells
    /// when it has, through `watch`.
    static func stop() {
        NSLog("smaltino-call: the broadcast of the screen is asked to end")
        BroadcastManager.shared.requestStop()
    }

    /// Tells `heard`, on the main thread, each time a broadcast of the extension's begins
    /// (true) or ends (false), however it was begun or ended: what the extension says, through
    /// iOS (Darwin notifications), as it says it.
    static func watch(_ heard: @escaping @MainActor (Bool) -> Void) -> AnyCancellable {
        takeOver()
        return BroadcastManager.shared.isBroadcastingPublisher
            .dropFirst()
            .removeDuplicates()
            .receive(on: DispatchQueue.main)
            .sink { going in MainActor.assumeIsolated { heard(going) } }
    }
}
