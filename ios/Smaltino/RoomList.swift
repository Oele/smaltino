import SwiftUI

/// What is chosen about the room list for as long as its session is on screen, where the
/// list and what its "+" starts both reach it. As Android keeps it beside its screens
/// (MainActivity.kt, `Chat`).
@Observable @MainActor
final class ListState {
    /// The space chosen above the list, if one is: the list then holds its rooms only, and
    /// a room made from the "+" goes into it unless that is changed.
    var space: String?
    fileprivate var filters: [RoomListFilter] = []
    /// The user's own lists (OwnLists.swift), and which of them is shown, whatever space is chosen.
    let own = OwnLists()

    /// The space whose rooms the list holds: none while a list of the user's own is shown.
    var shownSpace: String? { own.shown == nil ? space : nil }

    func show(space: String?) {
        own.choose(nil)
        self.space = space
    }

    /// Whether a sheet of the list's own lies over it: a space's info, or something about a
    /// list of the user's own; and it is gone.
    var covered: Bool { looking != nil || own.asked != nil }
    func uncover() {
        looking = nil
        own.asked = nil
        own.deleting = nil
    }

    /// The core intersects the choices before paging. Invitations stand alone, and
    /// selecting one kind of joined conversation replaces the other.
    fileprivate func toggle(_ choice: RoomListFilter) {
        if filters.contains(choice) {
            filters.removeAll { $0 == choice }
        } else if choice == .invitations || filters.contains(.invitations) {
            filters = [choice]
        } else {
            if choice == .direct || choice == .rooms {
                filters.removeAll { $0 == .direct || $0 == .rooms }
            }
            filters.append(choice)
        }
    }

    fileprivate private(set) var scope: RoomScope?
    fileprivate private(set) var result: RoomList?
    @ObservationIgnored private var subscription: RoomListSubscription?

    fileprivate func show(_ scope: RoomScope, for client: Client) {
        guard self.scope != scope else { return }
        // (Where only what a list of the user's own holds has changed, the rooms shown stay
        // until those it holds now are there.)
        let before = result(for: scope)
        stopFiltering()
        self.scope = scope
        result = before
        subscription = client.subscribeFilteredRooms(filters: scope.filters, roomIds: scope.roomIds, query: "",
                                                       listener: RoomListHeard { [weak self] list in
            onMain {
                guard self?.scope == scope else { return }
                self?.result = list
            }
        })
    }

    /// What the list holds, where it was asked for `scope`, or for what the same list of the
    /// user's own held before.
    fileprivate func result(for scope: RoomScope) -> RoomList? {
        guard let asked = self.scope else { return nil }
        return asked == scope || (scope.list != nil && asked.list == scope.list && asked.filters == scope.filters) ? result : nil
    }

    fileprivate func showMore() { subscription?.showMore() }

    /// The joins of a space's rooms from the list, by room: a row out of sight is let go of.
    @ObservationIgnored private var joins: [String: RoomJoin] = [:]

    func join(of roomId: String) -> RoomJoin {
        if let known = joins[roomId] { return known }
        let made = RoomJoin(inList: true)
        joins[roomId] = made
        return made
    }

    func stopFiltering() {
        subscription?.cancel()
        subscription = nil
        scope = nil
        result = nil
    }

    /// The space looked at closely, over the list (SpaceInfo.swift).
    var looking: LookedAtSpace?
    /// A space that was made or joined here: chosen above the list once the list has it.
    var awaited: String?
    /// How many rooms were made from here: the chosen space's rooms are asked again after
    /// each, as the list has a new room before its space says that it holds it.
    var made = 0
    /// How much is heard of each room, as last asked or chosen: ticked in the room's menu in
    /// the list, which is laid out from what is known when it opens (as a person's menu is:
    /// PersonMenu.swift). Asked as a room's row comes into sight, and again whenever sync
    /// brings the account's rules (so that the menu shows a choice made on another device the
    /// next time it opens: iOS does not change a menu that is open); the room's info says it
    /// here too, so that a choice in either shows in the other.
    var heard: [String: Tending] = [:]
}

/// The conversation that is on screen, if one is: where the app comes back to when it is
/// started again, kept for each account. Signing out forgets it. As on Android (Account.kt,
/// `openRoom`).
enum OpenRoom {
    private static func key(_ userId: String) -> String { "open-room:\(userId)" }

    static func kept(for userId: String) -> String? { UserDefaults.standard.string(forKey: key(userId)) }

    static func keep(_ roomId: String?, for userId: String) {
        guard roomId != kept(for: userId) else { return }
        if let roomId {
            UserDefaults.standard.set(roomId, forKey: key(userId))
        } else {
            UserDefaults.standard.removeObject(forKey: key(userId))
        }
    }

    static func forget(_ userId: String) { UserDefaults.standard.removeObject(forKey: key(userId)) }
}

/// The sections folded in All, kept on this device; but for the invitations, which stand open
/// until the user folds them and again once a new one comes: the core says so (`invites.rs`).
/// Filtered results stay expanded.
private enum Arranged {
    private static let foldedKey = "rooms-folded"

    static var folded: Set<String> {
        get { Set(UserDefaults.standard.stringArray(forKey: foldedKey) ?? ["Low priority"]) }
        set { UserDefaults.standard.set(newValue.sorted(), forKey: foldedKey) }
    }
}

