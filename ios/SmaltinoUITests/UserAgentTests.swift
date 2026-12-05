import XCTest

/// Every request of the app names the app, its build and the version of iOS, as in
/// `smaltino/1327 (iOS 26.1)`, not the SDK the core is built on: a server's log tells it
/// from the other apps (docs/PRODLOG.md). The lab proxy that scripts/ios.sh starts keeps the
/// User-Agent of each request it passes on. As Android's `UserAgentTest`.
final class UserAgentTests: AppTest {
    func testEveryRequestNamesTheAppItsBuildAndTheSystem() async throws {
        let lab = try Lab()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        /// What the proxy passed on since the request numbered `since` that `query` selects.
        func passed(_ query: [String: Any], since: Int) async throws -> [[String: Any]] {
            var query = query
            query["since"] = since
            return try await askProxy(proxy, "POST", "/_proxy/log", query) as? [[String: Any]] ?? []
        }
        let since = try await passed([:], since: 0).last?["id"] as? Int ?? 0
        let me = "ugo\(Lab.run)"
        try await lab.register(me, "ugo-secret-1")
        signIn(Lab(through: proxy), me, "ugo-secret-1")

        // Simulator workers on this server share the proxy. The device keys that this app
        // uploads at sign-in carry its user ID, so their request identifies its token.
        let isSync = { (request: [String: Any]) in (request["path"] as? String)?.contains("sync") == true }
        var asAccount: [[String: Any]] = []
        var token: String?
        let until = Date().addingTimeInterval(30)
        repeat {
            if token == nil {
                let uploads = try await passed(["path": "/keys/upload$", "body": me], since: since)
                token = uploads.compactMap { $0["token"] as? String }.first
            }
            if let token {
                asAccount = try await passed(["token": token], since: since)
                if asAccount.contains(where: isSync) { break }
            }
            try await Task.sleep(for: .milliseconds(300))
        } while Date() < until
        XCTAssertTrue(asAccount.contains(where: isSync), "a sync went through the proxy")
        // And the sign-in, which names the account in its body.
        let signedIn = try await passed(["path": "/login$", "body": me], since: since)
        XCTAssertFalse(signedIn.isEmpty, "the sign-in went through the proxy")

        // The simulator's iOS is the app's: written as the app writes it (UserAgent.swift).
        let os = ProcessInfo.processInfo.operatingSystemVersion
        let system = "\(os.majorVersion).\(os.minorVersion)" + (os.patchVersion > 0 ? ".\(os.patchVersion)" : "")
        let named = try Regex(#"smaltino/(\d+) \(iOS ([0-9][0-9.]*)\)"#)
        for request in signedIn + asAccount {
            let agent = request["agent"] as? String ?? ""
            let match = agent.wholeMatch(of: named)
            XCTAssertNotNil(match, "\(request["path"] as? String ?? "?") came with \"\(agent)\"")
            if let match {
                XCTAssertEqual(match.output[2].substring.map(String.init), system, "the version of iOS in \"\(agent)\"")
            }
        }
    }
}
