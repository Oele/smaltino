import Foundation
import Security

/// What brings an account back after the app is started again: the core's session (it
/// holds the access token) and the key that encrypts the device's store. Kept in the
/// keychain, for this device only: the store it opens is on this device alone.
struct Kept: Codable {
    var session: String
    var storeKey: Data?
}

/// What the app shares with its extension for notifications (SmaltinoNotifications), which
/// reads a message with the keys of this device: the app group of `Smaltino.entitlements`.
/// It names a folder, a part of the keychain and a set of settings that both reach.
///
/// This file and the others in `ios/Shared` are compiled into the app and into the
/// extension: nothing here may need what only one of them has.
enum AppGroup {
    static let group = "group.net.oele.smaltino"

    /// The shared folder; nil where a build is not signed for the group.
    static let folder: URL? = {
        #if DEBUG
        // For the tests, a build from before there was a group: everything in the app's
        // own places, and nothing looked for or moved elsewhere.
        if ProcessInfo.processInfo.arguments.contains("--own-places") { return nil }
        #endif
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
    }()

    /// The folder below which the core keeps each device's keys and cache, in the shared
    /// folder: where the app has its stores (`Account.stores`, which also moves there what
    /// an earlier build left elsewhere), and where the extension looks for them.
    static let stores: URL? = folder?.appending(path: "stores", directoryHint: .isDirectory)

    /// The settings both read (the language the user chose: `Language`); nil where a build
    /// is not signed for the group.
    static let defaults: UserDefaults? = folder == nil ? nil : UserDefaults(suiteName: group)
}

enum Keychain {
    private static let service = "net.oele.smaltino.session"

