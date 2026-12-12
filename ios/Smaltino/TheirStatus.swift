import SwiftUI

// Others' statuses (MSC4426: an emoji and a few words of their own, public): shown on a
// person's page, and under the name of a conversation of two. Asked when shown, again when
// sync says their profile changed (where the server says so, MSC4262), and every minute
// while shown (where it does not); the core asks the server for a status that was not
// there once, until their profile changes, or for ten minutes where the server does not
// say so (`status.rs`). As on Android (ui/Presence.kt, `statusOf`).

final class ProfileChangesHeard: ProfileChangesListener, @unchecked Sendable {
    private let heard: @Sendable ([String]) -> Void
    init(_ heard: @escaping @Sendable ([String]) -> Void) { self.heard = heard }
    func onChange(users: [String]) { heard(users) }
}

/// Keeps `status` to what someone's status is now, for as long as the view is shown.
private struct StatusFollowing: ViewModifier {
    let session: Session
    let userId: String?
    @Binding var status: Status?

    func body(content: Content) -> some View {
        content.task(id: userId) {
            status = nil
            guard let userId else { return }
            // Asked again each time something says it may have changed.
            let (again, ask) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
            let heard = session.client.subscribeProfileChanges(listener: ProfileChangesHeard { users in
                if users.contains(userId) { ask.yield() }
            })
            let minutes = Task {
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(60))
                    ask.yield()
                }
            }
            defer {
                heard.cancel()
                minutes.cancel()
                ask.finish()
            }
            status = try? await session.client.statusOf(userId: userId)
            for await _ in again {
                guard !Task.isCancelled else { break }
                // (Where it cannot be asked just now, what was known stays.)
                do { status = try await session.client.statusOf(userId: userId) } catch {}
            }
        }
    }
}

extension View {
    /// Keeps `status` to the status of `userId` (none for nobody), for as long as this is
    /// shown: as it changes where the server tells, else within a minute (ten where it was
    /// not there).
    func followingStatus(of userId: String?, in session: Session, into status: Binding<Status?>) -> some View {
        modifier(StatusFollowing(session: session, userId: userId, status: status))
    }
}
