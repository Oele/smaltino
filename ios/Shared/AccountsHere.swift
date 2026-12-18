import Foundation

/// The accounts signed in on this device, as the app and its extension for notifications
/// both see them. What brings each back is in the keychain (`Keychain`, `Kept`), and each
/// has a store of its own below `AppGroup.stores` (the core makes one for every sign-in).
/// Kept here, in the settings both reach (`AppGroup.defaults`), is what else the two need
/// to know of them: the order they signed in, the one on screen, the tag of each that its
/// pusher carries, the rooms each was last seen in, whether each allows pictures on
/// invitations, and which account a notification was lately told for.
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
    private static let againKey = "sign-in-again"

    /// How many notifications are remembered for whom they were told.
    private static let toldAtMost = 64

    /// The accounts kept on this device, with what brings each back, in the order they
    /// signed in here. What was kept before there could be several is the first: it is the
    /// only one, and is in no order yet.
    static func all() -> [(userId: String, kept: Kept)] {
        allIfOpen() ?? []
    }

    /// The accounts kept, as `all` gives them; nil where the keychain cannot be read now
    /// (`Keychain.allIfOpen`: before the device was unlocked once after it started), which
    /// says nothing of whether any is.
    static func allIfOpen() -> [(userId: String, kept: Kept)]? {
        guard let items = Keychain.allIfOpen() else { return nil }
        var found: [(userId: String, kept: Kept)] = []
        // (Twice for a moment while a sign-in moves to the shared part of the keychain:
        // the newer one counts, which `Keychain.all` gives first.)
        for item in items where !found.contains(where: { $0.userId == item.userId }) {
            found.append(item)
        }
        let order = kept.stringArray(forKey: orderKey) ?? []
        let listed = order.compactMap { userId in found.first { $0.userId == userId } }
        return listed + found.filter { !order.contains($0.userId) }
    }

    /// Notes that `userId` has signed in here: after the others.
    static func added(_ userId: String) {
        let order = all().map(\.userId).filter { $0 != userId } + [userId]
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
                || key.hasPrefix(invitationPicturesPrefix) {
                place.removeObject(forKey: key)
            }
        }
    }
    #endif
}
