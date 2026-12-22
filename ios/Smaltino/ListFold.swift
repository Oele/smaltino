import SwiftUI

/// How the room list stands beside the conversation where the screen is wide (RoomsView.swift):
/// whole, as a narrow rail of the rooms' pictures, or not at all, the conversation alone. Chosen
/// from the list's "List view" menu, and kept on the device; where the screen is narrow, one
/// stack as ever, whatever was chosen. As the web's (Chat.tsx) and Android's (ui/Panes.kt).
enum ListFold: String, CaseIterable {
    case full, compact, hidden

    /// Where it is kept on the device: how it stands, and how it stood before it was hidden,
    /// which "Show the list" brings back.
    static let key = "listFold"
    static let shownKey = "listFoldShown"

    /// The words of its choice in the "List view" menu.
    var words: String {
        switch self {
        case .full: t("Full list")
        case .compact: t("Compact list")
        case .hidden: t("Hide the list")
        }
    }

    /// How wide the list's column is, in points: the list's own 320 (about the web's 21 rem),
    /// Material's 80 of a navigation rail, or nothing.
    var width: CGFloat {
        switch self {
        case .full: 320
        case .compact: 80
        case .hidden: 0
        }
    }

    /// The way with more of the list than this one (hidden, compact, full), if there is one.
    var more: ListFold? {
        switch self {
        case .full: nil
        case .compact: .full
        case .hidden: .compact
        }
    }

    /// The way with less of the list than this one, if there is one.
    var less: ListFold? {
        switch self {
        case .full: .compact
        case .compact: .hidden
        case .hidden: nil
        }
    }
}

/// For the tests (`--tell-motion`, MotionTold.swift): the width of the list's column as it is
/// drawn, each frame while it moves, counted where it is between two of the three. Behind the
/// column, moved by SwiftUI as the column is, by the same animation (or none). (A view: the
/// body of a modifier that is Animatable was not seen called, and the column's own size, as
/// `onGeometryChange` reads it, is only ever its widths before and after.)
struct FoldMotionProbe: View, Animatable {
    var width: CGFloat

    var animatableData: CGFloat {
        get { width }
        set { width = newValue }
    }

    var body: some View {
        let _ = MotionTold.drawn(width)
        Color.clear
    }
}

/// The "List view" menu: the list whole, compact or hidden, the one that holds ticked (iOS's
/// own, as the conversation filter's). The drawing of a sidebar, in the words' colour; `touch`:
/// touched over 44 points, where it stands outside a bar (the rail's top). To VoiceOver (and
/// Voice Control, Switch Control) it is adjustable as well, its value the way the list stands:
/// a swipe up shows more of the list (hidden, compact, full), a swipe down less, without the
/// menu.
struct ListViewMenu: View {
    @Binding var fold: ListFold
    var touch = false
    /// Whether VoiceOver's place is here: see `FoldSwiped`.
    @AccessibilityFocusState private var focused: Bool

    var body: some View {
        Menu {
            Picker(t("List view"), selection: $fold) {
                ForEach(ListFold.allCases, id: \.self) { Text($0.words).tag($0) }
            }
            .pickerStyle(.inline)
        } label: {
            Image(systemName: "sidebar.left").touchFrame(touch)
        }
        .menuOrder(.fixed)
        .tint(Theme.onSurface)
        .accessibilityLabel(t("List view"))
        .accessibilityValue(fold.words)
        .accessibilityAdjustableAction { direction in
            let next = direction == .increment ? fold.more : direction == .decrement ? fold.less : nil
            guard let next else { return }
            FoldSwiped.now()
            fold = next
        }
        .accessibilityFocused($focused)
        .accessibilityIdentifier("list-view")
        // (The rail's own stands while the list is compact; the bar's while it is whole.)
        .modifier(FoldSwiped.Here(shown: touch ? fold == .compact : fold == .full, said: t("List view"), focused: $focused))
    }
}

