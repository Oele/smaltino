import Foundation

/// The accounts signed in on this device, as the app and its extension for notifications
/// both see them. What brings each back is in the keychain (`Keychain`, `Kept`), and each
/// has a store of its own below `AppGroup.stores` (the core makes one for every sign-in).
/// Kept here, in the settings both reach (`AppGroup.defaults`), is what else the two need
/// to know of them: the order they signed in, the one on screen, the tag of each that its
/// pusher carries, the rooms each was last seen in, whether each allows pictures on
/// invitations, how many conversations of each have something new, and which account a
/// notification was lately told for.
///
/// As on Android (Account.kt) every account is signed in at once and one is shown at a
/// time. There the app hears of everything itself; here it is the homeserver's push, which
/// says whose it is by the account's tag (`tag`), where the pusher was made with one, and
/// is guessed for a pusher made before there were tags (`owners`).
enum AccountsHere {
    /// Where this is kept: the shared settings, or the app's own where a build has none.
    private static var kept: UserDefaults { AppGroup.defaults ?? .standard }

    private static let orderKey = "accounts"
    private static let shownKey = "shown-account"
    private static let toldKey = "notified-for"
    private static func roomsKey(_ userId: String) -> String { "rooms:\(userId)" }
    private static let tagPrefix = "push-tag:"
    private static func tagKey(_ userId: String) -> String { tagPrefix + userId }
    private static let invitationPicturesPrefix = "invitation-pictures:"
    private static func invitationPicturesKey(_ userId: String) -> String { invitationPicturesPrefix + userId }
    private static let newsPrefix = "news:"
    private static func newsKey(_ userId: String) -> String { newsPrefix + userId }
    private static let againKey = "sign-in-again"

    /// How many notifications are remembered for whom they were told.
    private static let toldAtMost = 64

    /// The readable sign-ins in the order the accounts signed in here.
    static func all() -> [(userId: String, kept: Kept)] {
        allIfOpen() ?? []
    }

    /// The accounts kept, as `all` gives them; nil where the keychain cannot be read now
    /// (`Keychain.allIfOpen`: before the device was unlocked once after it started), which
    /// says nothing of whether any is.
    static func allIfOpen() -> [(userId: String, kept: Kept)]? {
        guard let items = Keychain.allIfOpen() else { return nil }
        // Of two copies during a move to the shared keychain, the newest readable one.
        return ordered(items.map(\.userId)).compactMap { userId in
            items.first { $0.userId == userId }
        }
    }

    /// All the accounts, including those whose sign-in could not be decoded. The app
    /// keeps them in the list so that the user can choose what to do with them.
    static func userIdsIfOpen() -> [String]? {
        Keychain.userIdsIfOpen().map(ordered)
    }

    /// Each account once. An earlier build with just one account kept no order yet.
    private static func ordered(_ userIds: [String]) -> [String] {
        let order = kept.stringArray(forKey: orderKey) ?? []
        var remaining = Set(userIds)
        return (order + userIds).filter { remaining.remove($0) != nil }
    }

    /// Notes that `userId` has signed in here: after the others.
    static func added(_ userId: String) {
        guard let accounts = userIdsIfOpen() else { return }
        let order = accounts.filter { $0 != userId } + [userId]
        kept.set(order, forKey: orderKey)
    }

    /// The accounts whose server ended their sign-in but kept their devices (a "soft logout":
    /// the core's `SyncState.signInAgain`). Each is to sign in again as its device, which
    /// keeps its keys and its store; until then nothing is asked of its server with the
    /// tokens it refused, by the app or by the extension.
    static var toSignInAgain: Set<String> {
        get { Set(kept.stringArray(forKey: againKey) ?? []) }
        set { kept.set(newValue.sorted(), forKey: againKey) }
    }

    /// Forgets what was noted of an account that signed out.
    static func removed(_ userId: String) {
        toSignInAgain.remove(userId)
        kept.set((kept.stringArray(forKey: orderKey) ?? []).filter { $0 != userId }, forKey: orderKey)
        kept.removeObject(forKey: roomsKey(userId))
        kept.removeObject(forKey: tagKey(userId))
        kept.removeObject(forKey: invitationPicturesKey(userId))
        kept.removeObject(forKey: newsKey(userId))
        if shown == userId { shown = nil }
    }

    /// Whether the notification of an invitation for `userId` may show the pictures of who
    /// invited and of the room, as the account keeps it (`PictureRules.invitePictures`, which
    /// the app notes here whenever it hears it): not until the app has heard it, since they
    /// are chosen by someone the user may not know.
    static func invitationPictures(of userId: String) -> Bool {
        kept.bool(forKey: invitationPicturesKey(userId))
    }

    /// Notes whether `userId`'s account allows pictures on invitations.
    static func keepInvitationPictures(_ allowed: Bool, of userId: String) {
        kept.set(allowed, forKey: invitationPicturesKey(userId))
    }

    /// Notes how many conversations of `userId` have something new, as the app counts them on
    /// screen or as its homeserver says with a push, and gives the number for the app's icon:
    /// that of every account here together. (Each homeserver knows of its own account alone,
    /// and iOS puts the number of whichever push came last on the icon.)
    static func onIcon(_ news: Int, of userId: String) -> Int {
        kept.set(max(0, news), forKey: newsKey(userId))
        return onIcon(with: [userId])
    }