/// A section of the list: what it is called (in English: it is shown translated, and kept
/// by this name when it is folded away), and which rooms it holds.
private struct Shelf {
    let title: String
    var hasHeading = true
    let holds: (RoomSummary) -> Bool
}

private let invites = "Invites"

/// Everything in one list, with only the invitations apart (they wait for an answer), and
/// what was put aside last, here too.
private let conversationSections: [Shelf] = [
    Shelf(title: invites) { $0.membership == .invited },
    Shelf(title: "Conversations", hasHeading: false) { $0.membership != .invited && !$0.isLowPriority },
    Shelf(title: "Low priority") { $0.membership != .invited && $0.isLowPriority },
]

private struct RoomScope: Equatable {
    let filters: [RoomListFilter]
    let roomIds: [String]?
    /// Which choice of a list of the user's own the rooms are of, if they are.
    let list: Int?
}

private extension RoomListFilter {
    var name: String {
        switch self {
        case .all: "All conversations"
        case .unread: "Unread"
        case .direct: "DMs"
        case .favourites: "Favourites"
        case .rooms: "Rooms"
        case .mentions: "Mentions"
        case .invitations: "Invitations"
        }
    }

    static let choices: [Self] = [.unread, .direct, .rooms, .favourites, .mentions, .invitations]
}

/// The rooms of a space, as the server last said.
private struct SpaceRooms {
    let space: String
    let rooms: [PublicRoom]
    let ids: [String]

    init(space: String, rooms: [PublicRoom]) {
        self.space = space
        self.rooms = rooms
        ids = rooms.map(\.id).sorted()
    }
}

/// What decides when a space's rooms are asked for again: another space chosen, a room
/// joined or left, a room made here.
private struct SpaceAsked: Equatable {
    let space: String?
    let joined: Int
    let made: Int
}

/// The inherited mode can change with membership or encryption as well as account rules.
struct HearingAsked: Equatable {
    let room: String
    let rules: Int
    let group: Bool?
    let encrypted: Bool?

    init(_ id: String, _ rules: Int, _ summary: RoomSummary?) {
        room = id
        self.rules = rules
        group = summary?.groupNotifications
        encrypted = summary?.isEncrypted
    }
}

/// The list as it is when no name narrows it down: the spaces to choose from, and how
/// many rooms the user is in. (A search narrows the core's list itself, spaces and all.)
private struct Whole: Equatable {
    var spaces: [RoomSummary] = []
    var joined = 0
}

/// How much waits to be read in a room, as its row counts it.
private func waiting(in room: RoomSummary) -> UInt64 {
    if room.membership == .invited { return 0 }
    return max(room.markedUnread ? 1 : 0, room.unreadNotifications > 0 ? room.unreadNotifications : room.unreadMessages)
}

/// The rooms screen shows conversations by last activity, with invitations and low-priority
/// rooms in sections that fold away. It offers filters for the conversations, a
/// space to narrow it down to, the space's other rooms to join, and the rooms that were
/// left, at its end. A long press on a room offers what can be done about it. As on Android
/// (ui/Rooms.kt). `notices` are the lines above everything; `sought` is the name the list
/// is narrowed down to, if any.
struct RoomListView<Notices: View>: View {
    let session: Session
    let sought: String
    @Binding var path: [String]
    /// The room lit as the one that is open: where the conversation stands beside the list.
    var chosen: String?
    /// How the list stands beside the conversation (ListFold.swift): whole; compact, the rooms
    /// by their pictures only, in a rail, without what stands over them; or hidden, nothing to
    /// see or reach (what the list does as it comes and keeps, it does all the same).
    var fold = ListFold.full
    @ViewBuilder let notices: () -> Notices

    @State private var folded = Arranged.folded
    /// The first choice needs the width left over once Clear has appeared (what its chip is
    /// known by in the row).
    @State private var revealAfterClear: String?
    /// The room that leaving was chosen for, and whether that is being asked once more.
    @State private var asked: RoomSummary?
    @State private var leaving = false
    @State private var report: RoomReport?
    @State private var reported: UUID?
    /// What went wrong doing something about a room, said above the list.
    @State private var problem: String?
    /// The rooms the user has left, asked again as the list changes; and whether they are shown.
    @State private var left: [LeftRoom] = []
    @State private var showingLeft = false
    /// The rooms of a space as the server last said. While another space's are asked for, the
    /// list stays as it was (the whole list, or the space's before), and narrows when they
    /// come: not emptied for the moment the server takes. As on Android and the web.
    @State private var inSpace: SpaceRooms?
    @State private var spaceProblem: String?
    /// Whether that is why the space's rooms could not be had (and not a room of it joined);
    /// and whether they are asked for again after that ("Try again").
    @State private var spaceFailed = false
    @State private var askingAgain = false
    @State private var whole = Whole()
    /// Whether the conversation that was open was looked for, at the start; and which it was.
    @State private var cameBack = false
    @State private var restored: String?
    /// How often sync brought the account's rules for what is heard while the list was on
    /// screen: each row asks again how much is heard of its room then.
    @State private var rules = 0

    private var state: ListState { session.listState }
    private var narrowed: Bool { !sought.trimmed.isEmpty }

    /// Spaces are groups of rooms, not conversations: they are not in the list themselves.
    /// One of them can be chosen above it.
    private var joinedSpaces: [RoomSummary] { session.rooms.filter { $0.isSpace && $0.membership == .joined } }
    private var spaces: [RoomSummary] { narrowed ? whole.spaces : joinedSpaces }

