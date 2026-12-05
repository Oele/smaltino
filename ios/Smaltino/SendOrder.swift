import Foundation

/// What is sent in a room goes out in the order in which it was sent. The core keeps that
/// order among the calls it is given (turns.rs), but each send runs in a task of its own, and
/// some make something ready before they call the core: a sticker that goes with words is
/// fetched, and the second of two files waits until the first is queued. Words sent meanwhile
/// went to the core first, and to the room before the file (December 2026). So each send
/// takes its place in its room when the user sends, and calls the core once the one before it
/// has (as on Android, SendOrder.kt, and the web, sendOrder.ts).
@MainActor
enum SendOrder {
    /// Per room, the last send asked for: done once it has reached the core.
    private static var last: [String: Task<Void, Never>] = [:]

    /// Runs `send` once everything sent in `roomId` before it has reached the core (or
    /// failed). To be called at the moment the user sends: that is its place.
    static func run(in roomId: String, _ send: @escaping @MainActor () async -> Void) {
        let before = last[roomId]
        last[roomId] = Task { @MainActor in
            await before?.value
            await send()
        }
    }
}
