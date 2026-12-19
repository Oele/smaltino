import AVFoundation

/// iOS's audio session, set up for what the app plays or records away from the screen's
/// thread. Setting its category and making it active wait on iOS's audio server: on the
/// main thread that holds the screen up for as long as it takes, and iOS warns of it ("This
/// method can lead to UI unresponsiveness", AVAudioSession Hang Risk). All the app's own
/// changes to the session go through one queue, in the order they were asked for: a sound
/// played (Sounds.swift), a voice message recorded (Recording.swift), the ringtone
/// (Ringing.swift). iOS's player makes the session active itself as it gets ready to play,
/// which Sounds.swift has it do away from the screen's thread too. A call's sound is the
/// call's (CallSession.swift), which none of these touch while it goes on.
enum SoundSession {
    /// Where the session is changed, one change after the other.
    static let queue = DispatchQueue(label: "net.oele.smaltino.sound-session", qos: .userInitiated)

    /// Sets the session to `category` and makes it active; returns once it is. Throws what
    /// iOS said where it would not.
    static func activate(_ category: AVAudioSession.Category,
                         options: AVAudioSession.CategoryOptions = []) async throws {
        try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, any Error>) in
            queue.async {
                do {
                    let session = AVAudioSession.sharedInstance()
                    try session.setCategory(category, options: options)
                    try session.setActive(true)
                    done.resume()
                } catch {
                    done.resume(throwing: error)
                }
            }
        }
    }
}
