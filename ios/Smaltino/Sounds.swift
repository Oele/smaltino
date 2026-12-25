import AVFoundation
import Observation
import SwiftUI

/// The sound of messages, voice messages among them. One is in the player at a time: it
/// plays, or waits paused where it was, until another is played or the room is left. As on
/// Android (ui/Sounds.kt).
///
/// iOS's own player plays what it knows as it is. A voice message is Opus in an Ogg file,
/// which that player refuses while iOS's file reader takes it (from iOS 18.4 on): such a
/// sound is read into plain samples first, and those are played. Where the reader does not
/// take it either, the sound cannot be played here, and that is said.
@Observable @MainActor
final class Sounds: NSObject, AVAudioPlayerDelegate {
    static let shared = Sounds()

    /// The speeds a voice message can play at, in the order a touch goes through them.
    static let speeds: [Float] = [1, 1.5, 2, 0.5]
    private static let speedKey = "voiceSpeed"

    /// The sound in the player, by what it is fetched with; nil when there is none.
    private(set) var current: String?
    /// Two requests for the same file may straddle another track or leaving the room.
    private var loading: (source: String, id: UUID)?
    var readying: String? { loading?.source }
    private(set) var isPlaying = false
    /// How far it has played, and how long it is, in seconds.
    private(set) var position: TimeInterval = 0
    private(set) var length: TimeInterval = 0
    /// The speed voice messages play at, kept across starts.
    private(set) var speed: Float = {
        let kept = UserDefaults.standard.float(forKey: speedKey)
        return speeds.contains(kept) ? kept : 1
    }()

    @ObservationIgnored private var player: AVAudioPlayer?
    @ObservationIgnored private var ticking: Timer?
    /// Every request of the player, counted: a touch on play or pause, another sound, the
    /// room left. A sound that waits for the audio session plays only if none came since.
    @ObservationIgnored private var asked = 0

    /// Plays the sound, or pauses it if it is the one playing. Returns what went wrong, in
    /// words for the user, if something did.
    func toggle(_ session: Session, source: String, filename: String, voice: Bool) async -> String? {
        #if DEBUG
        let touched = ContinuousClock.now
        defer { if isPlaying && current == source { ToldForTests.note("sound-start", since: touched) } }
        #endif
        asked += 1
        if current == source, let player {
            if player.isPlaying { pause() } else { return await play(player) }
            return nil
        }
        stop()
        // The audio session gets ready while the sound is fetched and read: it takes a
        // moment of its own, which then adds nothing to the wait for the sound.
        let sessionReady = readySession()
        let id = UUID()
        loading = (source, id)
        defer { if loading?.id == id { loading = nil } }
        let fetched = await session.file(source, named: filename)
        guard loading?.id == id else { return nil }
        guard let fetched else { return t("That sound could not be fetched.") }
        // Reading a long sound into samples takes a moment, and so does getting the player
        // ready, which makes the audio session active: not on the screen's thread.
        let prepared = await Task.detached { Self.prepared(fetched) }.value
        guard loading?.id == id else { return nil }
        guard let player = prepared?.player else { return t("That sound could not be played.") }
        player.delegate = self
        player.enableRate = true
        player.rate = voice ? speed : 1
        self.player = player
        current = source
        length = player.duration.isFinite ? max(0, player.duration) : 0
        position = 0
        #if DEBUG
        ToldForTests.note("sound-ready", since: touched)
        #endif
        return await play(player, ready: sessionReady)
    }

    /// The same for a voice message recorded here and not sent yet, whose sound is at hand:
    /// played as it was said, whatever speed voice messages play at.
    func toggle(_ voice: Picked) async -> String? {
        let source = Self.source(of: voice)
        asked += 1
        if current == source, let player {
            if player.isPlaying { pause() } else { return await play(player) }
            return nil
        }
        stop()
        let sessionReady = readySession()
        let sound = voice.recorded ?? voice.attachment.bytes
        loading = (source, voice.id)
        defer { if loading?.id == voice.id { loading = nil } }
        let prepared = await Task.detached { () -> Prepared? in
            guard let player = try? AVAudioPlayer(data: sound), player.prepareToPlay() else { return nil }
            return Prepared(player: player)
        }.value
        guard loading?.id == voice.id else { return nil }
        guard let player = prepared?.player else { return t("That sound could not be played.") }
        player.delegate = self
        self.player = player
        current = source
        length = player.duration.isFinite ? max(0, player.duration) : 0
        position = 0
        return await play(player, ready: sessionReady)
    }

    /// What a voice message recorded here and not sent yet is called in the player.
    static func source(of voice: Picked) -> String { "recorded here \(voice.id)" }

