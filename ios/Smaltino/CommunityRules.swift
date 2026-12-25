import SwiftUI

/// The project's addresses, as the web's projectSite.ts and Android's CommunityRules.kt have them.
enum ProjectSite {
    /// The public address to share with someone who wants to get the app.
    static let home = URL(string: "https://smaltino.org/")!
    /// The community rules in full.
    static let rules = URL(string: "https://smaltino.org/terms/")!
    /// Help with the app.
    static let help = URL(string: "https://smaltino.org/help/")!
    /// Where to write to the project.
    static let contact = "hello@smaltino.org"
}

/// Shows `content` once the account has agreed to the community rules, and the rules until it
/// has: after the first sign-in, and once after the update for an account signed in before
/// (what both app stores ask of an app where people write to each other). The agreement is
/// kept with the account (the core's rules.rs), so that its other devices do not ask again.
/// While that is asked (of this device, or of the server just after a sign-in), the app is
/// starting. Every iOS build asks, since every one goes through Apple's store, as Android's
/// Google Play build does; the web app and Android's website build do not ask.
struct AgreedToRules<Content: View>: View {
    let session: Session
    @ViewBuilder let content: () -> Content
    @State private var agreed: Bool?

    var body: some View {
        switch agreed {
        case true?: content()
        case false?: CommunityRules(session: session) { agreed = true }
        case nil: LoadingView(words: t("Starting…")).task { agreed = await session.client.rulesAgreed() }
        }
    }
}

/// The rules, short: no tolerance for objectionable content or abusive users, how to report and
/// ignore, that the server's moderators get reports, and a link to them in full. "I agree" goes
/// on; the way back is signing out (`SignOutInstead`).
private struct CommunityRules: View {
    let session: Session
    let agreed: () -> Void
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                Text(t("Community rules"))
                    .font(.headlineSmall)
                    .accessibilityAddTraits(.isHeader)
                Text(t("Be kind"))
                    .font(.titleLarge)
                    .foregroundStyle(Theme.primary)
                    .accessibilityAddTraits(.isHeader)
                ForEach([
                    t("Smaltino has no tolerance for objectionable content or abusive users."),
                    t("You can report messages, people and rooms, and ignore people: you then no longer see what they write."),
                    t("Reports go to the moderators of your server, who decide what to do."),
                ], id: \.self) { point in
                    Label { Text(point).font(.bodyLarge) } icon: { Text("•") }
                        .accessibilityElement(children: .combine)
                }
                Link(t("Read the full community rules"), destination: ProjectSite.rules)
                    .accessibilityIdentifier("rules-page")
                if let problem {
                    ErrorText(problem, id: "rules-problem")
                }
                Button {
                    busy = true
                    problem = nil
                    Task {
                        do {
                            try await session.client.agreeToRules()
                            agreed()
                        } catch {
                            problem = said(error)
                            busy = false
                        }
                    }
                } label: {
                    Text(t("I agree"))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Space.s)
                }
                .buttonStyle(.borderedProminent)
                .disabled(busy)
                .accessibilityIdentifier("rules-agree")
                SignOutInstead(session: session, id: "rules-sign-out", busy: $busy)
            }
            .padding(Space.xl)
            .frame(maxWidth: 400)
            .frame(maxWidth: .infinity)
        }
        .accessibilityIdentifier("community-rules")
    }
}

/// The way out of what is asked before the conversations show (the rules, and whether this device
/// is the user's: DeviceCheckView.swift): signing out, asked first where that would cost
/// encrypted messages, in the words the account's own "Sign out" uses.
struct SignOutInstead: View {
    @Environment(Account.self) private var account
    let session: Session
    let id: String
    @Binding var busy: Bool
    @State private var question: SignOutRisk?

    var body: some View {
        Button(t("Sign out")) {
            busy = true
            Task {
                let risk = await session.client.signOutRisk()
                if risk == .nothingEncrypted {
                    await account.signOut(session)
                } else {
                    question = risk
                    busy = false
                }
            }
        }
        .frame(maxWidth: .infinity)
        .disabled(busy)
        .accessibilityIdentifier(id)
        .alert(title, isPresented: Binding(get: { question != nil }, set: { if !$0 { question = nil } })) {
            Button(question == .lastDevice ? t("Sign out anyway") : t("Sign out"), role: question == .lastDevice ? .destructive : nil) {
                question = nil
                busy = true
                Task { await account.signOut(session) }
            }
            .accessibilityIdentifier(id + "-confirm")
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(message)
        }
    }

    private var title: String {
        switch question {
        case .lastDevice: t("Sign out without recovery?")
        case .otherDevices: t("Sign out?")
        default: t("Do you have your recovery key?")
        }
    }

    private var message: String {
        switch question {
        case .lastDevice: t("This is your account's only device, and there is no recovery key. If you sign out, your encrypted messages are lost for good: no device can read them again.")
        case .otherDevices: t("There is no recovery key, so your encrypted messages stay readable on your other devices only.")
        default: t("You need it to read your encrypted messages when you sign in again.")
        }
    }
}
