import SwiftUI

// An account that the server's admin locked or suspended (the core's `restricted.rs`), as the
// web's account.tsx and Android's ui/Restricted.kt show it.
//
// - Locked: nothing but signing out works until the lock is lifted. The app shows that in
//   place of everything else, with the server's words where they say more, and a way to sign
//   out. Nothing signs out by itself: the device keeps its session, and goes on where it was
//   once the core sees the lock lifted.
// - Suspended: reading, leaving, taking back one's own messages, verifying and signing out
//   still work. A banner over the list says so, the box's place says it in every
//   conversation, and what would be refused (reacting, joining, inviting, changing the
//   profile) is not offered, or answered with the same words.

/// Hears from the core whether the server's admin locked or suspended the account.
final class AccountStateHeard: AccountStateListener, @unchecked Sendable {
    private let heard: @Sendable (AccountState) -> Void
    init(_ heard: @escaping @Sendable (AccountState) -> Void) { self.heard = heard }
    func onChange(state: AccountState) { heard(state) }
}

private struct SuspendedKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// Whether the account on screen is suspended: what others would see is not offered then.
    var suspended: Bool {
        get { self[SuspendedKey.self] }
        set { self[SuspendedKey.self] = newValue }
    }
}

/// What is said where something is held back because the account is suspended.
func suspendedWords() -> String {
    t("Your account is suspended: you can read, but not send")
}

/// The banner while the account is suspended: a card over the list, or in the box's place.
struct SuspendedBanner: View {
    var placement: BannerPlacement = .card

    var body: some View {
        let banner = Banner(tone: .warning, text: suspendedWords(), symbol: "lock", placement: placement, id: "account-suspended")
        if placement == .card {
            banner.listCard()
        } else {
            banner
        }
    }
}

extension View {
    /// The banner over the list while `session`'s account is suspended: it comes and goes as a
    /// bar does (`View.bar`). (Not where `shown` is false: over the list made compact, too
    /// narrow for it; the conversation beside it says so in its box's place.)
    func suspendedLine(_ session: Session, shown: Bool = true) -> some View {
        bar(.top, shown && session.account == .suspended ? true : nil) { _ in SuspendedBanner() }
    }
}

/// Everything the app shows while the account is locked: what happened, the server's words
/// where it gave some of its own, and the one thing that works, signing out (asked once more
/// first: what this device holds of encrypted messages goes with it).
struct AccountLockedView: View {
    @Environment(Account.self) private var account
    let session: Session
    let reason: String?
    @State private var asking = false
    @State private var leaving = false

    var body: some View {
        // (As iOS's own empty pages, which the app's are: States.swift.)
        ContentUnavailableView {
            Label(t("Your account is locked"), systemImage: "lock")
        } description: {
            Text(t("The server's administrator has locked your account. This device keeps everything it holds, and goes on by itself once the account is unlocked."))
            if let reason {
                Text(t("The server says: {reason}", ["reason": reason]))
                    .accessibilityIdentifier("locked-reason")
            }
        } actions: {
            Button(t("Sign out")) { asking = true }
                .buttonStyle(.borderedProminent)
                .disabled(leaving)
                .accessibilityIdentifier("locked-sign-out")
        }
        // (On the scheme's own ground where one is chosen, as the room list's: Looks.swift.)
        .background(Look.shared.page ?? Theme.background)
        .alert(t("Sign out?"), isPresented: $asking) {
            Button(t("Cancel"), role: .cancel) {}
            Button(leaving ? t("Signing out…") : t("Sign out"), role: .destructive) {
                leaving = true
                Task { await account.signOut(session) }
            }
            .accessibilityIdentifier("locked-sign-out-confirm")
        } message: {
            Text(t("Encrypted messages may not be readable when you sign in again, unless you have your recovery key."))
        }
    }
}
