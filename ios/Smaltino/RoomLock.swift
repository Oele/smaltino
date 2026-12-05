import SwiftUI

/// Whether a room is end-to-end encrypted, as a browser's address bar shows whether a page's
/// connection is secure: a small lock before the room's name, in the
/// name's colour, open where the room is not encrypted (RoomTitle.swift puts it there). It is a
/// button: a touch shows a small popover with what that means, as the browser's "Connection is
/// secure", and the way on from there. As Android's RoomLock.kt and the web's RoomLock.tsx.
struct RoomLock: View {
    let session: Session
    let room: RoomSummary
    /// Leads on from the popover: to the room's people, or to its settings, where encryption is
    /// switched on (never here: it cannot be undone).
    let open: (InfoStart) -> Void
    @State private var showing = false

    /// How wide the lock's drawing stands, before the gap to the name.
    static let width: CGFloat = 16
    /// How much room it takes before the name: the drawing and the gap after it.
    static let before: CGFloat = width + Space.xs
    /// How wide the name and the line under it are at least: so that the middle of the title,
    /// where a touch on the title as a whole lands (the tests'), is past the lock's 32 points
    /// (to 68 from the title's start) also for a short name. A touch beside a short name is
    /// the title's too.
    static let titleWordsLeast: CGFloat = 120

    var body: some View {
        let words = room.isEncrypted ? t("Encrypted") : t("Not encrypted")
        Button { showing = true } label: {
            // (A drawing, sized by a type role, smaller than the name; touched on 32 points
            // around it, over the start of the name and of the line under it.)
            Image(systemName: room.isEncrypted ? "lock" : "lock.open")
                .font(.bodySmall)
                .foregroundStyle(Theme.onSurface)
                .frame(width: Self.width)
                .padding(Space.s)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(words)
        .accessibilityIdentifier("room-lock")
        .popover(isPresented: $showing, arrowEdge: .top) {
            LockPanel(session: session, room: room, title: words) { page in
                showing = false
                open(page)
            }
            .presentationCompactAdaptation(.popover)
            .presentationBackground(Theme.surfaceContainer)
        }
    }
}

/// A page the room's info can open on, rather than on the info itself: where the lock's
/// popover leads (RoomInfo.swift).
enum InfoStart {
    case people, settings
}

/// Who in a room is verified, in a line: everyone, or how many are not. Nothing while nothing
/// can be said of anyone (on a device that is not verified itself, which cannot vouch for
/// anyone), nor where the user is alone. Someone whose keys are not known is not verified.
func verifiedLine(_ members: [Member]) -> (text: String, all: Bool)? {
    let others = members.filter { !$0.isOwn }
    guard !others.isEmpty, others.contains(where: { $0.verified != nil }) else { return nil }
    let not = others.filter { $0.verified != true }.count
    switch not {
    case 0: return (t("Everyone here is verified."), true)
    case 1: return (t("1 person here is not verified."), false)
    default: return (t("{n} people here are not verified.", ["n": not]), false)
    }
}

/// Whether the line under a room's name begins with "Not encrypted", as a browser says "Not
/// secure" before an address: in a conversation of two and in a room not open to all that are
/// not encrypted. In a public room that is how it is meant: the open lock, and no word.
func warnsUnencrypted(_ room: RoomSummary) -> Bool {
    room.membership == .joined && !room.isEncrypted && (room.isDirect || !room.isPublic)
}

/// What the lock means: its title, a line on who can read what is said, and for an encrypted
/// room who is verified and the way to its people; for one that is not, the way to its
/// settings where the user may switch encryption on there.
private struct LockPanel: View {
    let session: Session
    let room: RoomSummary
    let title: String
    let go: (InfoStart) -> Void
    @State private var info = RoomInfo()
    @State private var mayEncrypt = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title)
                .font(.titleMedium)
                .foregroundStyle(Theme.onSurface)
                .accessibilityAddTraits(.isHeader)
                .padding(.horizontal, Space.l)
                .padding(.top, Space.l)
                .padding(.bottom, Space.xs)
            Text(room.isEncrypted ? t("Only the people in this room can read its messages.") : t("The server can read these messages."))
                .font(.bodyMedium)
                .foregroundStyle(Theme.onSurfaceVariant)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, Space.l)
                .padding(.bottom, Space.s)
                .accessibilityIdentifier("lock-words")
            if room.isEncrypted {
                if let line = verifiedLine(info.details?.members ?? []) {
                    ListRow(line.text, leading: .icon(line.all ? "checkmark.shield" : "exclamationmark.shield"), density: .compact, wrap: true)
                        .accessibilityIdentifier("lock-verified")
                }
                ListRow(t("People"), leading: .icon("person.2"), trailing: .chevron(), density: .compact) { go(.people) }
                    .accessibilityHint(t("Show the people"))
                    .accessibilityIdentifier("lock-people")
            } else if mayEncrypt && !ParentalControl.shared.locked {
                ListRow(t("Room settings"), leading: .icon("gearshape"), trailing: .chevron(), density: .compact) { go(.settings) }
                    .accessibilityHint(t("Show the settings"))
                    .accessibilityIdentifier("lock-settings")
            }
        }
        .padding(.bottom, Space.s)
        .frame(width: 320, alignment: .leading)
        .task {
            if room.isEncrypted {
                info.open(session, roomId: room.id)
            } else {
                mayEncrypt = (try? await session.client.roomSettings(roomId: room.id).mayEncrypt) ?? false
            }
        }
    }
}
