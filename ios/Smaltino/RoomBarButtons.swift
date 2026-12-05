import SwiftUI

/// The room's own buttons in the bar over its conversation, in Android's order: the call, the
/// reading view and the search. (The room's info is behind its name, and the lock that says
/// whether it is encrypted before it: RoomTitle.swift.) Close together, 44 points each, in the
/// words' colour as Android's are: as iOS's own group they took some 225 points, and the
/// room's name beside them had room for three letters once its picture stood there too.
struct RoomBarButtons: View {
    let session: Session
    let room: RoomSummary?
    let reading: Bool
    let toggleReading: () -> Void
    let search: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            // A call: begun here, or joined (Calls.swift).
            CallStartButton(session: session, room: room)
            // (The reading view before the search, as on Android and the web.)
            Button(action: toggleReading) { Image(systemName: reading ? "book.fill" : "book") }
                .accessibilityLabel(t("Reading view"))
                .accessibilityAddTraits(reading ? .isSelected : [])
                .accessibilityIdentifier("reading-view")
            Button(action: search) { Image(systemName: "magnifyingglass") }
                .accessibilityLabel(t("Search"))
                .accessibilityIdentifier("room-search")
                // (Not while parental control holds: Parental.swift.)
                .unlessParental()
        }
        .buttonStyle(RoomBarButtonStyle())
    }
}

/// A button of the bar over a conversation: its drawing on 44 points square, as large as
/// Android's look (its "info" 19 points across; iOS's symbols at the bar's own size came out
/// a quarter larger, the camera half as wide again): a drawing, not words, so kept outside
/// the type roles. Faded while pressed, as every button of the app's own (`Pressing`).
private struct RoomBarButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 16))
            .foregroundStyle(Theme.onSurface)
            .frame(width: Touch.least, height: Touch.least)
            .contentShape(Rectangle())
            .pressedLook(configuration.isPressed)
    }
}
