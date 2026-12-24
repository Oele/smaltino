import AuthenticationServices
import SwiftUI

/// The sign-in form: a server, a name and a password; or, where the server has its own
/// sign-in page, that page in the browser. With `again`, it signs in again as the device of
/// an account whose server ended its sign-in but kept the device: its server and name are
/// given, and cannot be changed; or the account is signed out of here instead. With `unread`,
/// it is for an account whose kept session could not be brought back (`Unread`): read again
/// when the user says, where it may be read later; signed in to again, as a new device in its
/// place; or signed out of here instead.
struct SignInView: View {
    @Environment(Account.self) private var account
    @Environment(\.webAuthenticationSession) private var webAuthenticationSession
    let notice: String?
    var again: Again?
    var unread: Unread?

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
    // Whether the server lets people make an account at its own page. (Not in place of an
    // account that is here already.)
    private var canCreate: Bool { BrowserSignIn.offersSignup(known, fresh: again == nil && unread == nil) }
    private var throughBrowser: Bool { known.map { $0.browser || $0.sso } ?? false }
    // (An account that signed in at the server's page signs in again there.)
    private var inBrowser: Bool { (throughBrowser && known?.password == false) || again?.oauth == true }
    private var complete: Bool {
        !server.trimmed.isEmpty && (inBrowser || (!username.trimmed.isEmpty && !password.isEmpty))
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                // (The wordmark: headline medium, as Android's sign-in has it.)
                Text("Smaltino")
                    .font(.headlineMedium)
                    .foregroundStyle(Theme.primary)
                    .padding(.bottom, Space.s)
                Field(t("Server"), text: $server, prompt: "example.org", id: "server", keyboard: .URL, asTyped: true)
                    .disabled(again != nil || busy)
                if !inBrowser || again != nil {
                    // (Signing in again is as this account and none other.)
                    Field(t("Username"), text: $username, id: "username", content: .username, asTyped: true)
                        .disabled(again != nil)
                }
                if inBrowser {
                    Text(t("This server has its own sign-in page. It opens in the browser; your password is typed there, not here."))
                        .font(.bodySmall)
                        .foregroundStyle(Theme.onSurfaceVariant)
                } else {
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
                .buttonStyle(.filledPrimary)
                .disabled(!complete || busy)
                .accessibilityIdentifier("sign-in")
                // Read again, where it may be read now: its store could not be opened for a
                // while, say.
                if let unread, !unread.lost {
                    Button(t("Try again")) {
                        busy = true
                        problem = nil
                        Task {
                            await account.readAgain(unread.userId)
                            // (Still here: it could not be brought back this time either, and stays kept.)
                            problem = notice
                            busy = false
                        }
                    }
                    .frame(maxWidth: .infinity)
                    .disabled(busy)
                    .accessibilityIdentifier("read-again")
                }
                if throughBrowser && known?.password == true && again?.oauth != true {
                    Button(t("Sign in at the server's own page instead")) { signInInBrowser() }
                        .frame(maxWidth: .infinity)
                        .disabled(busy)
                }
                if canCreate {
                    Button { signInInBrowser(create: true) } label: {
                        Text(t("Create account"))
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, Space.s)
                    }
                    .buttonStyle(.borderedPrimary)
                    .disabled(busy)
                    .accessibilityIdentifier("create-account")
                }
                // With a QR code shown by a device signed in already (or, where the server
                // signs in through OAuth 2.0, one shown here): QrSignIn.swift. As a new
                // device, so not to sign in again.
                if again == nil {
                    QrSignInButton(server: known?.browser == true ? server.trimmed : nil, disabled: busy)
                }
                #if DEBUG && targetEnvironment(simulator)
                if let inspected {
                    Text(verbatim: inspected).accessibilityIdentifier("browser-prompt")
                }
                #endif
                // Or not again: the account let go of here, with what its device kept.
                if let forgotten = again?.userId ?? unread?.userId {
                    Button(t("Sign out instead")) {
                        busy = true
                        Task { await account.forgetWaiting(forgotten) }
                    }
                    .frame(maxWidth: .infinity)
                    .disabled(busy)
                    .accessibilityIdentifier("sign-out-instead")
                }
                // Come here to add an account: the way back to the one that was on screen.
                if let back = account.adding {
                    Button(t("Back to {name}", ["name": back])) { Task { await account.back() } }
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
            if let again {
                server = again.server
                username = again.userId
            }
            if let unread {
                server = unread.server
                username = unread.userId
            }
            // An unreadable sign-in may belong to a different server than the last one used.
            if server.isEmpty, unread == nil, again == nil { server = account.lastServer }
            if problem == nil { problem = notice }
        }
        // Asked when the typing has stopped for a moment. Until then, and for a server
        // that cannot be asked, the form is the one for a password.
        .task(id: server.trimmed) {
            let asked = server.trimmed
            // (Asked anew when the field comes back to a server it had before.)
            ways = nil
            #if DEBUG && targetEnvironment(simulator)
            inspected = nil
            #endif
            guard !asked.isEmpty else { return }
            try? await Task.sleep(for: .milliseconds(700))
            guard !Task.isCancelled, let found = try? await signInWays(homeserver: asked), !Task.isCancelled else { return }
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
                if let again {
                    try await account.signInAgain(again, password: password.typed)
                } else {
                    try await account.signIn(server: server.trimmed, username: username.trimmed, password: password.typed)
                }
            } catch {
                problem = said(error)
                busy = false
                password.back()
            }
        }
    }

    #if DEBUG && targetEnvironment(simulator)
    /// For the tests of the simulator (`--check-browser-prompt`): what the page that would open
    /// asks for, in place of opening it. Says the prompt alone, nothing of the sign-in's secrets.
    @State private var inspected: String?

    private static func prompt(of page: URL) -> String {
        guard page.scheme == "http", page.host == "localhost", page.port == 38011,
              let items = URLComponents(url: page, resolvingAgainstBaseURL: false)?.queryItems,
              items.filter({ $0.name == "redirect_uri" }).map(\.value) == [BrowserSignIn.redirect],
              items.contains(where: { $0.name == "code_challenge_method" && $0.value == "S256" }),
              items.contains(where: { $0.name == "state" && $0.value?.isEmpty == false }) else { return "unexpected" }
        let prompts = items.filter { $0.name == "prompt" }
        if prompts.isEmpty { return "no prompt" }
        return prompts.count == 1 && prompts[0].value == "create" ? "prompt=create" : "unexpected"
    }
    #endif

    /// Opens the server's own page, to sign in or (with `create`) to make an account; it comes
    /// back to this app.
    private func signInInBrowser(create: Bool = false) {
        guard !busy else { return }
        let route: BrowserSignIn.Route = create ? .signup : (known?.browser == true ? .oauth : .sso)
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                let page = try await account.signInInBrowser(server: server.trimmed, route: route, again: again)
                #if DEBUG && targetEnvironment(simulator)
                if ProcessInfo.processInfo.arguments.contains("--check-browser-prompt") {
                    inspected = Self.prompt(of: page)
                    throw ASWebAuthenticationSessionError(.canceledLogin)
                }
                #endif
                let back = try await BrowserSignIn.authenticate(page, using: webAuthenticationSession)
                try await account.cameBack(with: back)
            } catch let error as ASWebAuthenticationSessionError where error.code == .canceledLogin {
                // Left without signing in: the form is there to be used again.
                account.leaveBrowser()
            } catch {
                problem = said(error)
            }
        }
    }
}

extension String {
    var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}
