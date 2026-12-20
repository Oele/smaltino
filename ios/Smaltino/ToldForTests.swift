import SwiftUI

/// For the tests (SweepTests, ChatTests), started with `--tell-storage` in a build for testing: what the
/// app keeps where, as an element no one sees, since a test cannot look into the app's
/// folders. Its words: `drafts-in-defaults=N` (drafts in the settings, which iOS backs up),
/// `drafts-file=none` or `drafts-file=backup:excluded|kept,protection:CLASS` (the file the
/// drafts' words are kept in), `tmp-media=N` (the files fetched to be looked at that are still
/// there), `emoji-pixels=N` (the most pixels across of any emoji of someone's own that was
/// decoded), and `reading-in-defaults=N` (the rooms the reading view, which is gone, kept in
/// the settings), separated by "; ". Started otherwise, and in every build that is not for
/// testing: nothing.
///
/// Also for those tests, before anything else is read: `--draft-in-defaults KEY WORDS` puts a
/// draft where builds before December 2026 kept them (the settings: KEY is "USER ROOM"). And
/// with `--edge-values`, over everything: a numbered list that starts at the largest number
/// there is, and a place that may be off by more than the earth is round, drawn as a message
/// and a place are, which the core never gives (it bounds both) but which are not to stop the
/// app should they come from elsewhere.
struct StorageToldForTests: ViewModifier {
    func body(content: Content) -> some View {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--tell-storage") {
            content.overlay(alignment: .topLeading) { StorageToldLabel() }
        } else if ProcessInfo.processInfo.arguments.contains("--edge-values") {
            content.overlay { EdgeValues() }
        } else {
            content
        }
        #else
        content
        #endif
    }
}

#if DEBUG
enum ToldForTests {
    /// The most pixels across of an emoji of someone's own that was decoded.
    nonisolated(unsafe) static var emojiPixels = 0

    /// Where the words of the drafts are kept (Drafts.swift).
    static let draftsFile = URL.applicationSupportDirectory.appending(path: "draft-words.json")

    /// What `--draft-in-defaults` asks for, done once, before the drafts are first read.
    static let oldDraftPut: Void = {
        let arguments = ProcessInfo.processInfo.arguments
        guard let at = arguments.firstIndex(of: "--draft-in-defaults"), at + 2 < arguments.count else { return }
        var kept = UserDefaults.standard.dictionary(forKey: "drafts") as? [String: String] ?? [:]
        kept[arguments[at + 1]] = arguments[at + 2]
        UserDefaults.standard.set(kept, forKey: "drafts")
    }()
}

private struct StorageToldLabel: View {
    @State private var told = ""

    var body: some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(told.isEmpty ? "none" : told)
            .accessibilityIdentifier("storage-told")
            .task {
                while !Task.isCancelled {
                    told = Self.now()
                    try? await Task.sleep(for: .seconds(1))
                }
            }
    }

    @MainActor private static func now() -> String {
        let defaults = UserDefaults.standard
        let inDefaults = (defaults.dictionary(forKey: "drafts")?.count ?? 0) + (defaults.dictionary(forKey: "draft-mentions")?.count ?? 0)
        let files = FileManager.default
        var file = "none"
        if files.fileExists(atPath: ToldForTests.draftsFile.path) {
            let values = try? ToldForTests.draftsFile.resourceValues(forKeys: [.isExcludedFromBackupKey])
            let said = (try? files.attributesOfItem(atPath: ToldForTests.draftsFile.path))?[.protectionKey]
            let protection = (said as? FileProtectionType)?.rawValue ?? (said as? String) ?? "none"
            file = "backup:\(values?.isExcludedFromBackup == true ? "excluded" : "kept"),protection:\(protection)"
        }
        let media = files.temporaryDirectory.appending(path: "media", directoryHint: .isDirectory)
        let fetched = (try? files.contentsOfDirectory(atPath: media.path))?.count ?? 0
        let reading = defaults.stringArray(forKey: "reading")?.count ?? 0
        return "drafts-in-defaults=\(inDefaults); drafts-file=\(file); tmp-media=\(fetched); emoji-pixels=\(ToldForTests.emojiPixels); reading-in-defaults=\(reading)"
    }
}

private struct EdgeValues: View {
    var body: some View {
        let list = EventBody.text(text: "far", html: "<ol start=\"9223372036854775807\"><li>far</li><li>further</li></ol>")
        let parts = formatted(list, people: [:], me: "", shown: [], size: 17)
        let words = parts.compactMap { part -> String? in
            if case let .words(words) = part.part { return String(words.characters) }
            return nil
        }.joined(separator: "\n")
        let place = Place(latitude: 52.37, longitude: 4.89, uncertainty: 1e300)
        VStack(spacing: Space.s) {
            Text(words).accessibilityIdentifier("edge-list")
            Text(placeDegrees(place)).accessibilityIdentifier("edge-place")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.background)
    }
}
#endif
