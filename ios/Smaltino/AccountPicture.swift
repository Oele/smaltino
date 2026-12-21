import SwiftUI

/// The way to the account's screen over the room list: the user's own picture (or their
/// letter in their colour) and their name beside it, at the start of the bar, as Android has
/// them at the top of its list (ui/Rooms.kt, `Me`), rather than a drawing of anyone. Asked of
/// the server again each time `again` changes: when the account's screen, where they can be
/// changed, is closed.
///
/// The name is one line in the bar, which keeps its height and caps the size of its text, as
/// the room's name over a conversation is (RoomTitle.swift): a long one is cut short where it
/// would reach the search beside it, and stays whole where it can be had: to VoiceOver, as the
/// button's value ("Account, NAME", as the web's button reads its name), and held, shown large.
/// (What the accessibility audit counts on to pass the cut over: Audit.swift, `accountName`.)
struct AccountPicture: View {
    let session: Session
    var again = false
    /// Its picture only, without the name: at the top of the list made compact (ListFold.swift).
    var pictureOnly = false
    /// Opens the account's screen.
    let open: () -> Void
    @State private var me: Person?

    var body: some View {
        let name = me?.displayName ?? localpart(session.userId)
        Button(action: open) {
            HStack(spacing: Space.s) {
                Avatar(session: session, id: session.userId, name: name, mxc: me?.avatarUrl, size: 32)
                if !pictureOnly {
                    Text(name)
                        .font(.titleMedium)
                        .foregroundStyle(Theme.onSurface)
                        .lineLimit(1)
                }
            }
            // (A long name gives way to the search beside it.)
            .frame(maxWidth: pictureOnly ? nil : 240, alignment: .leading)
            .frame(minWidth: pictureOnly ? Touch.least : nil, minHeight: pictureOnly ? Touch.least : nil)
            .contentShape(Rectangle())
        }
        .accessibilityLabel(t("Account"))
        .accessibilityValue(name)
        .accessibilityShowsLargeContentViewer { Text(name) }
        .accessibilityIdentifier("account")
        .task(id: again) { if let found = try? await session.client.profile() { me = found } }
    }
}
