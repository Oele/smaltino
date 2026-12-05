import AuthenticationServices
import SwiftUI

/// The sign-in form: a server, a name and a password; or, where the server has its own
/// sign-in page, that page in the browser.
struct SignInView: View {
    @Environment(Account.self) private var account
    @Environment(\.webAuthenticationSession) private var webAuthenticationSession
    let notice: String?

    @State private var server = ""
    @State private var username = ""
    @State private var password = ""
    @State private var busy = false
    @State private var problem: String?
    /// How the server that is typed signs people in, once it has said.
    @State private var ways: (server: String, ways: SignInWays)?

    private var known: SignInWays? {
        guard let ways, ways.server == server.trimmed else { return nil }
        return ways.ways
    }
    private var throughBrowser: Bool { known.map { $0.browser || $0.sso } ?? false }
    private var inBrowser: Bool { throughBrowser && known?.password == false }
    private var complete: Bool {
        !server.trimmed.isEmpty && (inBrowser || (!username.trimmed.isEmpty && !password.isEmpty))
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                // (The wordmark: headline medium, as Android's sign-in has it.)
                Text("smaltino")
                    .font(.headlineMedium)
                    .foregroundStyle(Theme.primary)
                    .padding(.bottom, Space.s)
                Field(t("Server"), text: $server, prompt: "example.org", id: "server", keyboard: .URL, asTyped: true)
                if inBrowser {
                    Text(t("This server has its own sign-in page. It opens in the browser; your password is typed there, not here."))
                        .font(.bodySmall)
                        .foregroundStyle(Theme.onSurfaceVariant)
                } else {
                    Field(t("Username"), text: $username, id: "username", content: .username, asTyped: true)
                    Field(t("Password"), text: $password, id: "password", kind: .password)
                        .submitLabel(.go)
                        .onSubmit(submit)
                }
                if let problem {
                    ErrorText(problem, id: "sign-in-problem")
                }
                Button(action: submit) {
                    Text(busy ? t("Signing in…") : inBrowser ? t("Sign in at {server}", ["server": server.trimmed]) : t("Sign in"))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Space.s)
                }
                .buttonStyle(.borderedProminent)
                .disabled(!complete || busy)
                .accessibilityIdentifier("sign-in")
                if throughBrowser && known?.password == true {
                    Button(t("Sign in at the server's own page instead"), action: signInInBrowser)
                        .frame(maxWidth: .infinity)
                        .disabled(busy)
                }
                // With a QR code shown by a device signed in already (or, where the server
                // signs in through OAuth 2.0, one shown here): QrSignIn.swift.
                QrSignInButton(server: known?.browser == true ? server.trimmed : nil, disabled: busy)
                // Come here to add an account: the way back to the one that was on screen.
                if let back = account.adding {
                    Button(t("Back to {name}", ["name": back])) { account.back() }
                        .frame(maxWidth: .infinity)
                        .disabled(busy)
                        .accessibilityIdentifier("back-to-account")
                }
            }
            .padding(Space.xl)
            .frame(maxWidth: 400)
            .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .onAppear {
            if server.isEmpty { server = account.lastServer }
            if problem == nil { problem = notice }
        }
        // Asked when the typing has stopped for a moment. Until then, and for a server
        // that cannot be asked, the form is the one for a password.
        .task(id: server.trimmed) {
            let asked = server.trimmed
            guard !asked.isEmpty, ways?.server != asked else { return }
            try? await Task.sleep(for: .milliseconds(700))
            guard !Task.isCancelled, let found = try? await signInWays(homeserver: asked) else { return }
            ways = (asked, found)
        }
    }

    private func submit() {
        if inBrowser { return signInInBrowser() }
        guard complete, !busy else { return }
        busy = true
        problem = nil
        let password = PasswordOffer.taken($password)
        Task {
            do {
                try await account.signIn(server: server.trimmed, username: username.trimmed, password: password.typed)
            } catch {
                problem = said(error)
                busy = false
                password.back()
            }
        }
    }

    /// Opens the server's own sign-in page, which comes back to this app.
    private func signInInBrowser() {
        guard !busy else { return }
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                let page = try await account.signInInBrowser(server: server.trimmed, sso: known?.browser != true)
                let back = try await webAuthenticationSession.authenticate(
                    using: page, callbackURLScheme: Account.scheme)
                try await account.cameBack(with: back)
            } catch let error as ASWebAuthenticationSessionError where error.code == .canceledLogin {
                // Left without signing in: the form is there to be used again.
            } catch {
                problem = said(error)
            }
        }
    }
}

extension String {
    var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}