    /// The rooms the list is narrowed down to: the chosen space's, or while the server is asked
    /// for those, the space's before; nil when none is chosen, and while the server is asked
    /// for the first space's (the whole list stays).
    private var within: [PublicRoom]? {
        guard state.shownSpace != nil else { return nil }
        return inSpace?.rooms
    }

    /// Whether the chosen space's rooms are being asked for, with the list as it was meanwhile.
    private var asking: Bool {
        guard let space = state.shownSpace else { return false }
        return inSpace?.space != space || askingAgain
    }

    /// The base subscription also feeds notifications, the Space picker and open rooms.
    /// A separate subscription applies the selected scope before paginating the room list.
    private var scope: RoomScope {
        RoomScope(filters: state.filters, roomIds: state.own.shown?.roomIds ?? (state.space == nil ? nil : inSpace?.ids), list: state.own.key)
    }

    private var scopedResult: RoomList? { state.result(for: scope) }
    private var loaded: Bool { scopedResult != nil }
    private var growsBaseList: Bool { state.filters.isEmpty && state.space == nil && state.own.shown == nil && session.hasMore }
    private var hasMore: Bool { (scopedResult?.hasMore ?? false) || growsBaseList }

    private func showMore() {
        if scopedResult?.hasMore == true { state.showMore() }
        if growsBaseList { session.showMore() }
    }

    /// The chosen space's rooms to join. (Not one that the list has as joined by now: the space
    /// is asked again for that, which takes a moment, and it would stand in both.)
    private var more: [PublicRoom] {
        guard !narrowed, state.filters.isEmpty, let within else { return [] }
        let joined = Set((session.rooms + (scopedResult?.rooms ?? [])).filter { $0.membership == .joined }.map(\.id))
        return within.filter { !$0.joined && !joined.contains($0.id) }
    }

    /// Whether the chosen space is no longer one the user is in.
    private var gone: Bool {
        guard let space = state.space, !narrowed else { return false }
        return !joinedSpaces.contains { $0.id == space }
    }

    private var canFold: Bool { state.filters.isEmpty && !narrowed }

    /// Whether a section is folded away under its heading.
    private func isFolded(_ shelf: Shelf) -> Bool {
        guard shelf.hasHeading, canFold else { return false }
        return shelf.title == invites ? scopedResult?.invitationsFolded == true : folded.contains(shelf.title)
    }

    var body: some View {
        let shown = scopedResult?.rooms ?? []
        let shelves = (state.filters.isEmpty ? conversationSections : [])
            .map { (shelf: $0, rooms: shown.filter($0.holds)) }
            .filter { !$0.rooms.isEmpty }
        Group {
            switch fold {
            case .hidden:
                Color.clear.accessibilityHidden(true)
            case .compact:
                // (Its sections one after another, none folded away; or what a filter left.)
                RoomRail(session: session, sections: state.filters.isEmpty ? shelves.map(\.rooms) : [shown], chosen: chosen,
                         more: hasMore ? showMore : nil, moreAt: [shown.count, growsBaseList ? session.rooms.count : 0]) {
                    openRow($0)
                }
            case .full:
                list(shown: shown, shelves: shelves)
            }
        }
        .modifier(ReportingRoom(session: session, report: $report, problem: $problem) { reported = UUID() })
        .modifier(OwnListsAsked(session: session, own: state.own) { list in tend { try await $0.deleteOwnList(name: list.name) } })
        .task(priority: .medium) { await state.own.follow(session.client) }
        .toast(reported == nil ? nil : t("Reported."), id: "said")
        .task(id: reported) {
            guard reported != nil else { return }
            try? await Task.sleep(for: .seconds(4))
            if !Task.isCancelled { reported = nil }
        }
        .alert(t("Leave {name}?", ["name": named(asked)]), isPresented: $leaving, presenting: asked) { room in
            Button(t("Leave"), role: .destructive) {
                tend {
                    try await $0.leaveRoom(roomId: room.id)
                    // (What lay ready to be sent there is no longer kept: LaidReady.swift.)
                    LaidReady.left(room.id, for: session.userId)
                }
            }
            Button(t("Cancel"), role: .cancel) {}
        } message: { _ in
            // (Not "a new invitation": a public room is joined again without one.)
            Text(t("You will stop receiving its messages."))
        }
        .sheet(isPresented: $showingLeft) {
            LeftRooms(session: session, left: $left) { roomId in
                showingLeft = false
                path = [roomId]
            }
        }
        // The rooms left are asked again as the list changes. The list can change before a
        // room counts as left here (sync can tell of a leave before the leave's own answer
        // is in): asked again after a moment, and after a longer one. As on Android.
        .task(id: session.rooms.map(\.id)) {
            for wait in [0, 1500, 3500] {
                try? await Task.sleep(for: .milliseconds(wait))
                guard !Task.isCancelled, let now = try? await session.client.leftRooms() else { return }
                left = now
            }
        }
        // The chosen space's rooms, asked again when a room was joined or left, and when
        // one was made here.
        .task(id: SpaceAsked(space: state.space, joined: whole.joined, made: state.made)) { await askSpace() }
        // Register this observer at normal priority. It can wait on the SDK's event handler lock at sign-in.
        .task(priority: .medium) { await followHearing(session.client) { rules += 1 } }
        .onChange(of: session.rooms, initial: true) { settle() }
        .onChange(of: scope, initial: true) { state.show(scope, for: session.client) }
        .onChange(of: sought) { settle() }
        .onChange(of: state.awaited) { settle() }
        // A space that was left is no longer chosen. (Once that has stood for a moment:
        // the list is without it for an instant while a search is taken away, too.)
        .task(id: gone) {
            guard gone else { return }
            try? await Task.sleep(for: .seconds(2))
            if !Task.isCancelled { state.space = nil }
        }
        // A new start of the app begins where the last one was: in the conversation that
        // was open, if one was.
        .onAppear {
            guard !cameBack else { return }
            cameBack = true
            // (Not while parental control holds: the room that was open may not be one it allows.
            // Nor when the app was started for something shared: the list, to choose from.)
            ShareInbox.shared.look()
            guard path.isEmpty, !session.client.parental().locked, ShareInbox.shared.waiting == nil,
                  let roomId = OpenRoom.kept(for: session.userId) else { return }
            restored = roomId
            var atOnce = Transaction()
            atOnce.disablesAnimations = true
            withTransaction(atOnce) { path = [roomId] }
        }
        .onChange(of: path) {
            OpenRoom.keep(path.last, for: session.userId)
            if path != restored.map({ [$0] }) { restored = nil }
        }
        // Come back to, and left in the meantime (on another device): the list again.
        .onChange(of: left) {
            guard let restored, path == [restored], left.contains(where: { $0.roomId == restored }) else { return }
            path = []
        }
    }