    /// Lets go of a voice message recorded here, if it is what plays or gets ready to.
    func stop(_ voice: Picked) {
        if current == Self.source(of: voice) || readying == Self.source(of: voice) { stop() }
    }

    /// Sets up the audio session for playing, away from the screen's thread
    /// (SoundSession.swift): heard with the ring switch off too, as a voice message is meant
    /// to be. During a call nothing: its sound is as the call set it (Calls.swift), which
    /// this must not undo.
    private func readySession() -> Task<Void, Never> {
        let inCall = Calls.shared.going
        return Task {
            guard !inCall else { return }
            #if DEBUG
            let began = ContinuousClock.now
            defer { ToldForTests.note("sound-session", since: began) }
            #endif
            do {
                try await SoundSession.activate(.playback)
            } catch {
                NSLog("smaltino-sound: the audio session is not ready: \(error)")
            }
        }
    }

    /// Plays the sound in the player once the audio session is ready (`ready`, else set up
    /// now); not if the user asked for something else meanwhile.
    private func play(_ player: AVAudioPlayer, ready: Task<Void, Never>? = nil) async -> String? {
        let mine = asked
        await (ready ?? readySession()).value
        guard asked == mine, self.player === player else { return nil }
        if length > 0 && position >= length {
            player.currentTime = 0
            position = 0
        }
        #if DEBUG
        // For the tests: played as ever, and not heard. A simulator's sound comes out of
        // the speaker of the Mac it runs on.
        if ProcessInfo.processInfo.arguments.contains("--mute") { player.volume = 0 }
        #endif
        guard player.play() else {
            stop()
            return t("That sound could not be played.")
        }
        isPlaying = true
        ticking?.invalidate()
        ticking = Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, let player = self.player else { return }
                self.position = player.currentTime
            }
        }
        return nil
    }

    func pause() {
        asked += 1
        player?.pause()
        isPlaying = false
        ticking?.invalidate()
        position = player?.currentTime ?? 0
    }

    /// Lets go of what is in the player: the room is left, or another sound is asked for.
    func stop() {
        asked += 1
        loading = nil
        ticking?.invalidate()
        player?.stop()
        player = nil
        current = nil
        isPlaying = false
        position = 0
        length = 0
    }

    /// Moves to a place in the sound, from 0 (its start) to 1 (its end).
    func seek(_ source: String, to place: Double) {
        guard current == source, let player, length > 0, place.isFinite else { return }
        player.currentTime = max(0, min(1, place)) * length
        position = player.currentTime
    }

    /// The next of the speeds, for voice messages from now on.
    func nextSpeed() {
        let at = Self.speeds.firstIndex(of: speed) ?? 0
        speed = Self.speeds[(at + 1) % Self.speeds.count]
        UserDefaults.standard.set(speed, forKey: Self.speedKey)
        if current?.hasPrefix("recorded here ") != true { player?.rate = speed }
    }

    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        Task { @MainActor in
            guard self.player === player else { return }
            self.ticking?.invalidate()
            self.isPlaying = false
            self.position = 0
            player.currentTime = 0
        }
    }

    /// A player, ready, handed from the task that made it to the screen's thread.
    private struct Prepared: @unchecked Sendable {
        let player: AVAudioPlayer
    }

    /// iOS's player, ready to play the sound in `file`: the file itself where the player
    /// takes it, else its samples, read by iOS's file reader and written beside it.
    nonisolated private static func prepared(_ file: URL) -> Prepared? {
        if let player = try? AVAudioPlayer(contentsOf: file), player.prepareToPlay() { return Prepared(player: player) }
        guard let reader = try? AVAudioFile(forReading: file), reader.length > 0 else { return nil }
        let format = reader.processingFormat
        let plain = file.deletingLastPathComponent().appending(path: "samples.caf")
        do {
            let writer = try AVAudioFile(forWriting: plain, settings: format.settings)
            guard let some = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 1 << 16) else { return nil }
            while reader.framePosition < reader.length {
                try reader.read(into: some)
                if some.frameLength == 0 { break }
                try writer.write(from: some)
            }
        } catch {
            return nil
        }
        // (The writer let go of above: its samples are all in the file.)
        guard let player = try? AVAudioPlayer(contentsOf: plain), player.prepareToPlay() else { return nil }
        return Prepared(player: player)
    }
}

/// A speed as it is written on its button: "1×", "1.5×".
func speedText(_ speed: Float) -> String {
    (speed == speed.rounded() ? String(Int(speed)) : String(speed)) + "×"
}

/// Minutes and seconds, as a player shows them.
func played(_ seconds: TimeInterval) -> String {
    let whole = Int(seconds.rounded(.down))
    return String(format: "%d:%02d", whole / 60, whole % 60)
}

