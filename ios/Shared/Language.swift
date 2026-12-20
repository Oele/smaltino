import Foundation
import Observation

/// The app in the user's language. Every text is written in English where it is used and
/// looked up here by that wording: `t("Leave")`, or with what varies in braces,
/// `t("{n} replies", ["n": n])`. A language that has no word for a text shows the English.
///
/// The tables are the web client's (web/src/i18n, taken into the app by the project), as
/// they are on Android, and scripts/check-i18n.py fails the check when a text that is used
/// has no translation.
///
/// The app's extension for notifications speaks through this too (the project takes the
/// tables into it as well), for the words of a notification.
enum Language {
    /// The languages there are, each by its own name.
    static let all = [("en", "English"), ("nl", "Nederlands"), ("es", "Español")]

    private static let key = "language"

    /// Where the choice is kept: in the settings the app shares with its extension for
    /// notifications (`AppGroup`), which words a notification in the same language; in the
    /// app's own where a build has no shared ones. What an earlier build kept in the app's
    /// own (every build before 2026-11-22) is carried over the first time this is asked,
    /// and taken from there once it is read back from the shared ones.
    private static let kept: UserDefaults = {
        guard let shared = AppGroup.defaults else { return .standard }
        let own = UserDefaults.standard
        if let before = own.string(forKey: key) {
            // (One that is there already is the newer.)
            if shared.string(forKey: key) == nil { shared.set(before, forKey: key) }
            if shared.string(forKey: key) != nil { own.removeObject(forKey: key) }
        }
        return shared
    }()

    /// The language the user chose here, if they chose one.
    static var chosen: String? {
        kept.string(forKey: key).flatMap { code in all.contains { $0.0 == code } ? code : nil }
    }

    /// The language the app speaks: the one chosen, else the device's first that the app
    /// has, else English.
    static var current: String { spoken.code }

    /// Chooses a language, or with nil goes back to the device's. An app here cannot start
    /// itself again, as Android's does for this: every screen that shows a text is drawn
    /// again in the new language instead (see `Spoken`).
    static func choose(_ code: String?) {
        if let code {
            kept.set(code, forKey: key)
        } else {
            kept.removeObject(forKey: key)
        }
        spoken.read()
    }

    /// Told each table as it is read, the one read already at once: the app hands it to the
    /// core, which says some things itself (why something could not be done) and looks them
    /// up in it (crates/smaltino-core/src/words.rs). The extension has no core to tell.
    nonisolated(unsafe) static var heard: (([String: String]) -> Void)? {
        didSet { heard?(spoken.words) }
    }

    /// Looks at the choice again, and reads the other table if it changed: for the
    /// extension, a process that may live on from one notification to the next while the
    /// app, another process, is where the language is chosen.
    static func follow() {
        if wanted != spoken.code { spoken.read() }
    }

    #if DEBUG
    /// For the tests, which start from nothing: no language chosen, in the shared settings
    /// or in the app's own (asked of iOS itself, as the stores are in `Account.init`: a
    /// test that plays an earlier build knows of no shared ones).
    static func forget() {
        UserDefaults.standard.removeObject(forKey: key)
        UserDefaults(suiteName: AppGroup.group)?.removeObject(forKey: key)
        spoken.read()
    }
    #endif

    /// The language to speak, as things are now.
    fileprivate static var wanted: String {
        if let chosen { return chosen }
        for wanted in Locale.preferredLanguages {
            let code = Locale(identifier: wanted).language.languageCode?.identifier ?? ""
            if all.contains(where: { $0.0 == code }) { return code }
        }
        return "en"
    }

    fileprivate static let spoken = Spoken()
}

/// The language spoken now, with its table. Every text asks here for its words (`t`), and
/// so whatever was drawn with a text in it depends on this, and is drawn again when another
/// language is chosen. Texts are also asked for away from the main thread, hence the lock.
private final class Spoken: Observable, @unchecked Sendable {
    private let registrar = ObservationRegistrar()
    private let lock = NSLock()
    private var spoken = "en"
    private var table: [String: String] = [:]

    /// What stands for the language to whoever depends on it.
    private var language: Int { 0 }

    init() { read() }

    var code: String {
        registrar.access(self, keyPath: \.language)
        return lock.withLock { spoken }
    }

    func word(_ text: String) -> String {
        registrar.access(self, keyPath: \.language)
        return lock.withLock { table[text] } ?? text
    }

    /// The whole table: empty for English.
    var words: [String: String] { lock.withLock { table } }

    /// Reads the table of the language to speak, and has every text drawn again.
    func read() {
        let code = Language.wanted
        var words: [String: String] = [:]
        if code != "en", let url = Bundle.main.url(forResource: code, withExtension: "json"),
           let data = try? Data(contentsOf: url),
           let read = try? JSONDecoder().decode([String: String].self, from: data) {
            words = read
        }
        registrar.withMutation(of: self, keyPath: \.language) {
            lock.withLock {
                spoken = code
                table = words
            }
        }
        Language.heard?(words)
    }
}

/// A text in the user's language, with `{name}` in it replaced by the value given for `name`.
/// All in one pass along the text: a value is never looked into again, so a name that holds
/// `{room}` is those words, not the room's name. A value of words that could turn the
/// sentence around it (right-to-left letters, or the marks that set a direction) stands in
/// an isolate of its own (FSI … PDI): a name keeps to itself, and the app's own words keep
/// their order around it. As on Android and the web (Language.kt, i18n.ts).
func t(_ text: String, _ values: [String: Any] = [:]) -> String {
    let said = Language.spoken.word(text)
    guard !values.isEmpty else { return said }
    var out = ""
    var rest = said[...]
    while let open = rest.firstIndex(of: "{") {
        out += rest[..<open]
        let after = rest.index(after: open)
        if let close = rest[after...].firstIndex(of: "}"), let value = values[String(rest[after..<close])] {
            out += isolated(value)
            rest = rest[rest.index(after: close)...]
        } else {
            out += "{"
            rest = rest[after...]
        }
    }
    return out + rest
}

/// A value as it goes into a sentence: in an isolate where its words could turn the sentence
/// around it; numbers, and any other words, as they are.
func isolated(_ value: Any) -> String {
    let words = "\(value)"
    guard value is String || value is Substring, words.unicodeScalars.contains(where: turnsWords) else { return words }
    return "\u{2068}\(words)\u{2069}"
}

/// Whether `scalar` is a letter written from right to left, or a mark that sets a direction.
private func turnsWords(_ scalar: Unicode.Scalar) -> Bool {
    switch scalar.value {
    case 0x0590...0x08FF, 0xFB1D...0xFDFF, 0xFE70...0xFEFF, 0x10800...0x10FFF, 0x1E800...0x1EFFF: true
    case 0x061C, 0x200E, 0x200F, 0x202A...0x202E, 0x2066...0x2069: true
    default: false
    }
}
