import Observation
import SwiftUI

// Warnings about who sent a message (its shield), and about the people in a room whose
// identity changed. The words are Android's (ui/Identities.kt) and the web's
// (RoomView.tsx); the shield is a button that says what it means, as on the web.

/// What a message's shield says, in a line: why it carries one.
func shieldText(_ shield: Shield) -> String {
    switch shield {
    case .unverifiedDevice: t("Sent from a device its owner has not verified.")
    case .unknownDevice: t("Sent from a device this one does not know, or one that was removed.")
    case .identityChanged: t("You had verified the sender, and that no longer holds.")
    case .wrongSender: t("The device it came from belongs to someone other than its sender.")
    case .notEncrypted: t("Not encrypted.")
    case .notProven: t("Where its key came from cannot be proven on this device.")
    }
}

/// What it means for whoever reads the message.
func shieldMeaning(_ shield: Shield) -> String {
    switch shield {
    case .notProven: t("That happens to keys from an older backup or passed on by another device, and is rarely a cause for worry.")
    case .notEncrypted: t("Anyone who can see what passes through the server could read it, or have changed it.")
    default: t("It may not be from who it says. If it matters, ask them some other way.")
    }
}

extension TimelineItem {
    /// The warning about who sent it, where it is a message that carries one.
    var shield: Shield? {
        guard case let .event(_, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, shield, _, _, _, _, _, _) = self else { return nil }
        return shield
    }
}

/// The shields of a conversation's messages, by the message's place in it (`Message.id`):
/// what the conversation hands down to the marks beside its messages' times.
func shields(in items: [TimelineItem]) -> [String: Shield] {
    var found: [String: Shield] = [:]
    for item in items {
        if let shield = item.shield { found[item.id] = shield }
    }
    return found
}

private struct MessageShieldsKey: EnvironmentKey {
    static let defaultValue: [String: Shield] = [:]
}

extension EnvironmentValues {
    /// The shields of the messages of the conversation being shown (`shields(in:)`).
    var messageShields: [String: Shield] {
        get { self[MessageShieldsKey.self] }
        set { self[MessageShieldsKey.self] = newValue }
    }
}

/// A message's shield beside its time, where who sent it is in doubt: in the theme's error
/// colour as a warning, in `doubt` where only the key's origin cannot be proven. A touch says
/// why it is there and what that means. Nothing for a message without one. As Android's
/// `ShieldMark(shield, doubt)` (Identities.kt).
struct ShieldMark: View {
    /// The message, by its place in the conversation (`Message.id`).
    let of: String
    /// The colour of the time it stands beside: the conversation's quiet words, or white on a
    /// picture's dark pill, as on Android and the web.
    let doubt: Color
    @Environment(\.messageShields) private var shields
    @State private var asking = false

    var body: some View {
        if let shield = shields[of] {
            Button { asking = true } label: {
                Image(systemName: "exclamationmark.shield.fill")
                    .foregroundStyle(shield == .notProven ? doubt : Theme.error)
                    // (More to touch than the small mark itself, without moving the time: 44
                    // points, rising no further over the words above it than it did.)
                    .touchArea(rising: Space.s)
            }
            .buttonStyle(.pressed)
            .accessibilityLabel(shieldText(shield))
            .accessibilityIdentifier("shield")
            .alert(t("Who sent this"), isPresented: $asking) {
                Button(t("OK"), role: .cancel) {}
            } message: {
                Text(shieldText(shield) + "\n\n" + shieldMeaning(shield))
            }
        }
    }
}

final class IdentityChangesHeard: IdentityChangesListener, @unchecked Sendable {
    private let heard: @Sendable ([IdentityChange]) -> Void
    init(_ heard: @escaping @Sendable ([IdentityChange]) -> Void) { self.heard = heard }
    func onUpdate(changed: [IdentityChange]) { heard(changed) }
}

/// The people in a room whose identity changed, kept up to date while its conversation, its
/// info or the page about one of them is on screen.
@Observable @MainActor
final class IdentityChanges {
    private(set) var changed: [IdentityChange] = []
    @ObservationIgnored private var heard: Subscription?

    func open(_ session: Session, roomId: String) {
        guard heard == nil else { return }
        heard = try? session.client.subscribeIdentityChanges(roomId: roomId, listener: IdentityChangesHeard { [weak self] changed in
            onMain { self?.changed = changed }
        })
    }

    /// (Forgotten too: opened again, nothing is said of whom it was settled with meanwhile.)
    func close() {
        heard?.cancel()
        heard = nil
        changed = []
    }

    /// Someone whom the user had verified and whose verification no longer holds, as their
    /// identity changed since, or the user's own; nil where there is nothing to say.
    func lost(_ userId: String?) -> IdentityChange? {
        changed.first { $0.wasVerified && $0.person.userId == userId }
    }
}