/// A sound in a message. Move through a voice message on its waveform, or through a shared
/// file on the slider below its name. Neither needs fetching until the user presses play.
struct SoundView: View {
    let session: Session
    let source: String
    let filename: String
    /// How long its sender said it is, in milliseconds.
    let duration: UInt64?
    let voice: Bool
    let waveform: [UInt16]
    /// What a long press on it does.
    var held: () -> Void = {}

    @State private var problem: String?

    private var sounds: Sounds { Sounds.shared }
    private var mine: Bool { sounds.current == source }
    private var playing: Bool { mine && sounds.isPlaying }
    /// The sound's length: the player's own once it has the sound, else the sender's word.
    private var length: TimeInterval { mine && sounds.length > 0 ? sounds.length : TimeInterval(duration ?? 0) / 1000 }
    private var canSeek: Bool { mine && sounds.length > 0 }
    private var done: Double { canSeek ? min(1, max(0, sounds.position / sounds.length)) : 0 }
    private var fileTime: String {
        let elapsed = played(mine ? sounds.position : 0)
        let total = length > 0 ? played(length) : "–:––"
        return "\(elapsed) / \(total)"
    }

    /// The native slider handles dragging and VoiceOver. Tapping the track also jumps
    /// straight to that point without having to drag the thumb there.
    private var filePosition: some View {
        GeometryReader { space in
            Slider(value: Binding(get: { done }, set: { sounds.seek(source, to: $0) }))
                .tint(Theme.primary)
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
                .simultaneousGesture(SpatialTapGesture().onEnded { tap in
                    if space.size.width > 0 { sounds.seek(source, to: tap.location.x / space.size.width) }
                })
                .accessibilityLabel(t("Playback position"))
                .accessibilityValue(fileTime)
                .accessibilityIdentifier("sound-position")
                .disabled(!canSeek)
        }
        .frame(minWidth: 120, maxWidth: 260, minHeight: Touch.least, maxHeight: Touch.least)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            HStack(spacing: Space.s) {
                Button {
                    Task { problem = await sounds.toggle(session, source: source, filename: filename, voice: voice) }
                } label: {
                    ZStack {
                        // (Its drawing in the colour that goes on the theme's, as Android's filled
                        // button: white on the dark gold by day, dark on the light gold by night.)
                        Circle().fill(Theme.primary).frame(width: 40, height: 40)
                        if sounds.readying == source {
                            ProgressView().tint(Theme.onPrimary)
                        } else {
                            Image(systemName: playing ? "pause.fill" : "play.fill").foregroundStyle(Theme.onPrimary)
                        }
                    }
                    .accessibilityLabel(playing ? t("Pause") : t("Play"))
                    .touchArea()
                }
                .buttonStyle(.pressed)
                .disabled(sounds.readying == source)
                .accessibilityIdentifier("sound-play")
                if voice {
                    GeometryReader { space in
                        Bars(levels: waveform, played: done)
                            .contentShape(Rectangle())
                            .gesture(DragGesture(minimumDistance: 0).onChanged { touch in
                                if space.size.width > 0 { sounds.seek(source, to: touch.location.x / space.size.width) }
                            })
                    }
                    .frame(minWidth: 120, maxWidth: 220, minHeight: 32, maxHeight: 32)
                    .accessibilityElement()
                    .accessibilityLabel([t("Voice message"), length > 0 ? played(length) : nil].compactMap { $0 }.joined(separator: ", "))
                    .accessibilityIdentifier("voice-bars")
                    if length > 0 {
                        Text(played(mine && sounds.position > 0 ? sounds.position : length))
                            .font(.labelMedium.monospacedDigit())
                            .foregroundStyle(InChat.onSurfaceVariant)
                            .accessibilityIdentifier("sound-time")
                    }
                    Button(speedText(sounds.speed)) { sounds.nextSpeed() }
                        .font(.labelMedium.monospacedDigit())
                        .buttonStyle(.borderedPrimary(on: .message))
                        .accessibilityLabel(t("Playback speed: {speed}", ["speed": speedText(sounds.speed)]))
                        .accessibilityIdentifier("voice-speed")
                } else {
                    VStack(alignment: .leading, spacing: Space.xxs) {
                        Text(filename).lines(2)
                        Text(fileTime)
                            .font(.labelMedium.monospacedDigit())
                            .foregroundStyle(InChat.onSurfaceVariant)
                            .accessibilityIdentifier("sound-time")
                    }
                }
            }
            // A long press on the name still opens the message actions. Holding the
            // slider while choosing a position must not open them over the fingers.
            .contentShape(Rectangle())
            .onLongPressGesture(minimumDuration: 0.4) { held() }
            if !voice { filePosition }
            if let problem {
                // (In its place, small as the sound's own words are; in the error role.)
                Text(problem).font(.bodySmall).foregroundStyle(Theme.error).accessibilityIdentifier("sound-problem")
            }
        }
    }
}

