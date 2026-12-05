import Foundation
import UserNotifications

/// The ringtone as a sound file, for the notification of a ring while the app is out of
/// sight: iOS plays a notification's own sound for as long as it lasts (30 s at most). Asked
/// for `.defaultRingtone`, iOS gave a ring the short sound of any message instead (a
/// device, 24 November 2026), likely kept for apps that ring through CallKit.
///
/// Made from `ringtoneTurn`, the same as the app rings with while it is on screen: up to nine
/// turns, 27 seconds, as 16-bit WAV. It is written once into the folder the app and its
/// extension share, under Library/Sounds, where iOS looks for the sounds an app names; the
/// name carries a number, to be raised when the sound changes, so that no device keeps the old.
///
/// No longer than the ring has left: out of sight nothing stops the sound once it plays (the
/// one who called hanging up does not wake the device: their leave comes as no push), and
/// an iPhone rang on after Element X had stopped calling (build 1238, 3 December 2026). A
/// ring with less than 27 seconds left has a sound of as many whole turns as fit, one at
/// least, each in a file of its own.
enum RingSound {
    static let name = "smaltino-ring-1.wav"
    /// 24 kHz is room enough: the highest of the notes' partials is under 4 kHz.
    private static let rate = 24_000.0
    /// The most turns a sound has: 27 seconds, under the 30 that iOS plays at most.
    private static let mostTurns = 9
    /// How long one turn lasts, in seconds (`ringtoneTurn`).
    private static let turnLasts = 3.0

    /// The name of the sound of `turns` turns.
    static func soundName(turns: Int) -> String {
        turns >= mostTurns ? name : "smaltino-ring-1-\(turns)-turns.wav"
    }

    /// How many turns of the ringtone fit in `seconds`: one at least, nine at most.
    static func turns(within seconds: Double) -> Int {
        guard seconds < Double(mostTurns) * turnLasts else { return mostTurns }
        return max(1, Int((seconds / turnLasts).rounded(.down)))
    }

    /// The sound for a ring with `seconds` left, made first where it is not there yet; nil
    /// where it cannot be (no shared folder, or nothing could be written), and the
    /// notification has iOS's.
    static func ready(within seconds: Double = .infinity) -> UNNotificationSound? {
        guard let folder = AppGroup.folder?.appendingPathComponent("Library/Sounds", isDirectory: true) else { return nil }
        let count = turns(within: seconds)
        let named = soundName(turns: count)
        let file = folder.appendingPathComponent(named)
        if !FileManager.default.fileExists(atPath: file.path) {
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                try wav(turns: count).write(to: file, options: .atomic)
            } catch {
                NSLog("smaltino: no ringtone for notifications: \(error.localizedDescription)")
                return nil
            }
        }
        return UNNotificationSound(named: UNNotificationSoundName(named))
    }

    /// `turns` turns of it as a WAV file: mono, 16 bits a sample, little-endian.
    static func wav(turns: Int = mostTurns) -> Data {
        let turn = ringtoneTurn(rate: rate)
        var pcm = Data(capacity: turn.count * turns * 2)
        for _ in 0..<turns {
            for sample in turn {
                let clipped = max(-1, min(1, sample))
                var value = Int16(clipped * Float(Int16.max)).littleEndian
                withUnsafeBytes(of: &value) { pcm.append(contentsOf: $0) }
            }
        }
        var data = Data()
        func put(_ text: String) { data.append(contentsOf: Array(text.utf8)) }
        func put32(_ value: UInt32) { var v = value.littleEndian; withUnsafeBytes(of: &v) { data.append(contentsOf: $0) } }
        func put16(_ value: UInt16) { var v = value.littleEndian; withUnsafeBytes(of: &v) { data.append(contentsOf: $0) } }
        put("RIFF"); put32(UInt32(36 + pcm.count)); put("WAVE")
        put("fmt "); put32(16); put16(1); put16(1)
        put32(UInt32(rate)); put32(UInt32(rate) * 2); put16(2); put16(16)
        put("data"); put32(UInt32(pcm.count))
        data.append(pcm)
        return data
    }
}

/// One turn of the ringtone, as samples at `rate` a second: a chime of four notes rising
/// (E5, G sharp 5, B5 and E6, as bells: struck, then dying away), at 0 and at 0.8 seconds,
/// and quiet after until the three seconds are over. The very same as the web's
/// (`ringtoneTurn`, ringtone.ts), number for number: change one, change both. It was 440
/// and 480 Hz together in a phone's cadence until 2026-11-23, which is what a caller hears
/// while the other side rings, not the sound of being rung.
func ringtoneTurn(rate: Double) -> [Float] {
    let turn = 3.0
    // Where each of the two figures begins, and from one note of a figure to the next.
    let figures = [0.0, 0.8]
    let step = 0.13
    // The notes, as semitones above A (440 Hz).
    let notes = [7.0, 11, 14, 19]
    // What a note is made of: multiples of its pitch, how strong, and in how many seconds
    // each dies away to a third (the higher, the sooner: bright when struck, pure after).
    let partials: [(multiple: Double, strength: Double, decay: Double)] = [(1, 1.0, 0.35), (2, 0.35, 0.15), (3, 0.12, 0.08)]
    // A note comes in over 6 ms, and sounds for 1.4 s at most, fading over its last 0.2 s.
    let attack = 0.006, life = 1.4, fade = 0.2
    // At most a quarter of full scale, where the notes overlap.
    let gain = 0.12
    var samples = [Double](repeating: 0, count: Int((turn * rate).rounded()))
    for start in figures {
        for (index, semitones) in notes.enumerated() {
            let pitch = 440 * pow(2, semitones / 12)
            let onset = start + Double(index) * step
            var at = Int((onset * rate).rounded(.up))
            while at < samples.count {
                let time = Double(at) / rate - onset
                if time >= life { break }
                let shape = min(1, time / attack, (life - time) / fade)
                var sound = 0.0
                for partial in partials {
                    sound += partial.strength * exp(-time / partial.decay) * sin(2 * .pi * partial.multiple * pitch * time)
                }
                samples[at] += gain * shape * sound
                at += 1
            }
        }
    }
    return samples.map { Float($0) }
}
