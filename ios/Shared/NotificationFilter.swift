import Foundation

/// When the extension for notifications (ios/SmaltinoNotifications) shows nothing at all for
/// a push, in place of the words the push came with ("New message").
///
/// A push says only that something came, in which room, and for which account. The extension
/// asks the core what the app would say of it, and says that. Where the app would say nothing
/// (Android, woken by the same push, then shows nothing), the extension used to let the push
/// go on as it came, as a bare "New message": an extension cannot keep a notification from
/// being shown without a leave Apple gives on request. That leave ("Notification (NSE)
/// Filtering", the entitlement `com.apple.developer.usernotifications.filtering`) was given
/// for the extension's App ID; with it, an empty notification handed back is shown as none.
/// A build claims it unless SMALTINO_IOS_NSE_FILTERING=0 (scripts/ios-nse-entitlements.py
/// writes the extension's entitlements and says so to the extension: `Filtering.claimed`);
/// one that does not shows the push as it came, as before.
///
/// Nothing is ever held back because something failed, or could not be looked at: only where
/// what the app knows says that the user is not to be told. Each case, and why:
///
/// - Every account asked, and each said "nothing" (the core's `Woken::Nothing`, woken.rs):
///   parental control does not allow the room or the person (a message, a ring, a missed call,
///   an invitation), the user's settings pass it over (a room set to be quiet, an edit, a
///   reaction), the message was deleted before it could be read, the user wrote it themselves,
///   the invitation was taken already, the sender is ignored, or the word of a call was taken
///   back. Android's app announces none of these (the same core decides for it).
/// - A push with the tag of no account kept here, where that is sure: the keychain was read
///   and every account kept has its tag where it is read from (an account that signed out
///   here, whose homeserver could not be told to stop). Android, woken for an account it
///   does not have, shows nothing.
/// - A ring the extension showed itself while it held the push back, that was answered or
///   declined on another device, or that the app took over meanwhile: Android takes its ring
///   away then and leaves nothing (Ringing.kt), and so does the app on screen.
/// - A ring that iOS took for its own call screen (CallHandOver.swift): it is there.
///
/// And where the push goes on as it came: no room and event named, no shared folder, the
/// keychain closed (before the device was unlocked once after it started), no account that
/// can be asked (or all of them to sign in again), an account's answer "unknown" (not found,
/// not readable in time, a failure), time up, a push of an account whose tag could not be
/// checked, or one that was not asked at all.
///
/// Not held back, although Android may end up showing nothing: a push for a message the user
/// had read already on another device (the core does not ask what was read; Android takes
/// such a notification away once its room list says the room is read).
enum NotificationFilter {
    /// What the core said of a push, for one account that was asked.
    enum Answer: Equatable {
        /// A message, an invitation or a call to tell of.
        case told
        /// That the user is not to be told of it.
        case nothing
        /// Nothing known beyond what the push said.
        case unknown
        /// Not asked: no time left, or what brings the account back could not be read.
        case notAsked
    }

    /// What became of a push on its way through the extension, as far as the choice goes.
    enum Outcome: Equatable {
        /// It could not be looked at (why: as the build for testing says under the title).
        case undecided(String)
        /// It came with the tag of no account kept here; `sure` where that was checked (see
        /// `AccountsHere.surelyNone`).
        case stranger(sure: Bool)
        /// The accounts asked, and what each said, in the order they were asked.
        case asked([Answer])
        /// A ring shown by the extension itself while the push was held back, that is over and
        /// not missed: answered or declined on another device, or taken over by the app.
        case ringOverElsewhere
    }

    /// Whether the push with `outcome` is to be shown as nothing at all, in a build that
    /// claims Apple's leave to do so (`claimed`); without it, never.
    static func showsNothing(_ outcome: Outcome, claimed: Bool) -> Bool {
        guard claimed else { return false }
        switch outcome {
        case .undecided:
            return false
        case let .stranger(sure):
            return sure
        case let .asked(answers):
            return !answers.isEmpty && answers.allSatisfy { $0 == .nothing }
        case .ringOverElsewhere:
            return true
        }
    }

    #if DEBUG
    /// For the tests: what the extension held back lately, newest last, each as
    /// `EVENT_ID why`, in the settings it shares with the app (the app shows them with
    /// `--tell-notifications`: NotificationsTold.swift).
    private static let heldBackKey = "held-back-for-tests"

    static func noteHeldBack(_ eventId: String?, _ why: String) {
        guard let shared = AppGroup.defaults else { return }
        let entry = "\(eventId ?? "-") \(why)"
        let all = (shared.stringArray(forKey: heldBackKey) ?? []) + [entry]
        shared.set(Array(all.suffix(32)), forKey: heldBackKey)
    }

    static var heldBack: [String] {
        AppGroup.defaults?.stringArray(forKey: heldBackKey) ?? []
    }

    /// For the tests (`--check-notification-filter`): what `showsNothing` makes of each case,
    /// with the leave and without, as `case=with/without` (`nothing` or `shown`), one after
    /// another, separated by "; ".
    static var checked: String {
        let cases: [(String, Outcome)] = [
            ("keychain-closed", .undecided("the keychain is closed")),
            ("no-shared-folder", .undecided("no shared folder")),
            ("stranger-unsure", .stranger(sure: false)),
            ("stranger-sure", .stranger(sure: true)),
            ("none-asked", .asked([])),
            ("one-nothing", .asked([.nothing])),
            ("one-unknown", .asked([.unknown])),
            ("one-not-asked", .asked([.notAsked])),
            ("two-nothing", .asked([.nothing, .nothing])),
            ("nothing-then-unknown", .asked([.nothing, .unknown])),
            ("nothing-then-not-asked", .asked([.nothing, .notAsked])),
            ("ring-over-elsewhere", .ringOverElsewhere),
        ]
        func said(_ nothing: Bool) -> String { nothing ? "nothing" : "shown" }
        return cases.map { name, outcome in
            "\(name)=\(said(showsNothing(outcome, claimed: true)))/\(said(showsNothing(outcome, claimed: false)))"
        }.joined(separator: "; ")
    }
    #endif
}
