import AppIntents

/// The app's App Shortcuts: what Siri, Spotlight and the Shortcuts app offer of it by its name,
/// with no setting up. For now one, opening the app: "Open Smaltino", "Start Smaltino", and
/// "Chat with Smaltino", "Messages in Smaltino", in each language the app has. The last two are
/// none of Siri's own commands for opening an app, which may take "Open" and "Start" before an
/// App Shortcut is looked at.
///
/// Why: Siri in Dutch did not know the app by its name (December 2026, iOS 27.2). Asked
/// "Open Smaltino", even half an hour after the install, it searched the web, although the app
/// tells iOS how its name is said and the other names it goes by (Smaltino-Info.plist). An App
/// Shortcut's phrases are the app's own, built into the app (Metadata.appintents) and known
/// to iOS from the install: Apple's way for an app to be asked by name. Each phrase holds the
/// app's name (`\(.applicationName)`), which iOS fills in with the name and the other names.
///
/// The phrases in other languages: LANGUAGE.lproj/AppShortcuts.strings, which
/// scripts/ios-strings.py writes from the translation tables (the key is the phrase, with
/// `${applicationName}` for the name), and the titles in LANGUAGE.lproj/Localizable.strings;
/// scripts/check-i18n.py holds the tables to having them. A phrase or title added here needs
/// its translations there.
struct SmaltinoShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: OpenSmaltino(),
            phrases: ["Open \(.applicationName)", "Start \(.applicationName)",
                      "Chat with \(.applicationName)", "Messages in \(.applicationName)"],
            shortTitle: "Open Smaltino",
            systemImageName: "bubble.left.and.bubble.right"
        )
    }
}

/// Opens the app, as it was left: iOS brings it to the front before this runs, and nothing
/// more is done.
struct OpenSmaltino: AppIntent {
    static let title: LocalizedStringResource = "Open Smaltino"

    /// In front (iOS 26 on; before that `openAppWhenRun`, below).
    @available(iOS 26.0, *)
    static var supportedModes: IntentModes { .foreground }

    @MainActor
    func perform() async throws -> some IntentResult {
        #if DEBUG
        // (For the tests on a real iPhone: that the App Shortcut brought the app, not iOS's own
        // way of opening an app by its name. PhoneSiriTests, `siri-heard`.)
        SiriHeard.note("shortcut open")
        #endif
        return .result()
    }
}

/// What iOS 17 to 25 go by (iOS 26 by `supportedModes`), as Apple has it for an intent that
/// runs in the app.
@available(*, deprecated)
extension OpenSmaltino {
    static var openAppWhenRun: Bool { true }
}