/// VoiceOver's place after its swipe up or down on "List view" (the adjustable action) changed
/// how the list stands: the "List view" swiped on went with the old way (the rail's, or the
/// bar's over the list whole), and VoiceOver's place with it, to wherever iOS put it (a banner
/// in the list, past which a swipe back did not reach the bar). So the "List view" that stands
/// for the new way, or "Show the list" where the list is hidden, takes it, so that the next
/// swipe goes on from there.
enum FoldSwiped {
    @MainActor private static var at: Date?

    @MainActor static func now() { at = .now }

    /// Whether the list's way was swiped just now.
    @MainActor static var recent: Bool { at.map { Date.now.timeIntervalSince($0) < 2 } ?? false }

    /// Takes VoiceOver's place for what it is on (VoiceOver knows it as `said`), once it
    /// stands (`shown`) after a swipe: each one that comes then, as long as it stays (SwiftUI
    /// may make the one in the rail twice as the list moves, the first gone again at once).
    struct Here: ViewModifier {
        let shown: Bool
        let said: String
        var focused: AccessibilityFocusState<Bool>.Binding

        func body(content: Content) -> some View {
            content.task(id: shown) {
                guard shown, FoldSwiped.recent else { return }
                // (Once it has come in: a bar that was hidden comes as it moves.)
                try? await Task.sleep(for: .milliseconds(300))
                // And back to it while iOS settles VoiceOver after the change, which moves it on
                // once the list has moved (to the first of what is new, a banner beside it, about
                // a second after): for about three seconds.
                for _ in 0..<10 where !Task.isCancelled {
                    let on = (UIAccessibility.focusedElement(using: .notificationVoiceOver) as? NSObject)?.accessibilityLabel
                    if on != said {
                        focused.wrappedValue = false
                        try? await Task.sleep(for: .milliseconds(50))
                        focused.wrappedValue = true
                    }
                    try? await Task.sleep(for: .milliseconds(250))
                }
            }
        }
    }
}

extension View {
    /// Touched over 44 points where `touch` says so (`Touch.least`), in a frame of its own
    /// that takes that room (in a rail, one under the other; `touchArea` grows the touch alone).
    @ViewBuilder func touchFrame(_ touch: Bool) -> some View {
        if touch {
            frame(minWidth: Touch.least, minHeight: Touch.least).contentShape(Rectangle())
        } else {
            self
        }
    }
}

/// The way back to the list where it was hidden: at the start of the bar over what stands
/// beside it (the conversation, the search, what to do), the drawing of the "List view" menu.
struct ShowListButton: View {
    let show: () -> Void
    /// Whether VoiceOver's place is here: after a swipe down on "List view" hid the list
    /// (`FoldSwiped`).
    @AccessibilityFocusState private var focused: Bool

    var body: some View {
        Button(action: show) { Image(systemName: "sidebar.left") }
            .tint(Theme.onSurface)
            .accessibilityLabel(t("Show the list"))
            .accessibilityFocused($focused)
            .accessibilityIdentifier("show-list")
            .modifier(FoldSwiped.Here(shown: true, said: t("Show the list"), focused: $focused))
    }
}

/// The list made compact: a rail as wide as Material's navigation rail, of the rooms the list
/// shows, in its order (its sections one after another, a line between them, none folded away:
/// a heading to unfold would not fit), each by its picture (`RailRoom`). What stands over it
/// (the account, the list's view, the search, the "+") is the rooms screen's
/// (RoomsView.swift).
struct RoomRail: View {
    let session: Session
    /// The rooms, by the sections of the list.
    let sections: [[RoomSummary]]
    /// The one that is open, lit.
    let chosen: String?
    /// Asks for more of the list, where it has more (`moreAt` names how far it is now): at its
    /// foot, as the list's own does.
    var more: (() -> Void)?
    var moreAt: [Int] = []
    let open: (RoomSummary) -> Void

