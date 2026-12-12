import SwiftUI

/// Whether a room is end-to-end encrypted, as a browser's address bar shows whether a page's
/// connection is secure: a small lock before the room's name, in the
/// name's colour, open where the room is not encrypted (RoomTitle.swift puts it there). It is a
/// button: a touch shows a small popover with what that means, as the browser's "Connection is
/// secure", and the way on from there. As Android's RoomLock.kt and the web's RoomLock.tsx.
struct RoomLock: View {
    let session: Session
    let room: RoomSummary
    /// Where the room's name stands beside it (from the lock's start: the name makes room
    /// for it), and the line under that, if there is one: about the lock's middle. A touch on
    /// them is the title's, the room's info (`LockArea`).
    let name: CGRect
    let under: CGRect?
    /// Leads on from the popover: to the room's people, or to its settings, where encryption is
    /// switched on (never here: it cannot be undone).
    let open: (InfoStart) -> Void
    @State private var showing = false
    /// How wide its drawing is drawn: wider than `width` at the accessibility sizes of text.
    @State private var drawn = RoomLock.width

    /// How wide the lock's drawing stands, before the gap to the name.
    static let width: CGFloat = 16
    /// How much room it takes before the name: the drawing and the gap after it.
    static let before: CGFloat = width + Space.xs
    /// How wide the name and the line under it are at least: so that the middle of the title,
    /// where a touch on the title as a whole lands (the tests'), is past the lock's 44 points
    /// (to 74 from the title's start) also for a short name, beside which the lock takes
    /// touches. A touch beside a short name is the title's too.
    static let titleWordsLeast: CGFloat = 120

    var body: some View {
        let words = room.isEncrypted ? t("Encrypted") : t("Not encrypted")
        Button { showing = true } label: {
            // (A drawing, sized by a type role, smaller than the name; touched over 44 points
            // about it, but not on the name or the line under it: `LockArea`.)
            Image(systemName: room.isEncrypted ? "lock" : "lock.open")
                .font(.bodySmall)
                .foregroundStyle(Theme.onSurface)
                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { drawn = max(Self.width, $0) }
                .frame(width: Self.width)
                .padding(Space.s)
                .contentShape(.interaction, LockArea(drawn: drawn, name: name, under: under))
                .contentShape(.accessibility, Rectangle())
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

/// Where the lock before a room's name is touched: `Touch.least` each way about its middle (or
/// as far as it is drawn, where that is more), but not on the name or the line under it, which
/// keep their touches for the title, the room's info, as on Android (RoomLock.kt,
/// besideTheLock) and the web. So a touch left of the lock or over it is the lock's, one right
/// of it or under it the title's; its drawing is its own as high as the name beside it. Only
/// the touch: to VoiceOver (and to a test reading its frame) it is where it is drawn. (In the
/// bar, iOS gives the title only the touches within its frame: that is as high as the bar's
/// row for this, RoomView.swift.)
private struct LockArea: Shape {
    /// How wide the drawing is drawn.
    var drawn: CGFloat
    /// The name beside it and the line under that, about its middle (`RoomLock`).
    var name: CGRect
    var under: CGRect?

    func path(in rect: CGRect) -> Path {
        let across = max(Touch.least, rect.width)
        let high = max(Touch.least, rect.height)
        let area = Path(CGRect(x: rect.midX - across / 2, y: rect.midY - high / 2, width: across, height: high))
        // The name from the drawing's end (the gap after it is the name's), but no further in
        // than its words begin, which a larger drawing reaches at the accessibility sizes; and
        // all of the line under it.
        var words = Path()
        let end = min(drawn / 2, name.minX + RoomLock.before)
        if name.maxX > end { words.addRect(CGRect(x: end, y: name.minY, width: name.maxX - end, height: name.height)) }
        if let under { words.addRect(under) }
        return area.subtracting(words.offsetBy(dx: rect.midX, dy: rect.midY))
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
                ListRow(t("Security & privacy"), leading: .icon("lock"), trailing: .chevron(), density: .compact) { go(.settings) }
                    .accessibilityHint(t("Show who may join and read"))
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