/// A voice message recorded here and not sent yet, in place of the box: played and paused, its
/// loudness filling as it plays, its length, and the two ways on, deleting and sending it. It
/// lies ready in the conversation as a chosen file does (LaidReady.swift), so that it is there
/// again after another conversation, a call, the app lock or a new start of the app.
struct RecordedPreview: View {
    let voice: Picked
    let delete: () -> Void
    let send: () -> Void
    let tell: (String) -> Void
    /// Sending stands where stopping stood: the second of two quick touches must not send.
    @State private var settled = false
    @Environment(\.dynamicTypeSize) private var typeSize

    private var sounds: Sounds { Sounds.shared }

    var body: some View {
        let source = Sounds.source(of: voice)
        let mine = sounds.current == source
        let playing = mine && sounds.isPlaying
        let length = TimeInterval(voice.attachment.duration ?? 0) / 1000
        // (At the largest text the bars and the time have a row of their own.)
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .trailing, spacing: 0)) : AnyLayout(HStackLayout(spacing: Space.s))
        layout {
            HStack(spacing: Space.s) {
                Button {
                    Task { if let problem = await sounds.toggle(voice) { tell(problem) } }
                } label: {
                    ComposerRound(symbol: playing ? "pause.fill" : "play.fill", size: 16)
                        .accessibilityLabel(playing ? t("Pause voice message") : t("Play voice message"))
                }
                .buttonStyle(.pressed)
                .disabled(sounds.readying == source)
                .accessibilityIdentifier("record-play")
                Bars(levels: (voice.attachment.voice ?? []).map { UInt16(max(0, min(1, $0)) * 1024) },
                     played: mine && sounds.length > 0 ? min(1, sounds.position / sounds.length) : 0)
                    .frame(maxWidth: .infinity, minHeight: 32, maxHeight: 32)
                    .accessibilityElement()
                    .accessibilityLabel([t("Voice message"), played(length)].joined(separator: ", "))
                    .accessibilityIdentifier("record-bars")
                Text(played(mine && sounds.position > 0 ? sounds.position : length))
                    .font(.labelMedium.monospacedDigit())
                    .foregroundStyle(InChat.onSurfaceVariant)
                    .accessibilityIdentifier("record-time")
            }
            HStack(spacing: Space.s) {
                Button {
                    sounds.stop(voice)
                    delete()
                } label: {
                    ComposerGlyph(symbol: "trash")
                        .accessibilityLabel(t("Delete recording"))
                }
                .buttonStyle(.pressed)
                .accessibilityIdentifier("record-delete")
                Button {
                    sounds.stop(voice)
                    send()
                } label: {
                    ComposerSend()
                        .accessibilityLabel(t("Send recording"))
                }
                .buttonStyle(.pressed)
                .disabled(!settled)
                .accessibilityIdentifier("record-send")
            }
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
        .task(id: voice.id) {
            settled = false
            try? await Task.sleep(for: .milliseconds(500))
            if !Task.isCancelled { settled = true }
        }
        .onDisappear { sounds.stop(voice) }
    }
}

/// Loudness over time as bars, as many as fit, each the loudest of its stretch: coloured as
/// far as `played` (0 to 1), in the conversation's outline after (iOS's grey at 45% before
/// design step 9, 2:1 on white; the time beside them says how far it played). Without
/// measured loudness, a low even line.
private struct Bars: View {
    let levels: [UInt16]
    let played: Double

    var body: some View {
        Canvas { context, size in
            let step: CGFloat = 4
            let count = max(1, Int(size.width / step))
            for bar in 0..<count {
                // The loudest of the values that fall to this bar.
                var level: CGFloat = 0.08
                if !levels.isEmpty {
                    let from = bar * levels.count / count
                    let upto = max(from + 1, (bar + 1) * levels.count / count)
                    let loudest = levels[from..<min(upto, levels.count)].max() ?? 0
                    level = max(0.08, min(1, CGFloat(loudest) / 1024))
                }
                let height = max(2, size.height * level)
                let box = CGRect(x: CGFloat(bar) * step, y: (size.height - height) / 2, width: step - 1.5, height: height)
                let reached = Double(bar) + 0.5 <= played * Double(count)
                // (Kept as written: the drawing's own geometry, as the web's `.voice .bars`.)
                context.fill(Path(roundedRect: box, cornerRadius: 1),
                             with: .color(reached ? Theme.primary : InChat.outline))
            }
        }
    }
}