    var body: some View {
        ScrollView {
            LazyVStack(spacing: Space.xs) {
                ForEach(Array(sections.enumerated()), id: \.offset) { at, rooms in
                    if at > 0 {
                        Rectangle().fill(Theme.outlineVariant).frame(height: 1)
                            .padding(.horizontal, Space.l)
                            .padding(.vertical, Space.xs)
                            .accessibilityHidden(true)
                    }
                    ForEach(rooms) { room in
                        RailRoom(session: session, room: room, chosen: room.id == chosen) { open(room) }
                    }
                }
                if let more {
                    ProgressView().frame(maxWidth: .infinity).task(id: moreAt) { more() }
                }
            }
            .padding(.vertical, Space.s)
        }
        .scrollIndicators(.hidden)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Palette.page)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(t("Rooms"))
        .accessibilityIdentifier("list-rail")
    }
}

/// A room in the rail: its picture (40), and on it what its row says beside its time: how much
/// waits to be read at its top corner (a count, red and with "@" where the user was named, or
/// the dot of a room marked as unread or an invitation), a call going on and a bell struck
/// through at its foot. Lit as chosen where it is open. To VoiceOver its name and what those
/// say; its name in a tooltip for a pointer, and large where it is held at the largest sizes
/// of text. A touch opens it, as its row does.
struct RailRoom: View {
    let session: Session
    let room: RoomSummary
    let chosen: Bool
    let open: () -> Void

    private var name: String { room.name.isEmpty ? t("Unnamed room") : room.name }
    private var invited: Bool { room.membership == .invited }
    private var unread: UInt64 { room.unreadNotifications > 0 ? room.unreadNotifications : room.unreadMessages }
    private var named: Bool { room.unreadMentions > 0 }

    var body: some View {
        Button(action: open) {
            Avatar(session: session, id: room.id, name: name,
                   mxc: invited ? Shown.shared.invitationPicture(room.avatarUrl) : room.avatarUrl)
                .overlay(alignment: .topTrailing) { waiting.alignmentGuide(.top) { $0.height / 2 }.alignmentGuide(.trailing) { $0.width / 2 } }
                .overlay(alignment: .bottomTrailing) { marks }
                .padding(.vertical, Space.s)
                .frame(maxWidth: .infinity)
                .background {
                    if chosen { RoundedRectangle(cornerRadius: Radius.l).fill(Theme.secondaryContainer).padding(.horizontal, Space.s) }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(name)
        .accessibilityLabel(said)
        .accessibilityAddTraits(chosen ? .isSelected : [])
        .accessibilityShowsLargeContentViewer { Text(name) }
        .accessibilityIdentifier("rail \(room.name)")
    }

    /// How much waits: a count, or a dot.
    @ViewBuilder private var waiting: some View {
        if unread > 0 && !invited {
            let count = unread > 99 ? "99+" : "\(unread)"
            Badge(text: named ? "@\(count)" : count, named: named)
        } else if room.markedUnread || invited {
            Circle().fill(Theme.primary).frame(width: 10, height: 10)
        }
    }

    /// A call going on, and a bell struck through where the user muted it, on a small ground
    /// of the page's at the picture's foot.
    @ViewBuilder private var marks: some View {
        let calling = !room.inCall.isEmpty
        if calling || room.isMuted {
            HStack(spacing: Space.xxs) {
                if room.isMuted {
                    Image(systemName: "bell.slash").font(.labelSmall).foregroundStyle(Theme.onSurfaceVariant)
                }
                if calling {
                    Image(systemName: "video.fill").font(.labelSmall).foregroundStyle(Theme.primary)
                }
            }
            .padding(Space.xxs)
            .background(Capsule().fill(Palette.page))
            .offset(x: Space.xs, y: Space.xs)
        }
    }

    /// What VoiceOver says of it: its name, then what its picture shows, as the list's row says it.
    private var said: String {
        var parts = [name]
        if invited { parts.append(t("Invitation")) }
        if unread > 0 && !invited {
            parts.append(named ? t("{unread} unread, with a mention of you", ["unread": unread]) : t("{unread} unread", ["unread": unread]))
        } else if room.markedUnread {
            parts.append(t("Marked as unread"))
        }
        if !room.inCall.isEmpty { parts.append(t("A call is going on")) }
        if room.isMuted { parts.append(t("Muted")) }
        return parts.joined(separator: ", ")
    }
}
