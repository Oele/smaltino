import AVFoundation
import Foundation
import LiveKit

/// Who sets up iOS's audio session for a call: LiveKit's library, as it needs it (as long as
/// nothing else is said), or iOS itself, for a call that is on its own call screen (CallKit;
/// the app's SystemCalls.swift).
///
/// iOS makes the session active for a call on its screen when it is that call's turn, with a
/// priority no app has: over a call that is held, out of sight, on a locked device. Sound begun
/// before that is not heard, or taken away again. So for such a call the library leaves the
/// session alone, and its engine neither plays nor records (`waitForSystem`) until iOS says the
/// session is active (`began`), nor after iOS has taken it away (`ended`): for a call that is
/// over, or held while another goes on.
///
/// All of it on a queue of its own, in the order it was asked for: the library's calls here wait
/// for WebRTC's own thread, which the screen is not to wait for.
enum CallAudio {
    private static let queue = DispatchQueue(label: "net.oele.smaltino.call-audio", qos: .userInitiated)
    /// Whether iOS sets up the session, and whether it has it active (the queue's).
    nonisolated(unsafe) private static var bySystem = false
    nonisolated(unsafe) private static var active = false
    /// Whether the loudspeaker is wanted, from when the session is active on.
    nonisolated(unsafe) private static var speaker = false

    /// Before a call that is on iOS's call screen connects: nothing is played or recorded until
    /// iOS says so. The sound comes from the loudspeaker then, or from where iOS would have it
    /// for a call (the earpiece, a headset).
    static func waitForSystem(speaker wanted: Bool) async {
        await run("the sound left to iOS") {
            bySystem = true
            active = false
            speaker = wanted
            AudioManager.shared.audioSession.isAutomaticConfigurationEnabled = false
            try AudioManager.shared.setEngineAvailability(.none)
            try AVAudioSession.sharedInstance().setCategory(
                .playAndRecord, mode: .voiceChat, options: [.allowBluetoothHFP, .allowBluetoothA2DP, .allowAirPlay])
        }
    }

    /// iOS has made the session active: the call is heard, and hears.
    static func began() {
        queue.async { attempt("the sound begun by iOS") { try begin() } }
    }

    /// iOS has taken the session away.
    static func ended() {
        queue.async {
            guard bySystem else { return }
            active = false
            attempt("the sound ended by iOS") { try AudioManager.shared.setEngineAvailability(.none) }
        }
    }

    /// Where iOS should have made the session active by now, and has not: made active here,
    /// rather than leave the call without a sound.
    static func beginIfNot() {
        queue.async {
            guard bySystem, !active else { return }
            NSLog("smaltino-call: iOS did not begin the sound: begun here")
            attempt("the sound begun here") {
                try AVAudioSession.sharedInstance().setActive(true)
                try begin()
            }
        }
    }

    /// Before a call that iOS's call screen does not have: the library sets up the session again.
    static func own() async {
        await run("the sound the library's") {
            guard bySystem else { return }
            bySystem = false
            active = false
            AudioManager.shared.audioSession.isAutomaticConfigurationEnabled = true
            try AudioManager.shared.setEngineAvailability(.default)
        }
    }

    /// Has the sound come from the loudspeaker, or from where iOS would have it.
    static func speak(_ on: Bool) {
        queue.async {
            speaker = on
            guard active else { return }
            attempt("the loudspeaker") { try AVAudioSession.sharedInstance().overrideOutputAudioPort(on ? .speaker : .none) }
        }
    }

    /// Whether the sound comes from the loudspeaker now, as iOS has it: its call screen has a
    /// button for that too.
    static var onSpeaker: Bool {
        AVAudioSession.sharedInstance().currentRoute.outputs.contains { $0.portType == .builtInSpeaker }
    }

    private static func begin() throws {
        guard bySystem else { return }
        active = true
        let session = AVAudioSession.sharedInstance()
        // (As LiveKit's library asks for, a hint only.)
        try? session.setPreferredIOBufferDuration(0.02)
        if speaker { try? session.overrideOutputAudioPort(.speaker) }
        do {
            try AudioManager.shared.setEngineAvailability(.default)
        } catch {
            // Without leave for the microphone: to listen.
            NSLog("smaltino-call: the call only plays: %@", callSaid(error))
            try AudioManager.shared.setEngineAvailability(AudioEngineAvailability(isInputAvailable: false, isOutputAvailable: true))
        }
    }

    private static func run(_ what: String, _ work: @escaping @Sendable () throws -> Void) async {
        await withCheckedContinuation { done in
            queue.async {
                attempt(what, work)
                done.resume()
            }
        }
    }

    private static func attempt(_ what: String, _ work: () throws -> Void) {
        do {
            try work()
            NSLog("smaltino-call: %@", what)
        } catch {
            NSLog("smaltino-call: %@ failed: %@", what, callSaid(error))
        }
    }
}
