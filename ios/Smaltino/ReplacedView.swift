import SwiftUI

// What is said where the account's identity was replaced on another device after this one was
// confirmed (the core's `Security.replaced`): that it was, on which device it was probably done,
// and the question whether that was the user. "Yes" leads on to confirming this device, "No" to
// what to do then: sign that device out, change the password, and start over with a new identity.
// As the web's Replaced.tsx and Android's ui/Replaced.kt.

extension IdentityReplaced {
    /// The device it was probably done on, as it is named: what it calls itself, else its ID.
    var shownDevice: String? { deviceName ?? deviceId }
}

/// The question, over the list.
struct ReplacedBanner: View {
    let replaced: IdentityReplaced
    let placement: BannerPlacement
    let yes: () -> Void
    let no: () -> Void

    var body: some View {
        Banner(tone: .warning,
               text: replaced.shownDevice.map { t("Was that you, on “{name}”?", ["name": $0]) } ?? t("Was that you?"),
               title: t("Your account's identity was replaced"), symbol: "exclamationmark.shield", placement: placement,
               id: "identity-replaced", wordsId: "identity-replaced-words",
               actions: [BannerAction(title: t("No"), id: "replaced-no", act: no),
                         BannerAction(title: t("Yes"), id: "replaced-yes", main: true, act: yes)])
    }
}

/// What happened, before the ways to confirm this device again; and the way out for who did not do it.
struct ReplacedNote: View {
    let replaced: IdentityReplaced
    let notMe: () -> Void

    var body: some View {
        Text(replaced.shownDevice.map { t("Your account's identity was replaced on another device, probably “{name}”.", ["name": $0]) }
             ?? t("Your account's identity was replaced on another device."))
            .accessibilityIdentifier("replaced-note")
        if let noticed = replaced.noticed {
            Quiet(t("Noticed on this device: {when}", ["when": dayAndTime(noticed)]))
        }
        Text(t("If that was you, confirm this device again. A recovery key from before that no longer works."))
        ListRow(t("That was not me"), leading: .icon("exclamationmark.shield"), trailing: .chevron(), density: .oneLine, action: notMe)
            .pageRow()
            .accessibilityIdentifier("not-me")
    }
}

/// What to do where it was not the user, over the list of devices: sign that device out
/// (`listed`: whether it still is among them; where it is, it is the first), change the password,
/// and only then start over with an identity of their own: whoever made this one holds its keys,
/// but while they are signed in another would only be replaced again. Nothing of it is done by
/// itself. `startOver` leads to the security page, which asks first.
struct NotMe: View {
    let session: Session
    let replaced: IdentityReplaced
    let listed: Bool
    let startOver: () -> Void
    @Environment(\.openURL) private var openURL
    /// The server's own page, for an account that signs in there; else the password's way is offered.
    @State private var page: String?
    @State private var changing = false
    @State private var outcome: String?

    var body: some View {
        Section {
            Text(t("If that was not you, someone else may be signed in to your account. Do this now, in this order:"))
                .accessibilityIdentifier("not-me-steps")
                .task { page = await session.client.accountPage() }
            step(1, signingOut)
            step(2, t("Then change your password."))
            step(3, t("Then start over with a new identity."))
            if let page {
                Button(t("Manage account")) {
                    if let address = URL(string: page) { openURL(address) }
                }
            } else {
                ListRow(t("Change password"), leading: .icon("key"), density: .oneLine, highlight: .card) { changing = true }
                    .accessibilityIdentifier("not-me-password")
                    .sheet(isPresented: $changing) {
                        ChangePassword(session: session) { changed in
                            changing = false
                            if changed { outcome = t("Password changed.") }
                        }
                    }
                if let outcome { Quiet(outcome) }
            }
            ListRow(t("Start over with a new identity"), leading: .icon("arrow.counterclockwise"), density: .oneLine,
                    highlight: .card, danger: true, wrap: true, action: startOver)
                .accessibilityIdentifier("not-me-start-over")
        }
    }

    private var signingOut: String {
        guard let name = replaced.shownDevice else { return t("Select every device below that is not yours, and sign it out.") }
        return listed
            ? t("Select “{name}” below and sign it out, with every other device that is not yours.", ["name": name])
            : t("“{name}” is signed out. Sign out every other device that is not yours as well.", ["name": name])
    }

    /// One of a few things to do in order: its number, and what to do; one thing to VoiceOver.
    private func step(_ number: Int, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.s) {
            Text(verbatim: "\(number).")
            Text(text)
        }
        .accessibilityElement(children: .combine)
    }
}
