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

    /// Everything kept, by Matrix ID, the one kept or changed last first: from the shared
    /// part of the keychain and from the app's own.
    static func all() -> [(userId: String, kept: Kept)] {
        items()
            .sorted { $0.changed > $1.changed }
            .map { ($0.userId, $0.kept) }
    }

    /// One thing kept, and the part of the keychain it is in.
    private struct Item {
        let userId: String
        let kept: Kept
        let data: Data
        let group: String?
        let changed: Date
    }

    private static func items() -> [Item] {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecMatchLimit as String: kSecMatchLimitAll,
            kSecReturnAttributes as String: true,
            kSecReturnData as String: true,
        ]
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess,
              let items = found as? [[String: Any]] else { return [] }
        return items.compactMap { item in
            guard let userId = item[kSecAttrAccount as String] as? String,
                  let data = item[kSecValueData as String] as? Data,
                  let kept = try? JSONDecoder().decode(Kept.self, from: data) else { return nil }
            let group = item[kSecAttrAccessGroup as String] as? String
            // A build without the group does not look in its part (for the tests: `AppGroup`).
            if AppGroup.folder == nil, group == AppGroup.group { return nil }
            return Item(userId: userId, kept: kept, data: data, group: group,
                        changed: item[kSecAttrModificationDate as String] as? Date ?? .distantPast)
        }
    }

    /// Moves what an earlier build kept in the app's own part of the keychain to the shared
    /// part, where the extension reaches it. Each thing is first written there and read
    /// back, and only then taken from where it was: whatever goes wrong on the way, it is
    /// still kept in one of the two, and `all` finds it in either.
    static func moveToShared() {
        guard AppGroup.folder != nil else { return }
        let all = items()
        for item in all where item.group != AppGroup.group {
            // One of the same account that is there already is the newer: sign-ins since go there.
            let there = all.contains { $0.userId == item.userId && $0.group == AppGroup.group }
            if !there {
                guard add(item.data, for: item.userId, shared: true) == errSecSuccess,
                      items().contains(where: { $0.userId == item.userId && $0.group == AppGroup.group && $0.data == item.data })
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
}

struct KeychainError: LocalizedError {
    let status: OSStatus
    var errorDescription: String? {
        (SecCopyErrorMessageString(status, nil) as String?) ?? "keychain error \(status)"
    }
}
