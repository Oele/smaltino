import Foundation

/// What was written in a conversation and not sent: kept on this device, for each
/// conversation by itself, so that it is there again when the conversation is opened
/// again, also after a new start of the app. Signing out removes all of it. As on Android
/// (ui/Drafts.kt). The words: the files and stickers laid ready beside them are kept by
/// `LaidReady` (LaidReady.swift).
///
/// Kept in a file of their own in Application Support (`place`), which the device's backups
/// leave out and which is shut while the device is locked (complete file protection): not in
/// the settings, where they were until December 2026, which iOS backs up as they are (the
/// security sweep of that month). A draft that an earlier build kept there is moved here the
/// first time the drafts are read, and taken from there. What cannot be read while the device
/// is locked is not written over either.
enum Drafts {
    /// Where builds before December 2026 kept them, in the settings.
    private static let key = "drafts"
    private static let namedKey = "draft-mentions"

    /// The file they are kept in.
    static let place = URL.applicationSupportDirectory.appending(path: "draft-words.json")

    /// The words of each conversation's draft, and the people named in them, by
    /// "USER ROOM".
    private struct Kept: Codable {
        var words: [String: String] = [:]
        var mentions: [String: [[String: String]]] = [:]
    }

    /// What is kept, read once a run (the app's screens ask from the main thread, the
    /// extension never).
    nonisolated(unsafe) private static var read: Kept?
    private static let lock = NSLock()

    /// What is kept; nil while the file cannot be read (the device is locked).
    private static func kept() -> Kept? {
        if let read { return read }
        #if DEBUG
        _ = ToldForTests.oldDraftPut
        #endif
        var found = Kept()
        if FileManager.default.fileExists(atPath: place.path) {
            guard let data = try? Data(contentsOf: place) else { return nil }
            // (What cannot be made sense of is no draft.)
            found = (try? JSONDecoder().decode(Kept.self, from: data)) ?? Kept()
        }
        // Kept in the settings by an earlier build: moved here, the newer kept where both have one.
        let defaults = UserDefaults.standard
        let words = defaults.dictionary(forKey: key) as? [String: String] ?? [:]
        let named = defaults.dictionary(forKey: namedKey) as? [String: [[String: String]]] ?? [:]
        if !words.isEmpty || !named.isEmpty || defaults.object(forKey: key) != nil || defaults.object(forKey: namedKey) != nil {
            found.words.merge(words) { here, _ in here }
            found.mentions.merge(named) { here, _ in here }
            guard write(found) else { return nil }
            defaults.removeObject(forKey: key)
            defaults.removeObject(forKey: namedKey)
        }
        read = found
        return found
    }

    /// Writes what is kept, shut while the device is locked and left out of its backups.
    @discardableResult
    private static func write(_ kept: Kept) -> Bool {
        do {
            try FileManager.default.createDirectory(at: place.deletingLastPathComponent(), withIntermediateDirectories: true)
            try JSONEncoder().encode(kept).write(to: place, options: [.atomic, .completeFileProtection])
            // (On the file as it is now: one written whole takes the place of the one before.)
            var notBackedUp = URLResourceValues()
            notBackedUp.isExcludedFromBackup = true
            var marked = place
            try marked.setResourceValues(notBackedUp)
            return true
        } catch {
            return false
        }
    }

    /// Changes what is kept, where it can be read now.
    private static func change(_ how: (inout Kept) -> Bool) {
        lock.withLock {
            guard var now = kept() else { return }
            guard how(&now) else { return }
            if write(now) { read = now }
        }
    }

    static func of(_ roomId: String, for userId: String) -> String {
        lock.withLock { kept()?.words["\(userId) \(roomId)"] } ?? ""
    }

    static func keep(_ words: String, in roomId: String, for userId: String) {
        let name = "\(userId) \(roomId)"
        change { kept in
            guard words != kept.words[name] ?? "" else { return false }
            kept.words[name] = words.trimmed.isEmpty ? nil : words
            return true
        }
    }

    /// The people named in what was written, as they were chosen from those offered: kept
    /// with the words, so that a name in the box is still a mention when the conversation is
    /// opened again. As on Android (Drafts.mentions).
    static func mentions(of roomId: String, for userId: String) -> [Mention] {
        let named = lock.withLock { kept()?.mentions["\(userId) \(roomId)"] } ?? []
        return named.compactMap { one in
            guard let user = one["user"], let text = one["text"] else { return nil }
            return Mention(userId: user, text: text)
        }
    }

    static func keep(_ mentions: [Mention], in roomId: String, for userId: String) {
        let name = "\(userId) \(roomId)"
        let now = mentions.isEmpty ? nil : mentions.map { ["user": $0.userId, "text": $0.text] }
        change { kept in
            guard kept.mentions[name] != now else { return false }
            kept.mentions[name] = now
            return true
        }
    }

    /// Forgets every draft: nobody is signed in any more.
    static func forget() {
        lock.withLock {
            UserDefaults.standard.removeObject(forKey: key)
            UserDefaults.standard.removeObject(forKey: namedKey)
            try? FileManager.default.removeItem(at: place)
            read = nil
        }
    }
}
