import AVFoundation
import Foundation
import LiveKit

/// The microphone's stand-in, for a machine that has none: the tests' simulator runs on a
/// Mac without a microphone, where iOS records nothing, and so does the other side of a
/// call that a test plays. LiveKit's audio engine then runs without any device ("manual
/// rendering"), and a steady tone goes out in the microphone's place, as the microphone's
/// track: published, encrypted and sent as a voice would be. What the others say is not
/// played then (nothing is, which a test on someone's Mac wants anyway).
///
/// The app uses it only when started with `--no-microphone`, as for voice messages
/// (Recording.swift).
@MainActor
final class CallTone {
    static let shared = CallTone()

    private var feeding: DispatchSourceTimer?

    /// Has the engine run without a device from now on, and the tone go in.
    func begin() {
        guard feeding == nil else { return }
        do {
            try AudioManager.shared.setManualRenderingMode(true)
        } catch {
            NSLog("smaltino-call: no engine without a device: %@", callSaid(error))
        }
        let tone = Tone()
        let timer = DispatchSource.makeTimerSource(queue: DispatchQueue(label: "net.oele.smaltino.call-tone"))
        // A tenth of a second of it every tenth of a second, as long as the call lasts: the
        // engine takes it once the microphone's track is published, and lets it go before.
        timer.schedule(deadline: .now(), repeating: .milliseconds(100))
        timer.setEventHandler {
            // (Before, there is nothing to take it, and LiveKit says so in its log each time.
            // Its `isEngineRunning` is no guide: with it as a gate, nothing ever went in.)
            if let buffer = tone.next() { AudioManager.shared.mixer.capture(appAudio: buffer) }
        }
        timer.resume()
        feeding = timer
    }

    func end() {
        feeding?.cancel()
        feeding = nil
    }
}

/// A tone of 440 Hz, a tenth of a second at a time, each part going on where the last left off.
private final class Tone: @unchecked Sendable {
    private static let rate = 48_000.0
    private static let frames: AVAudioFrameCount = 4_800
    private let format = AVAudioFormat(standardFormatWithSampleRate: Tone.rate, channels: 1)
    private var phase = 0.0

    func next() -> AVAudioPCMBuffer? {
        guard let format, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: Self.frames),
              let samples = buffer.floatChannelData?[0] else { return nil }
        buffer.frameLength = Self.frames
        let step = 2 * Double.pi * 440 / Self.rate
        for index in 0..<Int(Self.frames) {
            samples[index] = Float(0.25 * sin(phase))
            phase += step
            if phase > 2 * .pi { phase -= 2 * .pi }
        }
        return buffer
    }
}
