import SwiftUI

// For the tests of the call screen (SystemCalls.swift), in a build for testing alone: a note of
// what was said between the app and iOS's call screen, and a stand-in for that screen in a
// simulator, whose iOS has none.

/// What was said between the app and the call screen, each with when and which call: kept with
/// the settings the extension reads too, so that it outlives an app that iOS started for a ring
/// and ended again. A test reads it from the app (`call-screen-told`, started with
/// `--tell-notifications`), as `SECONDS WHAT CALL`, separated by " ¶ ", the seconds since the
/// epoch. In a build that is not for testing: nothing.
enum CallScreenLog {
    static func note(_ what: String, _ id: UUID?) {
        #if DEBUG
        NSLog("smaltino-ring: call screen: %@ %@", what, id?.uuidString ?? "-")
        let line = String(format: "%.2f %@ %@", Date().timeIntervalSince1970, what, id.map { String($0.uuidString.prefix(8)) } ?? "-")
        kept.set(Array((kept.stringArray(forKey: key) ?? []).suffix(79)) + [line], forKey: key)
        #endif
    }

    #if DEBUG
    private static let key = "call-screen-told"
    private static var kept: UserDefaults { AppGroup.defaults ?? .standard }
    static var lines: [String] { kept.stringArray(forKey: key) ?? [] }
    static func forget() { kept.removeObject(forKey: key) }
    #endif
}

#if DEBUG
struct CallScreenToldLabel: View {
    @State private var told = ""

    var body: some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(told.isEmpty ? "none" : told)
            .accessibilityIdentifier("call-screen-told")
            .task {
                while !Task.isCancelled {
                    told = CallScreenLog.lines.joined(separator: " ¶ ")
                    try? await Task.sleep(for: .milliseconds(500))
                }
            }
    }
}

/// iOS's call screen as the tests in a simulator play it: started with
/// `--call-screen-stand-in DOES`, where DOES is what the user does on it, separated by commas,
/// each `WHAT@SECONDS` after the ring came or the call was begun (`answer`, `decline`, `end`,
/// `mute`, `unmute`, `hold`, `unhold`), or what iOS does: `refuse` (it does not take the ring or
/// the call), `quiet` (a Focus keeps the ring quiet), `soundless` (it never gives the sound). Or
/// `-` for nothing.
///
/// `--call-screen-ring WHEN ACCOUNT ROOM EVENT CALLER SECONDS` with it hands the app a ring, as
/// the extension does, which lasts that long: `start` as the app starts (what iOS starts it
/// for), `away` a second after it is no longer active, `front` three seconds after the start,
/// without iOS asking for a call to be told of.
@MainActor
final class StandInCallScreen: SystemCallScreen {
    private let does: [(what: String, after: Double)]

    static func asked() -> StandInCallScreen? {
        guard let does = argument("--call-screen-stand-in", 1)?.first else { return nil }
        // (As on a device: not in China.)
        guard CallHandOver.allowed(in: Locale.current.region?.identifier) else {
            CallScreenLog.note("not in this region", nil)
            return nil
        }
        return StandInCallScreen(does)
    }

    private static func argument(_ name: String, _ count: Int) -> [String]? {
        let arguments = ProcessInfo.processInfo.arguments
        guard let at = arguments.firstIndex(of: name), at + count < arguments.count else { return nil }
        return Array(arguments[(at + 1)...(at + count)])
    }

    private init(_ does: String) {
        self.does = does.split(separator: ",").map {
            let parts = $0.split(separator: "@")
            return (String(parts[0]), parts.count > 1 ? Double(parts[1]) ?? 0 : 0)
        }
    }

    private var waiting: NSObjectProtocol?

    /// The ring the test asked for.
    func begin() {
        guard let ring = Self.argument("--call-screen-ring", 6) else { return }
        let payload: [AnyHashable: Any] = [
            "room_id": ring[2], "event_id": ring[3], "account": ring[1], "who": ring[4],
            "words": t("{name} is calling", ["name": ring[4]]),
            "until": NSNumber(value: (Date().timeIntervalSince1970 + (Double(ring[5]) ?? 30)) * 1000),
        ]
        func come(must: Bool) {
            CallScreenLog.note("push\(must ? "" : " (in front)")", nil)
            SystemCalls.shared.came(payload, must: must) { CallScreenLog.note("push done", nil) }
        }
        switch ring[0] {
        case "front":
            Task {
                try? await Task.sleep(for: .seconds(3))
                come(must: false)
            }
        case "away":
            waiting = NotificationCenter.default.addObserver(
                forName: UIApplication.willResignActiveNotification, object: nil, queue: .main
            ) { [self] _ in
                MainActor.assumeIsolated {
                    if let waiting { NotificationCenter.default.removeObserver(waiting) }
                    waiting = nil
                    let time = AskedTime("a stand-in's ring")
                    Task {
                        try? await Task.sleep(for: .seconds(1))
                        come(must: true)
                        time.done()
                    }
                }
            }
        default:
            // (Once the app's start is over: `SystemCalls` is what begins this.)
            Task { come(must: true) }
        }
    }

    private func has(_ what: String) -> Bool { does.contains { $0.what == what } }

    private var on: Set<UUID> = []

    /// What the user does, from now on.
    private func play(_ id: UUID) {
        on.insert(id)
        for (what, after) in does {
            Task {
                try? await Task.sleep(for: .seconds(after))
                guard on.contains(id) else { return }
                let calls = SystemCalls.shared
                switch what {
                case "answer":
                    CallScreenLog.note("user answers", id)
                    calls.answer(id) { [self] joined in
                        CallScreenLog.note(joined ? "answer fulfilled" : "answer failed", id)
                        if joined { sound() }
                    }
                case "decline", "end":
                    CallScreenLog.note("user ends", id)
                    on.remove(id)
                    calls.end(id)
                case "mute", "unmute":
                    CallScreenLog.note("user \(what)s", id)
                    calls.mute(id, what == "mute")
                case "hold":
                    CallScreenLog.note("held", id)
                    calls.hold(id, true)
                    CallAudio.ended()
                case "unhold":
                    CallScreenLog.note("taken up", id)
                    calls.hold(id, false)
                    sound()
                default: break
                }
            }
        }
    }

    private func sound() {
        guard !has("soundless") else { return }
        Task {
            try? await Task.sleep(for: .milliseconds(300))
            CallScreenLog.note("sound on", nil)
            CallAudio.began()
        }
    }

    func ring(_ id: UUID, from who: String, taken: @escaping @MainActor (SystemCallRefused?) -> Void) {
        CallScreenLog.note("ring \(who)", id)
        Task {
            if has("refuse") { return taken(.other("as the test wants it")) }
            if has("quiet") { return taken(.quiet) }
            CallScreenLog.note("ringing", id)
            taken(nil)
            play(id)
        }
    }

    func over(_ id: UUID, _ why: SystemCallEnd) {
        on.remove(id)
        CallScreenLog.note("over \(why.rawValue)", id)
    }

    func begin(_ id: UUID, with who: String) async throws {
        CallScreenLog.note("begin \(who)", id)
        if has("refuse") { throw SystemCallRefused.other("as the test wants it") }
        play(id)
        sound()
    }

    func connected(_ id: UUID) { CallScreenLog.note("connected", id) }

    func leave(_ id: UUID) async throws {
        on.remove(id)
        CallScreenLog.note("leave", id)
        SystemCalls.shared.end(id)
    }

    func mute(_ id: UUID, _ muted: Bool) async throws {
        CallScreenLog.note(muted ? "mute" : "unmute", id)
        SystemCalls.shared.mute(id, muted)
    }
}
#endif