    /// The number for the app's icon as it was last noted, of the accounts here (and of
    /// `more`: an earlier build with just one account kept no order).
    static func onIcon(with more: Set<String> = []) -> Int {
        // (By the order kept, not the keychain, which is closed until the device was unlocked
        // once after it started.)
        more.union(kept.stringArray(forKey: orderKey) ?? []).reduce(0) { $0 + kept.integer(forKey: newsKey($1)) }
    }

    /// Whether there are several accounts here: the number on the app's icon is then no single
    /// homeserver's to say. (By the order kept, as `onIcon`.)
    static var several: Bool { (kept.stringArray(forKey: orderKey) ?? []).count > 1 }

    /// The tag of an account on this device, which its pusher is made with (`Push.tell`):
    /// the homeserver passes it to the gateway with every push for the account, and the
    /// gateway passes it on to Apple beside the room and the event (`account`, see
    /// crates/smaltino-push), so that the extension knows whose a push is. Random, made the
    /// first time it is asked for, and kept until the account signs out here: never the
    /// Matrix ID, for the gateway is not to learn who is woken.
    static func tag(of userId: String) -> String {
        if let tag = kept.string(forKey: tagKey(userId)) { return tag }
        var random = SystemRandomNumberGenerator()
        let tag = (0..<16).map { _ in String(format: "%02x", UInt8.random(in: .min ... .max, using: &random)) }.joined()
        kept.set(tag, forKey: tagKey(userId))
        return tag
    }

    /// The account kept here whose tag `tag` is, if any.
    static func account(tagged tag: String) -> String? {
        all().map(\.userId).first { kept.string(forKey: tagKey($0)) == tag }
    }

    /// Whether `tag` is surely the tag of no account kept here: the keychain can be read, and
    /// every account kept has a tag where it is looked for, none of them this one. Not sure
    /// where the keychain is closed (before the device was unlocked once after it started),
    /// nor where an account's tag cannot be read: then a push with `tag` may be its, and the
    /// extension shows it (NotificationFilter.swift).
    static func surelyNone(tagged tag: String) -> Bool {
        guard let here = allIfOpen() else { return false }
        return here.allSatisfy { account in
            guard let its = kept.string(forKey: tagKey(account.userId)) else { return false }
            return its != tag
        }
    }

    /// The account that was on screen last: the one a new start of the app shows.
    static var shown: String? {
        get { kept.string(forKey: shownKey) }
        set {
            if let newValue { kept.set(newValue, forKey: shownKey) } else { kept.removeObject(forKey: shownKey) }
        }
    }

    /// The rooms of an account as the app last had its list (its first two hundred, which
    /// is as far as the list goes until more are asked for).
    static func rooms(of userId: String) -> Set<String> {
        Set(kept.stringArray(forKey: roomsKey(userId)) ?? [])
    }

    /// Keeps the rooms of an account, as the app has its list now.
    static func keepRooms(_ rooms: Set<String>, of userId: String) {
        kept.set(rooms.sorted(), forKey: roomsKey(userId))
    }

    /// Whose a notification of the event `eventId` in the room `roomId` is likely to be,
    /// the likeliest first, among `accounts`, for a push that came without a tag (`tag`):
    /// through a pusher made by a build from before there were tags, which names the room
    /// and the event and nobody. So it is guessed. First the accounts in whose rooms it is,
    /// the one on screen before the others; then the rest, in the same order. Left out is
    /// any account that a notification of the same event was told for already: two
    /// accounts of one homeserver that are in one room are each woken for what is said
    /// there, and each is to be told once.
    static func owners(of roomId: String, event eventId: String,
                       among accounts: [(userId: String, kept: Kept)]) -> [(userId: String, kept: Kept)] {
        let told = toldFor(eventId)
        let shown = shown
        let left = accounts.filter { !told.contains($0.userId) }
        let first = left.filter { $0.userId == shown } + left.filter { $0.userId != shown }
        let holding = first.filter { rooms(of: $0.userId).contains(roomId) }
        return holding + first.filter { account in !holding.contains { $0.userId == account.userId } }
    }

    /// Notes that a notification of `eventId` was told as `userId`'s.
    static func told(_ eventId: String, for userId: String) {
        let entry = "\(userId) \(eventId)"
        let all = (kept.stringArray(forKey: toldKey) ?? []).filter { $0 != entry } + [entry]
        kept.set(Array(all.suffix(toldAtMost)), forKey: toldKey)
    }

    /// The accounts a notification of `eventId` was told for lately.
    static func toldFor(_ eventId: String) -> Set<String> {
        Set((kept.stringArray(forKey: toldKey) ?? []).compactMap { entry in
            // (A Matrix ID has no space in it, nor does an event's.)
            let parts = entry.split(separator: " ", maxSplits: 1)
            return parts.count == 2 && parts[1] == eventId ? String(parts[0]) : nil
        })
    }

    #if DEBUG
    /// For the tests, which start from nothing: asked of iOS itself, as the stores are in
    /// `Account.init` (a test that plays an earlier build knows of no shared settings).
    static func forgetAll() {
        for place in [UserDefaults.standard, UserDefaults(suiteName: AppGroup.group)].compactMap({ $0 }) {
            for key in place.dictionaryRepresentation().keys
            where key == orderKey || key == shownKey || key == toldKey || key == againKey || key.hasPrefix("rooms:") || key.hasPrefix(tagPrefix)
                || key.hasPrefix(invitationPicturesPrefix) || key.hasPrefix(newsPrefix) {
                place.removeObject(forKey: key)
            }
        }
    }
    #endif
}