    /// Keeps `kept` for the account `userId`, in place of what was kept for it before: in
    /// the part of the keychain the extension reaches too (`AppGroup`), or, where a build has
    /// no such part, in the app's own.
    static func keep(_ kept: Kept, for userId: String) throws {
        #if DEBUG
        if closed { throw KeychainError(status: errSecInteractionNotAllowed) }
        #endif
        let data = try JSONEncoder().encode(kept)
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: userId,
        ]
        // (Wherever it is kept: an update names no part of the keychain.)
        let changed = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if changed == errSecItemNotFound {
            let added = add(data, for: userId, shared: AppGroup.folder != nil)
            guard added == errSecSuccess else { throw KeychainError(status: added) }
        } else if changed != errSecSuccess {
            throw KeychainError(status: changed)
        }
    }

    /// Adds an item, in the shared part of the keychain or in the app's own. Without leave
    /// for the shared part, it goes to the app's own after all.
    private static func add(_ data: Data, for userId: String, shared: Bool) -> OSStatus {
        var adding: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: userId,
            kSecValueData as String: data,
            // Readable while the device is locked, once it was unlocked after starting: the
            // app may be woken to sync then, and the extension for a notification.
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        if shared {
            adding[kSecAttrAccessGroup as String] = AppGroup.group
            let added = SecItemAdd(adding as CFDictionary, nil)
            if added != errSecMissingEntitlement { return added }
            adding[kSecAttrAccessGroup as String] = nil
        }
        return SecItemAdd(adding as CFDictionary, nil)
    }

    /// Every readable sign-in, by Matrix ID, the one kept or changed last first: from the shared
    /// part of the keychain and from the app's own. Nothing where the keychain cannot be read
    /// now: for what has nothing to do then; whatever would take that for "no one is signed
    /// in" asks `userIdsIfOpen`.
    static func all() -> [(userId: String, kept: Kept)] {
        allIfOpen() ?? []
    }

    /// Everything kept, as `all` gives it; nil where the keychain cannot be read now. What is
    /// kept is readable once the device was unlocked after it started (`add`): before that iOS
    /// refuses (errSecInteractionNotAllowed), and it may start the app then, to have it ready
    /// or for what is chosen on a notification. Nothing found then is not "no one is signed
    /// in", and a sign-in made over it would make a new device in the place of the one kept
    /// (Account.swift waits).
    static func allIfOpen() -> [(userId: String, kept: Kept)]? {
        items()?.compactMap { item in item.kept.map { (item.userId, $0) } }
    }

    /// The Matrix ID is an attribute of the item. It can still name the account on the
    /// sign-in form when the contents can no longer be decoded.
    static func userIdsIfOpen() -> [String]? {
        items()?.map(\.userId)
    }

    /// One thing kept, and the part of the keychain it is in.
    private struct Item {
        let userId: String
        let kept: Kept?
        let data: Data?
        let group: String?
        let changed: Date
    }

    /// Everything kept; nil where the keychain could not be read. Only "not found" means that
    /// nothing is kept: any other answer of iOS (errSecInteractionNotAllowed before the first
    /// unlock above all) says nothing of what is.
    private static func items() -> [Item]? {
        #if DEBUG
        if closed { return nil }
        #endif
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecMatchLimit as String: kSecMatchLimitAll,
            kSecReturnAttributes as String: true,
            kSecReturnData as String: true,
        ]
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        if status == errSecItemNotFound { return [] }
        guard status == errSecSuccess, let items = found as? [[String: Any]] else {
            NSLog("smaltino: the keychain could not be read: \(status)")
            return nil
        }
        return items.compactMap { item -> Item? in
            guard let userId = item[kSecAttrAccount as String] as? String else { return nil }
            let group = item[kSecAttrAccessGroup as String] as? String
            // A build without the group does not look in its part (for the tests: `AppGroup`).
            if AppGroup.folder == nil, group == AppGroup.group { return nil }
            let data = item[kSecValueData as String] as? Data
            let kept = data.flatMap { bytes -> Kept? in
                #if DEBUG
                let bytes = userId == undecodableForTests ? Data("{".utf8) : bytes
                #endif
                let kept = try? JSONDecoder().decode(Kept.self, from: bytes)
                #if DEBUG
                // The envelope can open even when the session inside cannot be used.
                // Change only the copy returned to the app. Keep the keychain bytes intact.
                if userId == AccountsHere.shown, var copy = kept {
                    let args = ProcessInfo.processInfo.arguments
                    if args.contains("--kept-session-undecodable") {
                        copy.session = "{"
                    } else if args.contains("--kept-no-server") || args.contains("--kept-other-user") {
                        guard var session = try? JSONSerialization.jsonObject(with: Data(copy.session.utf8)) as? [String: Any] else { return kept }
                        if args.contains("--kept-no-server") { session.removeValue(forKey: "homeserver") }
                        if args.contains("--kept-other-user") { session["user_id"] = "@other:example.org" }
                        guard let changed = try? JSONSerialization.data(withJSONObject: session) else { return kept }
                        copy.session = String(decoding: changed, as: UTF8.self)
                    }
                    return copy
                }
                #endif
                return kept
            }
            return Item(userId: userId, kept: kept, data: data, group: group,
                        changed: item[kSecAttrModificationDate as String] as? Date ?? .distantPast)
        }.sorted { $0.changed > $1.changed }
    }

    /// Moves what an earlier build kept in the app's own part of the keychain to the shared
    /// part, where the extension reaches it. Each thing is first written there and read
    /// back, and only then taken from where it was: whatever goes wrong on the way, it is
    /// still kept in one of the two, and `all` finds it in either.
    static func moveToShared() {
        guard AppGroup.folder != nil, let all = items() else { return }
        for item in all where item.group != AppGroup.group {
            guard item.kept != nil, let data = item.data else { continue }
            // A shared copy takes precedence only if it can be read. Otherwise the app's
            // own copy may be the only one that can still bring the account back.
            if let shared = all.first(where: { $0.userId == item.userId && $0.group == AppGroup.group }) {
                guard shared.kept != nil else { continue }
            } else {
                guard add(data, for: item.userId, shared: true) == errSecSuccess,
                      items()?.contains(where: { $0.userId == item.userId && $0.group == AppGroup.group && $0.data == data }) == true
                else { continue }
            }
            var old: [String: Any] = [
                kSecClass as String: kSecClassGenericPassword,
                kSecAttrService as String: service,
                kSecAttrAccount as String: item.userId,
            ]
            // Only the one in the app's own part: without a part named, both would go.
            guard let group = item.group else { continue }
            old[kSecAttrAccessGroup as String] = group
            SecItemDelete(old as CFDictionary)
        }
    }

    static func forget(_ userId: String) {
        #if DEBUG
        if closed { return }
        #endif
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: userId,
        ]
        SecItemDelete(query as CFDictionary)
    }

    /// Forgets every account: for the tests, which start from nothing.
    static func forgetAll() {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
        ]
        SecItemDelete(query as CFDictionary)
    }

    #if DEBUG
    /// Play a failed decode on reads alone, for the account on screen at launch. Remember
    /// which one even if the app brings another account on screen in its place.
    private static let undecodableForTests = ProcessInfo.processInfo.arguments.contains("--kept-undecodable")
        ? AccountsHere.shown : nil

    /// For the tests (`--keychain-closed`): the keychain as iOS has it before the device was
    /// unlocked once after it started, which refuses every read and write, until the test
    /// opens it (`KeychainOpening`, in the app). Asked on the core's threads too.
    static var closed: Bool {
        get { closing.withLock { closedForTests } }
        set { closing.withLock { closedForTests = newValue } }
    }
    private static let closing = NSLock()
    nonisolated(unsafe) private static var closedForTests = ProcessInfo.processInfo.arguments.contains("--keychain-closed")
    #endif
}

struct KeychainError: LocalizedError {
    let status: OSStatus
    var errorDescription: String? {
        (SecCopyErrorMessageString(status, nil) as String?) ?? "keychain error \(status)"
    }
}
