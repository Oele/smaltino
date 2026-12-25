import Foundation

/// For the tests of the call screen, in a build for testing alone: what was said between the
/// extension, the app and iOS's call screen, each with when and which call. Kept with
/// the settings the extension reads too, so that it outlives an app that iOS started for a ring
/// and ended again. A test reads it from the app (`call-screen-told`, started with
/// `--tell-notifications`), as `SECONDS WHAT CALL`, separated by " ¶ ", the seconds since the
/// epoch. In a build that is not for testing: nothing.
enum CallScreenLog {
    static func note(_ what: String, _ id: UUID?) {
        #if DEBUG
        NSLog("smaltino-ring: call screen: %@ %@", what, id?.uuidString ?? "-")
        let line = String(format: "%.2f %@ %@", Date().timeIntervalSince1970, what, id.map { String($0.uuidString.prefix(8)) } ?? "-")
        kept.set(Array((kept.stringArray(forKey: key) ?? []).suffix(79)) + [line], forKey: key)
        #endif
    }

    #if DEBUG
    private static let key = "call-screen-told"
    private static var kept: UserDefaults { AppGroup.defaults ?? .standard }
    static var lines: [String] { kept.stringArray(forKey: key) ?? [] }
    static func forget() { kept.removeObject(forKey: key) }
    #endif
}
