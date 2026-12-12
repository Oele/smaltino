import SwiftUI

/// The room's own buttons in the bar over its conversation, in Android's order: the call, the
/// reading view and the search. (The room's info is behind its name, and the lock that says
/// whether it is encrypted before it: RoomTitle.swift.) Close together, 44 points each, in the
/// words' colour as Android's are: as iOS's own group they took some 225 points, and the
/// room's name beside them had room for three letters once its picture stood there too.
///
/// At an accessibility size of text (`large`) the bar is one row, as at the usual sizes (the
/// owner's choice, 2026-12-11; as Android's RoomBar.kt and the web's RoomView.tsx have it): the
/// way back, the room's picture, its name on one line, and in the place of these "More", iOS's
/// own menu, which holds them, in their order, and the room's info after them, apart.
struct RoomBarButtons: View {
    let session: Session
    let room: RoomSummary?
    let reading: Bool
    var large = false
    let toggleReading: () -> Void
    let search: () -> Void
    /// Shows the room's info (from "More").
    var info: () -> Void = {}

    var body: some View {
        if large {
            if let room, room.membership == .joined { more(room) }
        } else {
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

    /// "More": the call (as `CallStartButton` offers it), the reading view (ticked where it is
    /// on), the search, and the room's info, for those in the room.
    private func more(_ room: RoomSummary) -> some View {
        Menu {
            // A call: begun here, or joined; not while this app is in it (Calls.swift).
            if Calls.shared.state?.roomId != room.id || Calls.shared.state?.over == true {
                Button {
                    Task { await Calls.shared.join(session, room: room) }
                } label: {
                    Label(room.inCall.isEmpty ? t("Start a call") : t("Join the call"), systemImage: "video")
                }
                .accessibilityIdentifier("more-call")
            }
            Toggle(isOn: Binding(get: { reading }, set: { _ in toggleReading() })) {
                Label(t("Reading view"), systemImage: "book")
            }
            .accessibilityIdentifier("more-reading")
            // (Not while parental control holds: Parental.swift.)
            if !ParentalControl.shared.locked {
                Button(action: search) { Label(t("Search"), systemImage: "magnifyingglass") }
                    .accessibilityIdentifier("more-search")
            }
            Divider()
            Button(action: info) { Label(t("Room info"), systemImage: "info.circle") }
                .accessibilityIdentifier("more-info")
        } label: {
            Image(systemName: "ellipsis")
                .font(.system(size: 16))
                .foregroundStyle(Theme.onSurface)
                .frame(width: Touch.least, height: Touch.least)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(t("More"))
        .accessibilityIdentifier("room-more")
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