    /// The list itself: what stands over it, then its rooms, in their sections.
    private func list(shown: [RoomSummary], shelves: [(shelf: Shelf, rooms: [RoomSummary])]) -> some View {
        List {
            Group {
                notices()
                if !spaces.isEmpty { spacesBar }
                conversationFilter
                if let problem {
                    ErrorText(problem, id: "list-problem").listRowSeparator(.hidden)
                }
                if let spaceProblem, state.shownSpace != nil {
                    // (The space's rooms that could not be had are asked for again; a room of it
                    // that could not be joined is joined again by its own button.)
                    ErrorText(spaceProblem, id: "list-problem", retry: spaceFailed ? askSpaceAgain : nil)
                        .listRowSeparator(.hidden)
                }
                // While the rooms come (the core has not handed over its list yet): rows in
                // their shape, as many as a screen holds. (While a space's rooms are asked for,
                // the list as it was, under the spaces' loading bar.)
                if !loaded {
                    LoadingRows(shape: .twoLine, count: 8, words: t("Loading your conversations…")).stateRow()
                }
                // Nothing to show: said at the list's top, where rooms would be (the empty list
                // itself is a page, below). Where a filter left nothing, as a page there too, with
                // the way out of it, as Element X has it: "Show all" (the space chosen stays).
                if let hint = hint(nothing: shown.isEmpty), hint != t("No conversations yet.") {
                    if !state.filters.isEmpty {
                        EmptyState(text: hint, size: .page, symbol: "line.3.horizontal.decrease.circle",
                                   action: (t("Show all"), { state.filters = [] }), id: "rooms-filtered-none")
                            // (Its button drawn as one, in the accent: a row's own would be the
                            // row's words, the whole row touched.)
                            .buttonStyle(.borderless)
                            .stateRow()
                    } else if let list = state.own.shown, !narrowed {
                        // A list of the user's own with nothing in it: with the way to put something in it.
                        EmptyState(text: hint, size: .page, symbol: "list.bullet",
                                   action: ParentalControl.shared.locked ? nil : (t("Choose conversations"), { state.own.asked = .edit(list) }), id: "own-list-empty")
                            .buttonStyle(.borderless)
                            .stateRow()
                    } else {
                        EmptyState(text: hint).stateRow()
                    }
                }
                if !state.filters.isEmpty {
                    ForEach(shown) { room in row(room) }
                }
                ForEach(shelves, id: \.shelf.title) { shelf, rooms in
                    // Only invitations and low-priority rooms have a heading to fold.
                    let closed = isFolded(shelf)
                    Section {
                        if !closed {
                            ForEach(rooms) { room in row(room) }
                        }
                    } header: {
                        if shelf.hasHeading {
                            if canFold {
                                heading(shelf.title, closed: closed, holds: rooms.count, unread: rooms.reduce(0) { $0 + waiting(in: $1) })
                            } else {
                                SectionHeader(t(shelf.title)).accessibilityIdentifier("section-\(shelf.title)")
                            }
                        }
                    }
                }
                if !more.isEmpty {
                    // (Not folded away: it is there only while a space is chosen, and short.)
                    Section {
                        ForEach(more, id: \.id) { room in offered(room) }
                    } header: {
                        SectionHeader(t("More in this space"))
                            .accessibilityIdentifier("section-More in this space")
                    }
                }
                if hasMore {
                    ProgressView()
                        .frame(maxWidth: .infinity)
                        .task(id: [shown.count, growsBaseList ? session.rooms.count : 0]) { showMore() }
                }
                // The rooms left, apart from the list.
                if !left.isEmpty && !narrowed && state.space == nil && state.own.shown == nil && state.filters.isEmpty {
                    Button(t("Rooms you left ({n})", ["n": left.count])) { showingLeft = true }
                        .buttonStyle(.borderless)
                        .font(.labelLarge)
                        .frame(minHeight: Touch.least)
                        .listRowSeparator(.hidden)
                        .accessibilityIdentifier("rooms-left")
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        // (Its rows and headers of the height they have, as the lists of people: ListRow.swift.)
        .listOfRows()
        .surfaces()
        // A room that something new was said in moves up to its place; rooms come, go and
        // fold away as rows do (`listMotion`).
        .listMotion(state.filters.isEmpty ? rows(shelves) : shown.map(\.id))
        // A new account can still choose filters behind the empty state.
        .overlay {
            if hint(nothing: shown.isEmpty) == t("No conversations yet.") {
                EmptyState(text: t("No conversations yet."), size: .page,
                           symbol: "bubble.left.and.bubble.right", id: "rooms-none")
                    .allowsHitTesting(false)
            }
        }
    }

    /// What the list shows, in order, by name: the headings of `shelves` and the rooms
    /// under those not folded away, then the chosen space's other rooms.
    private func rows(_ shelves: [(shelf: Shelf, rooms: [RoomSummary])]) -> [String] {
        var rows: [String] = []
        for (shelf, rooms) in shelves {
            rows.append(shelf.title)
            if !isFolded(shelf) { rows += rooms.map(\.id) }
        }
        return rows + more.map(\.id)
    }

    private func named(_ room: RoomSummary?) -> String {
        let name = room?.name ?? ""
        return name.isEmpty ? t("Unnamed room") : name
    }

    /// What to say in place of a list that holds nothing.
    private func hint(nothing: Bool) -> String? {
        guard nothing, more.isEmpty, !asking, !spaceFailed, !hasMore, loaded else { return nil }
        if !state.filters.isEmpty { return t("No conversations match this filter.") }
        if narrowed { return t("No room with that name.") }
        if state.own.shown != nil { return t("Nothing in this list yet.") }
        return state.space != nil ? t("You are in none of this space's rooms yet.") : t("No conversations yet.")
    }

    /// One room of the list: an invitation with its answers, which opens at a touch (what the
    /// room is, who invited: `InvitationView`); or a room that opens at a touch and offers what
    /// can be done about it after a long press.
    @ViewBuilder private func row(_ room: RoomSummary) -> some View {
        if room.membership == .invited {
            InvitationRow(session: session, room: room, open: { path.append(room.id) }, joined: {
                // A space is no conversation to open: it is chosen above the list, once
                // the list has it.
                if room.isSpace { state.awaited = room.id } else { path.append(room.id) }
            })
        } else {
            // (A button rather than a link: without the link's arrow at the row's end, the
            // time and what is unread stand at the edge, as on Android. No lines between the
            // rows, which Android has none of: ListRow.)
            RoomRow(session: session, room: room, chosen: room.id == chosen) { openRow(room) }
                .accessibilityIdentifier("room \(room.name)")
                // (Lifted for its menu in the shape it lights in.)
                .contentShape(.contextMenuPreview, InsetRow())
                .contextMenu { tending(room) }
                // (How much is heard of it, for its menu to tick: asked before the menu opens,
                // and again as the account's rules come.)
                .task(id: HearingAsked(room.id, rules, room), priority: .medium) {
                    await askHearing(room.id)
                }
        }
    }

    /// The header of a section, which folds it away and back. Folded away it says how many
    /// rooms it holds ("Rooms (4)"), and how much in them waits to be read in a badge at its
    /// end, in line with the rows' badges. As on Android and the web. (To VoiceOver its
    /// name, and folded, how many and what waits as its value.)
    private func heading(_ title: String, closed: Bool, holds: Int, unread: UInt64) -> some View {
        let badge = closed && unread > 0 ? AnyView(UnreadBadge(count: unread)) : nil
        let said = unread > 0 ? "\(holds), \(t("{unread} unread", ["unread": unread]))" : "\(holds)"
        return SectionHeader(expanded: !closed, fold: { fold(title, closed: closed) }, named: t(title), badge: badge) {
            Text(closed ? "\(t(title)) (\(holds))" : t(title))
        }
        .accessibilityValue(closed ? said : "")
        .accessibilityIdentifier("section-\(title)")
    }

    /// What the user can do about a room from the list: keep it among the favourites, put
    /// it aside, mark it as unread or read, and choose how much to hear of it. Reporting
    /// and leaving both ask first and appear in red in iOS's own context menu (6.4).
    @ViewBuilder private func tending(_ room: RoomSummary) -> some View {
        let unread = room.markedUnread || room.unreadMessages > 0 || room.unreadNotifications > 0
        Button {
            tend { try await $0.setFavourite(roomId: room.id, favourite: !room.isFavourite) }
        } label: {
            Label(room.isFavourite ? t("Remove from favourites") : t("Add to favourites"),
                  systemImage: room.isFavourite ? "star.slash" : "star")
        }
        .accessibilityIdentifier("room-favourite")
        // Put aside, last in the list; a favourite no more (and the other way round).
        Button {
            tend { try await $0.setLowPriority(roomId: room.id, low: !room.isLowPriority) }
        } label: {
            Label(room.isLowPriority ? t("Remove from low priority") : t("Mark as low priority"),
                  systemImage: room.isLowPriority ? "arrow.up.to.line" : "arrow.down.to.line")
        }
        .accessibilityIdentifier("room-low-priority")
        // The user's own lists it is in (OwnLists.swift). (Those stay as they are while parental control holds.)
        if room.membership == .joined {
            Button { state.own.asked = .holding(room) } label: { Label(t("Lists…"), systemImage: "list.bullet") }
                .accessibilityIdentifier("room-lists")
                .unlessParental()
        }
        Button {
            tend { try await $0.markRoomUnread(roomId: room.id, unread: !unread) }
        } label: {
            Label(unread ? t("Mark as read") : t("Mark as unread"), systemImage: unread ? "envelope.open" : "envelope.badge")
        }
        .accessibilityIdentifier("room-unread")
        // How much is heard of it: the choices of its info, in a menu of their own, the one that
        // holds ticked as every choice in iOS's menus here is (and none until that is known).
        let heard = state.heard[room.id]
        Menu {
            ForEach(hearingChoices(heard), id: \.name) { how, name, words in
                Button { hear(room, how) } label: {
                    if heard?.hasChosen(how) == true { Label(words, systemImage: "checkmark") } else { Text(words) }
                }
                .accessibilityIdentifier("room-hear-\(name)")
            }
        } label: {
            Label(t("Notifications"), systemImage: heard?.notifying == .mute ? "bell.slash" : "bell")
        }
        .accessibilityIdentifier("room-notifications")
        Divider()
        if room.membership == .joined {
            Button(role: .destructive) {
                reported = nil
                report = RoomReport(watch: session.watch(room.id), name: named(room))
            } label: {
                Label { Text(t("Report room")) } icon: { dangerDrawing("exclamationmark.bubble") }
            }
            .accessibilityIdentifier("room-report")
            .unlessParental()
        }
        Button(role: .destructive) {
            asked = room
            leaving = true
        } label: {
            Label { Text(t("Leave room")) } icon: { dangerDrawing("rectangle.portrait.and.arrow.right") }
        }
        .accessibilityIdentifier("room-leave")
        // (Not while parental control holds: Parental.swift.)
        .unlessParental()
    }

    /// How much is heard of a room, asked as its row comes into sight and whenever sync brings
    /// the account's rules, for its menu. Only the latest question's answer is taken (an
    /// older one's task is cancelled), and the same answer as before changes nothing.
    private func askHearing(_ roomId: String) async {
        guard let now = try? await session.client.tending(roomId: roomId), !Task.isCancelled,
              state.heard[roomId] != now else { return }
        state.heard[roomId] = now
    }

    /// Says how much to hear of a room; its menu here and its info then show what holds.
    private func hear(_ room: RoomSummary, _ how: Notifying?) {
        guard state.heard[room.id]?.hasChosen(how) != true else { return }
        let listState = state
        // Both the change and the row's readback can wait on SDK work at normal priority.
        tend(priority: .medium) { client in
            listState.heard[room.id] = try await client.chooseHearing(roomId: room.id, how: how)
        }
    }

    /// Opens a room from its row. The row of the one that is open beside the list opens it once
    /// more: marked as unread meanwhile (from its row's menu), it is read now, and the mark goes.
    /// (The conversation itself leaves a mark be that was set while it was open.)
    private func openRow(_ room: RoomSummary) {
        if room.id == chosen && room.markedUnread {
            tend { try await $0.markRoomUnread(roomId: room.id, unread: false) }
        }
        path.append(room.id)
    }

    /// Does something about a room; a refusal is said above the list.
    private func tend(priority: TaskPriority? = nil, _ work: @escaping (Client) async throws -> Void) {
        problem = nil
        let client = session.client
        Task(priority: priority) {
            do {
                try await work(client)
            } catch {
                problem = said(error)
            }
        }
    }

    /// One of the chosen space's rooms that the user is not in: what it is (a row of two
    /// lines, as the list's), and the way in, filled, at its end. As on Android and the web.
    private func offered(_ room: PublicRoom) -> some View {
        let name = room.name ?? room.alias ?? room.id
        let joining = state.join(of: room.id)
        let join = Button(joining.joining ? t("Joining…") : t("Join")) {
            spaceProblem = nil
            spaceFailed = false
            // (By its ID, for which the core has the ways in: its address is what the room says of
            // itself, and may lead elsewhere.)
            joining.join(name, ask: { try await session.client.join(address: room.id) },
                         failed: { spaceProblem = $0 }, joined: { path = [$0] })
        }
        .buttonStyle(.filledPrimary)
        // (Suspended: joining is refused: Restricted.swift.)
        .disabled(joining.joining || session.account == .suspended)
        .accessibilityLabel(joining.joining ? t("Joining…") : t("Join: {name}", ["name": name]))
        .accessibilityIdentifier("join \(name)")
        let people = room.members == 1 ? t("1 person") : t("{n} people", ["n": room.members])
        return ListRow(name, supporting: joining.long ? joiningLongInList() : people,
                       leading: .picture(session, id: room.id, name: name, mxc: room.avatarUrl),
                       trailing: .control(AnyView(join)), density: .twoLine, wrap: joining.long)
            .accessibilityIdentifier("space-room \(name)")
    }

    /// The spaces the user is in, to choose one from: the list then holds its rooms only.
    private var spacesBar: some View {
        // (Parental control: a space is not looked at more closely while it holds.)
        let locked = ParentalControl.shared.locked
        return HStack(spacing: 0) {
            // (Each touched over 44 points, without moving: `SidewaysRow`.)
            SidewaysRow {
                HStack(spacing: Space.s) {
                    Chip(t("All spaces"), chosen: state.space == nil && state.own.shown == nil) { state.show(space: nil) }
                        .accessibilityIdentifier("space-all")
                    ForEach(spaces) { one in
                        let name = one.name.isEmpty ? t("Unnamed space") : one.name
                        // (The one that is chosen: a second touch shows it closely.)
                        Chip(name, chosen: state.shownSpace == one.id) {
                            if state.shownSpace == one.id && !locked { state.looking = LookedAtSpace(room: one) } else { state.show(space: one.id) }
                        }
                        .accessibilityIdentifier("space \(name)")
                    }
                }
                .padding(.horizontal, Space.l)
            }
            if let one = spaces.first(where: { $0.id == state.shownSpace }), !locked {
                Button { state.looking = LookedAtSpace(room: one) } label: {
                    Image(systemName: "info.circle").font(.titleLarge).frame(minWidth: Touch.least).touchArea()
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(t("Space info"))
                .accessibilityIdentifier("space-info")
                .padding(.trailing, Space.xs)
            }
        }
        // While the chosen space's rooms are asked for, a loading bar along the row's foot,
        // over what is under it (after a moment; at once when asked again).
        .overlay(alignment: .bottom) {
            if asking {
                LoadingBar(words: t("Loading your conversations…"), atOnce: askingAgain).offset(y: 6)
            }
        }
        .listRowInsets(EdgeInsets(top: 6, leading: 0, bottom: 6, trailing: 0))
        .listRowSeparator(.hidden)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(t("Spaces"))
    }

    /// What the filters and the user's own lists hold back: whether there is something to clear.
    private var scoped: Bool { !state.filters.isEmpty || state.own.shown != nil }

    /// The filters, and after them the user's own lists. Keep Clear in reach even when larger
    /// text leaves only one chip in view.
    private var conversationFilter: some View {
        let locked = ParentalControl.shared.locked
        let own = state.own
        let reorder = { (names: [String]) in tend { try await $0.orderOwnLists(names: names) } }
        return HStack(spacing: 0) {
            ScrollViewReader { row in
                SidewaysRow {
                    HStack(spacing: Space.s) {
                        // (No invitations are shown while parental control holds.)
                        ForEach(RoomListFilter.choices.filter { $0 != .invitations || !locked }, id: \.self) { filter in
                            Chip(t(filter.name), chosen: state.filters.contains(filter)) {
                                revealAfterClear = scoped ? nil : filter.name
                                state.toggle(filter)
                            }
                            .accessibilityIdentifier("conversation-filter-\(filter.name)")
                            .id(filter.name)
                        }
                        ForEach(own.lists ?? [], id: \.name) { list in
                            let shown = own.shown?.name == list.name
                            let unread = list.unread > 0 ? AnyView(UnreadBadge(count: UInt64(list.unread), named: list.mentions > 0)) : nil
                            let choose = { own.choose(shown ? nil : list.name) }
                            Group {
                                if locked {
                                    Chip(list.name, badge: unread, chosen: shown, action: choose)
                                } else {
                                    Chip(list.name, badge: unread, chosen: shown, action: choose, held: { OwnListMenu(own: own, list: list, reorder: reorder) })
                                }
                            }
                            .accessibilityIdentifier("own-list \(list.name)")
                            .id("list \(list.name)")
                        }
                        // (The lists stay as they are while parental control holds.)
                        if own.lists != nil && !locked {
                            Chip(t("New list"), kind: .suggestion) { own.asked = .new }
                                .accessibilityIdentifier("own-list-new")
                        }
                    }
                    .padding(.horizontal, Space.l)
                }
                .accessibilityIdentifier("conversation-filters")
                // At the first tap scrollTo still sees the full row. Wait for the
                // smaller viewport, then leave any further scrolling to the reader.
                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width in
                    guard width > 0, let first = revealAfterClear else { return }
                    revealAfterClear = nil
                    row.scrollTo(first)
                }
                .onChange(of: state.filters) { old, now in
                    if let added = now.last, !old.contains(added), revealAfterClear == nil { row.scrollTo(added.name) }
                }
                // (A list's dots come beside the row with it, and one that was just made is not in it before.)
                .onChange(of: own.key) { was, _ in
                    guard let list = own.shown else { return }
                    if was == nil { revealAfterClear = "list \(list.name)" } else { row.scrollTo("list \(list.name)") }
                }
            }
            // The way that can be seen to what can be done with the list that is shown: a long
            // press is not found by everybody.
            if let list = own.shown, !locked {
                Menu { OwnListMenu(own: own, list: list, reorder: reorder) } label: {
                    // (Room at its sides for where larger text makes it wider than a touch needs.)
                    Image(systemName: "ellipsis").font(.titleLarge).padding(.horizontal, Space.s).frame(minWidth: Touch.least).touchArea()
                }
                .accessibilityLabel(t("More about the list {name}", ["name": list.name]))
                .accessibilityIdentifier("own-list-more")
            }
            if scoped {
                Button {
                    state.filters = []
                    own.choose(nil)
                } label: {
                    Text(t("Clear")).font(.labelLarge)
                        .fixedSize()
                        .frame(minWidth: Touch.least, minHeight: Touch.least)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.borderless)
                .padding(.trailing, Space.l)
                .accessibilityIdentifier("conversation-filter-clear")
            }
        }
        // The list animates changes to its rooms. Give Clear all its space at once.
        .animation(nil, value: scoped)
        .animation(nil, value: own.shown == nil)
        .frame(minHeight: Touch.least)
        .listRowInsets(EdgeInsets())
        .listRowSeparator(.hidden)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(t("Conversation filters"))
        .onChange(of: locked, initial: true) {
            if locked && state.filters.contains(.invitations) { state.filters = [] }
        }
    }

    private func fold(_ title: String, closed: Bool) {
        if title == invites {
            // (Where it cannot be kept it holds as long as the core runs.)
            Task { try? await session.client.foldInvitations(folded: !closed) }
            return
        }
        if folded.contains(title) { folded.remove(title) } else { folded.insert(title) }
        Arranged.folded = folded
    }

    /// Takes in the list as it is while no name narrows it down; and chooses a space that
    /// was made or joined here, now that the list has it.
    private func settle() {
        guard !narrowed else { return }
        whole = Whole(spaces: joinedSpaces, joined: session.rooms.filter { $0.membership == .joined }.count)
        if let awaited = state.awaited, joinedSpaces.contains(where: { $0.id == awaited }) {
            state.show(space: awaited)
            state.awaited = nil
        }
    }

    /// Asks the server again for the space's rooms, which could not be had: the loading bar at
    /// once while it answers.
    private func askSpaceAgain() {
        askingAgain = true
        Task {
            await askSpace()
            askingAgain = false
        }
    }

    private func askSpace() async {
        spaceProblem = nil
        spaceFailed = false
        guard let space = state.space else {
            inSpace = nil
            return
        }
        do {
            let rooms = try await session.client.spaceRooms(spaceId: space)
            // (Not for a space chosen before: another one was chosen since.)
            guard !Task.isCancelled, state.space == space else { return }
            inSpace = SpaceRooms(space: space, rooms: rooms)
        } catch {
            guard !Task.isCancelled, state.space == space else { return }
            spaceProblem = said(error)
            spaceFailed = true
            // (Which of the list's rooms are the space's is not known: none, with what went
            // wrong in their place. Those known of it before stay, where it was asked again.)
            if inSpace?.space != space { inSpace = SpaceRooms(space: space, rooms: []) }
        }
    }
}

/// The rooms the user has left (or was banned from): each to join again, where the room
/// lets them, or to forget, after which the server lets go of it for them, history and all.
/// As on Android and the web.
private struct LeftRooms: View {
    let session: Session
    @Binding var left: [LeftRoom]
    /// Called with a room that was joined again, to show it.
    let joined: (String) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            // (A flat list in its sheet, as the readers' and where to forward to: each room a
            // compact row with its picture, and what can be done about it under it, at its
            // end, as Android's and the web's dialog has it.)
            List {
                line(Text(t("Forgetting a room lets your server let go of it for you, and its history with it."))
                    .font(.bodySmall)
                    .foregroundStyle(Theme.onSurfaceVariant))
                if let problem {
                    line(ErrorText(problem, id: "problem"))
                }
                if left.isEmpty {
                    EmptyState(text: t("No rooms left.")).stateRow()
                }
                ForEach(left, id: \.roomId) { room in
                    VStack(alignment: .leading, spacing: 0) {
                        ListRow(room.name, supporting: room.banned ? t("You were banned") : nil,
                                leading: .picture(session, id: room.roomId, name: room.name, mxc: room.avatarUrl),
                                density: .compact, highlight: .bleed)
                            .accessibilityIdentifier("left-room \(room.name)")
                        // (Side by side at the end, the main one last; one under the other
                        // where they do not fit side by side: `WrappingAnswers`.)
                        WrappingAnswers {
                            Button(role: .destructive) {
                                act({ try await session.client.forgetRoom(roomId: room.roomId) }) {
                                    left.removeAll { $0.roomId == room.roomId }
                                    LaidReady.left(room.roomId, for: session.userId)
                                }
                            } label: {
                                DangerWords(t("Forget"))
                            }
                            // (Red words, never a red ground: Buttons.swift.)
                            .buttonStyle(.borderless)
                            .accessibilityLabel(t("Forget: {name}", ["name": room.name]))
                            .accessibilityIdentifier("forget \(room.name)")
                            if !room.banned {
                                Button(t("Join again")) {
                                    act({ try await session.client.joinRoom(roomId: room.roomId) }) {
                                        left.removeAll { $0.roomId == room.roomId }
                                        joined(room.roomId)
                                    }
                                }
                                .buttonStyle(.filledPrimary)
                                .disabled(session.account == .suspended)
                                .accessibilityLabel(t("Join again: {name}", ["name": room.name]))
                                .accessibilityIdentifier("join-again \(room.name)")
                            }
                        }
                        .disabled(busy)
                        .padding(.leading, Space.l + RowDensity.compact.words)
                        .padding(.trailing, Space.l)
                        .padding(.bottom, Space.s)
                    }
                    .listRowInsets(EdgeInsets())
                    .listRowSeparator(.hidden)
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("left \(room.name)")
                }
            }
            .listStyle(.plain)
            .listOfRows()
            .surfaces()
            .navigationTitle(t("Rooms you left"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("close")
                }
            }
        }
    }

    /// Words over the rooms, in line with their pictures.
    private func line(_ words: some View) -> some View {
        words
            .listRowInsets(EdgeInsets(top: Space.s, leading: Space.l, bottom: Space.s, trailing: Space.l))
            .listRowSeparator(.hidden)
    }

    private func act(_ work: @escaping () async throws -> Void, then: @escaping () -> Void) {
        busy = true
        problem = nil
        Task {
            do {
                try await work()
                then()
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}