/// The mark of a verification that no longer holds, under someone's name: in the error colour,
/// unless it is the user who has a new identity.
struct LostMark: View {
    let change: IdentityChange
    let id: String

    var body: some View {
        RoomMark(words: change.ownIsNew ? t("No longer verified") : t("Identity changed"), symbol: "exclamationmark.shield",
                 id: id, wrong: !change.ownIsNew)
    }
}

/// The settling of somebody's changed identity: whether it is on its way, and what went wrong with
/// it.
@Observable @MainActor
final class Settling {
    private(set) var busy = false
    var problem: String?

    /// Settles it, by the way it was chosen to be.
    func by(_ how: @escaping @MainActor () async throws -> Void) {
        busy = true
        problem = nil
        Task {
            do {
                try await how()
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}

extension View {
    /// The comparing of emoji, as the security screen has it, for as long as it goes on: once
    /// somebody was asked to verify again from here (as from their page, PersonPage.swift).
    func comparing(_ session: Session, _ verifying: Binding<Bool>) -> some View {
        sheet(isPresented: Binding(get: { verifying.wrappedValue && session.verification != .idle },
                                   set: { if !$0 { verifying.wrappedValue = false } })) {
            SecurityView(session: session)
        }
        .onChange(of: session.verification) { before, now in
            if now == .idle && before != .idle { verifying.wrappedValue = false }
        }
    }
}

/// Someone in the room whose identity changed, told above the box: the first of them, and
/// what to do about it. For someone the user had verified it is a verification that no
/// longer holds, which is withdrawn; anyone else is taken note of. Nothing while there is
/// no one. While it holds back what is sent (`holdsBack`, in the core), it stands in the box's
/// place. As on Android (`IdentityNotice`).
struct IdentityBar: View {
    let session: Session
    let roomId: String

    @State private var changes = IdentityChanges()
    @State private var settling = Settling()
    /// Whether they were asked to verify again from here, and the comparing is followed.
    @State private var verifying = false

    var body: some View {
        // (It comes and goes as a bar does, `BarOf`: up from behind the box, and back.)
        BarOf(.bottom, changes.changed.first) { notice($0) }
            .onAppear { changes.open(session, roomId: roomId) }
            .onDisappear { changes.close() }
            // (What went wrong with one is not said of the next.)
            .onChange(of: changes.changed.first?.person.userId) { settling.problem = nil }
            .comparing(session, $verifying)
    }

    private func notice(_ first: IdentityChange) -> some View {
        let name = first.person.displayName ?? first.person.userId
        // (Not where it is the user's own identity that is new: nobody else did anything.)
        let serious = first.wasVerified && !first.ownIsNew
        let tone: BannerTone = serious ? .error : .info
        // (A banner: in the error tone for someone verified, else the info tone; what went
        // wrong under its words. Banner.swift.)
        return Banner(tone: tone,
                      text: first.holdsBack ? t("Until you verify them again or withdraw the verification, nothing is sent here.")
                          : serious ? t("Their messages carry a warning until you withdraw the verification or verify them again.")
                          : first.ownIsNew ? t("Verify them again to be sure that it is them.")
                          : t("If you are not sure it was them, ask them some other way."),
                      title: serious ? t("{name}'s identity has changed since you verified them.", ["name": name])
                          : first.ownIsNew ? t("You have a new identity, so {name} is no longer verified.", ["name": name])
                          : t("{name}'s identity has changed.", ["name": name]),
                      symbol: "exclamationmark.shield", busy: settling.busy, problem: settling.problem, placement: first.holdsBack ? .foot : .top,
                      id: "identity-notice", wordsId: "identity-words",
                      actions: actions(first, serious: serious))
            // (Its ground reaches down to the box's, with no strip of the conversation between them.)
            .background(tone.ground, ignoresSafeAreaEdges: .bottom)
    }

    private func actions(_ first: IdentityChange, serious: Bool) -> [BannerAction] {
        let client = session.client
        let who = first.person.userId
        guard first.wasVerified else {
            return [BannerAction(title: t("OK"), id: "identity-settle", main: true) { settling.by { try await client.acceptIdentity(userId: who) } }]
        }
        return [
            BannerAction(title: serious ? t("Withdraw verification") : t("OK"), id: "identity-settle") {
                settling.by { try await client.withdrawVerification(userId: who) }
            },
            // (Verified, the notice goes.)
            BannerAction(title: t("Verify again"), id: "identity-verify", main: true) {
                settling.by {
                    try await client.requestVerificationOfPerson(userId: who)
                    verifying = true
                }
            },
        ]
    }
}
