import AuthenticationServices
import SwiftUI

/// The return address registered with the server and matched by the browser for the same sign-in.
enum BrowserSignIn {
    /// What the server's page is opened for: signing in, making an account and signing in to it,
    /// or signing in the older way (single sign-on).
    enum Route { case oauth, signup, sso }

    /// Whether the form offers to make an account: at a server whose own page does that, and not
    /// (`fresh`) where it is for an account that is here already.
    static func offersSignup(_ ways: SignInWays?, fresh: Bool) -> Bool {
        fresh && ways?.browser == true && ways?.create == true
    }

    static let customScheme = "net.oele.smaltino"
    private static let host = "links.smaltino.org"
    private static let path = "/oauth"

    private static let verified: Bool = {
        #if !DEBUG
        if #available(iOS 17.4, *), Bundle.main.bundleIdentifier == "net.oele.smaltino" {
            return Build.verifiedSignIn
        }
        #endif
        return false
    }()

    static var redirect: String { verified ? "https://\(host)\(path)" : "\(customScheme):\(path)" }
    static var clientURI: String { verified ? "https://smaltino.org/" : Build.home }

    /// OAuth and SSO carry their answer in the query. Match the entire registered address
    /// before the core checks that the answer belongs to the pending sign-in.
    static func matches(_ url: URL, redirect: String = BrowserSignIn.redirect) -> Bool {
        // MAS can end an otherwise ordinary query response with a bare "#".
        (url.fragment(percentEncoded: true) ?? "").isEmpty && url.absoluteString.hasPrefix(redirect + "?")
    }

    @MainActor
    static func authenticate(_ url: URL, using browser: WebAuthenticationSession) async throws -> URL {
        if #available(iOS 17.4, *), verified {
            return try await browser.authenticate(
                using: url, callback: .https(host: host, path: path), additionalHeaderFields: [:])
        }
        return try await browser.authenticate(using: url, callbackURLScheme: customScheme)
    }
}
