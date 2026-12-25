import AVFoundation
import SwiftUI

/// How many values of loudness go out with a voice message at most.
private let loudnessValues = 100

/// A voice message while it is being recorded: `start` begins, `sample` is called a few
/// times a second, and `finish` or `cancel` ends it. As on Android (ui/Recording.kt).
///
/// Recorded as Opus, which iOS encodes itself, into a file of iOS's own kind; the core
/// then puts the packets into the Ogg file that other Matrix apps record and play
/// (`voiceMessage`, crates/smaltino-sound).
@MainActor
final class Recording {
    /// The recorder; none where the tests stand in for the microphone (`standIn`).
    private let recorder: AVAudioRecorder?
    private let file: URL
    private let began = Date()
    private var loudness: [Float] = []

    private init(recorder: AVAudioRecorder?, file: URL) {
        self.recorder = recorder
        self.file = file
    }

    /// How long it has been recording, in seconds.
    var length: TimeInterval { recorder?.currentTime ?? Date().timeIntervalSince(began) }

    /// What iOS is asked to record: as Android records a voice message, Opus, one channel,
    /// 32 kbit/s.
    private static let asked: [String: Any] = [
        AVFormatIDKey: kAudioFormatOpus,
        AVSampleRateKey: 48_000,
        AVNumberOfChannelsKey: 1,
        AVEncoderBitRateKey: 32_000,
    ]

    /// Whether the user lets the app hear the microphone; iOS asks them the first time.
    static func allowed() async -> Bool {
        await AVAudioApplication.requestRecordPermission()
    }

    /// Begins to record from the microphone, which the user must have allowed, and which
    /// a call that is going on has for itself (Calls.swift). The audio session is set up for
    /// it first, away from the screen's thread (SoundSession.swift).
    static func start() async throws -> Recording {
        if Calls.shared.going { throw RecordingError.inCall }
        #if DEBUG
        let began = ContinuousClock.now
        #endif
        try await SoundSession.activate(.playAndRecord, options: [.defaultToSpeaker])
        #if DEBUG
        ToldForTests.note("record-session", since: began)
        #endif
        let file = FileManager.default.temporaryDirectory.appending(path: "recording.caf")
        try? FileManager.default.removeItem(at: file)
        #if DEBUG
        // The tests' simulator is on a Mac without a microphone: see `standIn`.
        if ProcessInfo.processInfo.arguments.contains("--no-microphone") { return Recording(recorder: nil, file: file) }
        #endif
        let recorder = try AVAudioRecorder(url: file, settings: asked)
        recorder.isMeteringEnabled = true
        guard recorder.record() else { throw RecordingError.noMicrophone }
        return Recording(recorder: recorder, file: file)
    }

    /// Notes how loud it was since the last time this was called.
    func sample() {
        guard let recorder else {
            loudness.append(0.25)
            return
        }
        recorder.updateMeters()
        // In decibels below as loud as can be: 0 is that, -160 silence.
        let loudest = pow(10, recorder.peakPower(forChannel: 0) / 20)
        loudness.append(max(0, min(1, loudest)))
    }

    /// Ends the recording and returns it, to be listened to and sent. With the sound as iOS
    /// recorded it: iOS before 18.4 cannot play the Ogg file that goes to the room.
    func finish() throws -> Picked {
        if let recorder {
            recorder.stop()
        } else {
            #if DEBUG
            try Self.standIn(for: length, into: file)
            #endif
        }
        defer { try? FileManager.default.removeItem(at: file) }
        let recorded = try Data(contentsOf: file)
        let message = try voiceMessage(recording: recorded)
        // (The core writes nothing but the sound and its own name; stripped as every sound sent.)
        let voice = Attachment(filename: "Voice message.ogg", mime: "audio/ogg", bytes: MediaMetadata.withoutMetadata(message.ogg),
                               width: nil, height: nil,
                               duration: message.millis, caption: nil, thumbnail: nil, voice: evenedOut(loudness))
        return Picked(attachment: voice, preview: nil, recorded: recorded)
    }

    /// Ends the recording and throws it away.
    func cancel() {
        recorder?.stop()
        try? FileManager.default.removeItem(at: file)
    }

    #if DEBUG
    /// For the tests, on a machine with no microphone at all: a tone as long as the
    /// recording was, written as iOS writes a recording (its own Opus encoder, its own kind
    /// of file), so that all but the microphone itself is as it is on a phone.
    private static func standIn(for seconds: TimeInterval, into file: URL) throws {
        let writer = try AVAudioFile(forWriting: file, settings: asked, commonFormat: .pcmFormatFloat32, interleaved: false)
        let frames = AVAudioFrameCount(max(0, seconds) * 48_000)
        guard frames > 0, let tone = AVAudioPCMBuffer(pcmFormat: writer.processingFormat, frameCapacity: frames),
              let samples = tone.floatChannelData?[0] else { return }
        tone.frameLength = frames
        for index in 0..<Int(frames) {
            samples[index] = 0.25 * sin(Float(index) * 2 * .pi * 440 / 48_000)
        }
        try writer.write(from: tone)
    }
    #endif
}

/// What ends a recording by itself, for it to be listened to: a call, of this app or
/// another, and the app going out of sight. While it goes on the screen stays on.
struct EndsRecording: ViewModifier {
    let going: Bool
    let end: () -> Void
    @State private var stayedOn: Bool?

    func body(content: Content) -> some View {
        content
            .onChange(of: Calls.shared.going) { _, inCall in if inCall && going { end() } }
            .onReceive(NotificationCenter.default.publisher(for: UIApplication.didEnterBackgroundNotification)) { _ in
                if going { end() }
            }
            .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification).receive(on: DispatchQueue.main)) { told in
                let kind = (told.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
                if going && kind == .began { end() }
            }
            .onChange(of: going) { _, on in stayOn(on) }
            .onDisappear { stayOn(false) }
    }

    private func stayOn(_ on: Bool) {
        if on, stayedOn == nil {
            stayedOn = UIApplication.shared.isIdleTimerDisabled
            UIApplication.shared.isIdleTimerDisabled = true
        } else if !on, let before = stayedOn {
            UIApplication.shared.isIdleTimerDisabled = before
            stayedOn = nil
        }
    }
}

enum RecordingError: Error {
    case noMicrophone
    case inCall
}

/// At most a hundred values of loudness, each the loudest of its stretch.
private func evenedOut(_ loudness: [Float]) -> [Float] {
    guard loudness.count > loudnessValues else { return loudness }
    return (0..<loudnessValues).map { index in
        let from = index * loudness.count / loudnessValues
        let upto = max(from + 1, (index + 1) * loudness.count / loudnessValues)
        return loudness[from..<min(upto, loudness.count)].max() ?? 0
    }
}
