import SwiftUI

/// The way to the account's screen over the room list: the user's own picture (or their
/// letter in their colour) and their name beside it, at the start of the bar, as Android has
/// them at the top of its list (ui/Rooms.kt, `Me`), rather than a drawing of anyone. Asked of
/// the server again each time `again` changes: when the account's screen, where they can be
/// changed, is closed.
struct AccountPicture: View {
    let session: Session
    var again = false
    @State private var me: Person?

    var body: some View {
        let name = me?.displayName ?? localpart(session.userId)
        HStack(spacing: Space.s) {
            Avatar(session: session, id: session.userId, name: name, mxc: me?.avatarUrl, size: 32)
            Text(name)
                .font(.titleMedium)
                .foregroundStyle(Theme.onSurface)
                .lineLimit(1)
        }
        // (A long name gives way to the search beside it.)
        .frame(maxWidth: 240, alignment: .leading)
        .task(id: again) { if let found = try? await session.client.profile() { me = found } }
    }
}
