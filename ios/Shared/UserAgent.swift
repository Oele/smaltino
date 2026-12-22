import Foundation

/// How the app names itself in every request it makes, the core's and its own: its build
/// and the version of iOS, as in `smaltino/1327 (iOS 26.1)`, and from the extension for
/// notifications `smaltino/1327 (iOS 26.1; notifications)` (the core adds the last part,
/// `smaltino-notify`), so that a server's log tells it from other apps and the app from its
/// extension (docs/PRODLOG.md). The core is told the first time this is asked for: by
/// `Account` as the app starts, and by the extension as a notification arrives, each before
/// its first client; so is whether plain HTTP may be used (below).
enum UserAgent {
    static let value: String = {
        // Servers on plain HTTP elsewhere than on the device: in a Debug build, which is tried
        // against the lab servers (unless a test starts it with `--https-only`, to be as a
        // Release build), and never in a Release one, TestFlight's and the App Store's, which
        // take HTTPS only (the core's transport.rs). Told here, before the first client, as
        // the app's name is.
        #if DEBUG
        allowPlainHttp(allowed: !ProcessInfo.processInfo.arguments.contains("--https-only"))
        #endif
        return nameTheApp(build: build, system: system)
    }()

    /// The app's build number (`CFBundleVersion`). The extension's is the app's: App Store
    /// Connect takes no build whose extensions say another.
    private static var build: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""
    }

    /// The version of iOS, written as `UIDevice.current.systemVersion` writes it ("26.1",
    /// "26.0.1"): asked of `ProcessInfo`, which the extension has too, and which needs no
    /// main thread.
    private static var system: String {
        let version = ProcessInfo.processInfo.operatingSystemVersion
        let patch = version.patchVersion > 0 ? ".\(version.patchVersion)" : ""
        return "\(version.majorVersion).\(version.minorVersion)\(patch)"
    }
}
