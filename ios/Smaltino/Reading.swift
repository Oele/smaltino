import Foundation

/// The rooms the reader chose the reading view for (RoomView.swift, `ReaderRow`): kept on
/// this device, as on the web in the browser and on Android. Signing out forgets them.
enum Reading {
    private static let key = "reading"

    private static var rooms: Set<String> { Set(UserDefaults.standard.stringArray(forKey: key) ?? []) }

    static func isOn(_ roomId: String) -> Bool { rooms.contains(roomId) }

    static func set(_ roomId: String, _ on: Bool) {
        var kept = rooms
        if on { kept.insert(roomId) } else { kept.remove(roomId) }
        UserDefaults.standard.set(kept.sorted(), forKey: key)
    }

    static func forget() { UserDefaults.standard.removeObject(forKey: key) }
}
