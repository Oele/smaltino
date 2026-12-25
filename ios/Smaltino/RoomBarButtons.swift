import SwiftUI

/// The room's own buttons in the bar over its conversation, in Android's order: the call and
/// the search. (The room's info is behind its name, and the lock that says
/// whether it is encrypted before it: RoomTitle.swift.) Close together, 44 points each, in the
/// words' colour as Android's are: as iOS's own group they took some 225 points, and the
/// room's name beside them had room for three letters once its picture stood there too.
///
/// At an accessibility size of text (`large`) the bar is one row, as at the usual sizes (the
/// owner's choice, 2026-12-11; as Android's RoomBar.kt and the web's RoomView.tsx have it): the
/// way back, the room's picture, its name on one line, and in the place of these "More", iOS's
/// own menu, which holds them, in their order, and the room's info after them, apart.
///
/// In a conversation of two a call has two buttons, by voice and by video (PersonCalls.swift):
/// three with the search, for which a bar as narrow as an iPhone SE's has no room beside the
/// name (`narrow`): "More" there too.
struct RoomBarButtons: View {
    let session: Session
    let room: RoomSummary?
    var large = false
    var narrow = false
    let search: () -> Void
    /// Shows the room's info (from "More").
    var info: () -> Void = {}
    /// Says why a call could not be begun.
    let failed: (String) -> Void

    /// A call to one person being got ready: ended where the conversation is left meanwhile.
    @State private var pending: Task<Void, Never>?

    /// Whether three buttons leave the name too little room in a bar `width` wide: the way back,
    /// the picture, the lock and the least of the name stand beside them.
    @MainActor static func narrow(_ width: CGFloat) -> Bool {
        width < Touch.least + 32 + Space.m + RoomLock.titleWordsLeast + 2 * Space.xl + 3 * Touch.least
    }

    var body: some View {
        // (A call: begun here, or joined, as the room offers it.)
        let offer = room.flatMap { RoomCall.offer($0, in: session) }
        Group {
            if large || narrow && offer?.count == 2 {
                if let room, room.membership == .joined { more(room, offer) }
            } else {
                row(offer)
            }
        }
        .onDisappear {
            pending?.cancel()
            pending = nil
        }
    }

    private func row(_ offer: RoomCall?) -> some View {
        HStack(spacing: 0) {
            if let room, let offer {
                RoomCallButtons(session: session, room: room, offer: offer, place: .bar, pending: $pending, failed: failed)
            }
            Button(action: search) { Image(systemName: "magnifyingglass") }
                .accessibilityLabel(t("Search"))
                .accessibilityIdentifier("room-search")
                // (Not while parental control holds: Parental.swift.)
                .unlessParental()
        }
        .buttonStyle(RoomBarButtonStyle())
    }

    /// "More": the call, the search, and the room's info, for those in the room.
    private func more(_ room: RoomSummary, _ offer: RoomCall?) -> some View {
        Menu {
            if let offer {
                RoomCallButtons(session: session, room: room, offer: offer, place: .more, pending: $pending, failed: failed)
            }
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
struct RoomBarButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 16))
            .foregroundStyle(Theme.onSurface)
            .frame(width: Touch.least, height: Touch.least)
            .contentShape(Rectangle())
            .pressedLook(configuration.isPressed)
    }
}
