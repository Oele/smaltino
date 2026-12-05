import Foundation

/// Where the core reads and writes a kept sign-in while it renews its tokens (its
/// `SessionKeeper`; `renewals.rs` in the core says the whole of it): the keychain that the
/// app shares with its extension for notifications, `Kept` by Matrix ID.
///
/// A sign-in at the server's own page has tokens that run out and are renewed, and each
/// renewal makes the tokens before it worthless. The app and the extension both renew such
/// a sign-in when its token has run out, one at a time under a lock in the device's store,
/// and the core keeps each renewal here from inside it, while it still holds the lock; the
/// other process takes the new tokens from here instead of renewing with old ones. So the
/// session in `Kept` is written by the core alone once the account is signed in: anything
/// else that rewrites a `Kept` must read it right before, and never put back a session it
/// read earlier.
///
/// The core calls both from threads of its own, while it holds locks of its own: they read
/// and write the keychain, and nothing else.
final class KeptSessions: SessionKeeper, @unchecked Sendable {
    func kept(userId: String) -> String? {
        Keychain.all().first { $0.userId == userId }?.kept.session
    }

    func keep(userId: String, session: String) -> Bool {
        // In place of what is kept for the account, beside the key of its store; nothing
        // where nothing is kept (signed out meanwhile).
        guard var kept = Keychain.all().first(where: { $0.userId == userId })?.kept else { return false }
        kept.session = session
        do {
            try Keychain.keep(kept, for: userId)
            return true
        } catch {
            NSLog("smaltino: a renewed sign-in could not be kept: \(error.localizedDescription)")
            return false
        }
    }

    #if DEBUG
    /// For the tests (`--kept-token-ran-out`): every kept sign-in with an access token the
    /// server does not take, which it answers as one that has run out: as the keychain is
    /// when the app is started, or the extension woken, an hour after anyone renewed.
    static func letTheTokensRunOut() {
        for (userId, var kept) in Keychain.all() {
            guard var session = (try? JSONSerialization.jsonObject(with: Data(kept.session.utf8))) as? [String: Any],
                  session["access_token"] != nil else { continue }
            session["access_token"] = "ran-out"
            guard let changed = try? JSONSerialization.data(withJSONObject: session) else { continue }
            kept.session = String(decoding: changed, as: UTF8.self)
            try? Keychain.keep(kept, for: userId)
        }
    }
    #endif
}
