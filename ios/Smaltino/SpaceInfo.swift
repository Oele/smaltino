import PhotosUI
import SwiftUI

// A space looked at closely, in a sheet over the list: what it is, its rooms and the spaces
// inside it, to open, join or go into; and behind that, for a space the user is in, its people,
// and how it is run. As the web's SpaceInfo.tsx and Android's ui/SpaceInfo.kt. Going into a
// space inside it leaves the space chosen above the list as it is.
//
// The names and topics of rooms on other servers are those servers' choice: the core has cut
// them to a length and taken out what would turn the words around them (spaces.rs), and they
// are shown as text.

/// The space a sheet of its info is shown for (`ListState.looking`), as it was when it opened.
struct LookedAtSpace: Identifiable {
    let room: RoomSummary
    var id: String { room.id }
}

/// The pages behind a space's info, each of the space it names.
private enum SpacePage: Hashable {
    /// The info of a space inside the one before it.
    case home(String)
    case people(String), settings(String), security(String), roles(String), rooms(String), packs(String), add(String)
    case person(String, userId: String)

    var space: String {
        switch self {
        case .home(let id), .people(let id), .settings(let id), .security(let id), .roles(let id), .rooms(let id), .packs(let id), .add(let id), .person(let id, _): id
        }
    }

    var isHome: Bool { if case .home = self { true } else { false } }
}

/// The user's rooms among `ids` (all of them where nil) that a filter lets through, found by
/// name: as the core has them now, followed for as long as this is.
@Observable @MainActor
final class FollowedRooms {
    /// Nil until the core has said.
    private(set) var list: RoomList?
    @ObservationIgnored private var subscription: RoomListSubscription?
    @ObservationIgnored private var asked: [String]??
    @ObservationIgnored private var round = 0

    func follow(_ client: Client, filters: [RoomListFilter] = [], ids: [String]? = nil) {
        guard asked != .some(ids) else { return }
        asked = .some(ids)
        subscription?.cancel()
        round += 1
        let mine = round
        subscription = client.subscribeFilteredRooms(filters: filters, roomIds: ids, query: "", listener: RoomListHeard { [weak self] list in
            onMain {
                guard let self, self.round == mine else { return }
                self.list = list
            }
        })
    }

    func find(_ text: String) { subscription?.find(text: text) }
    func showMore() { subscription?.showMore() }
}

/// What a space holds, a part at a time, as its server says it. `next` asks for the first part,
/// the one after what is there, or the one that failed once more; `anew` for all of it again,
/// what is there staying until it comes.
@Observable @MainActor
private final class SpaceReading {
    private(set) var home: SpaceHome?
    private(set) var loading = false
    private(set) var problem: String?
    @ObservationIgnored private let client: Client
    @ObservationIgnored private let id: String
    /// Which asking is the last one: the answers to those before it are dropped.
    @ObservationIgnored private var asked = 0
    /// Whether the next part failed: failing again, the space is read anew, as what was read of
    /// it is not kept for ever (`space_home` in spaces.rs).
    @ObservationIgnored private var failing = false

    init(_ client: Client, _ id: String) {
        self.client = client
        self.id = id
    }

    func start() {
        if home == nil && !loading && problem == nil { ask(nil) }
    }

    func anew() { ask(nil) }

    func next() {
        guard !loading else { return }
        if problem != nil && failing { return ask(nil) }
        failing = problem != nil
        ask(home)
    }

    private func ask(_ sofar: SpaceHome?) {
        asked += 1
        let mine = asked
        loading = true
        problem = nil
        Task {
            do {
                let part = try await client.spaceHome(spaceId: id, more: sofar?.more)
                guard mine == asked else { return }
                failing = false
                if let sofar {
                    home = SpaceHome(space: sofar.space, rooms: sofar.rooms + part.rooms, subspaces: sofar.subspaces + part.subspaces, more: part.more)
                } else {
                    home = part
                }
            } catch {
                guard mine == asked else { return }
                problem = said(error)
            }
            loading = false
        }
    }
}

/// The way walked from the space the sheet opened on, and what is known of the spaces on it:
/// kept while the sheet is open, so that going back to one shows it at once.
@Observable @MainActor
private final class SpaceWay {
    let session: Session
    let root: RoomSummary
    var path: [SpacePage] = []
    /// What was done, said for a moment in the sheet's toast.
    private(set) var told: String?
    /// What was joined and left on the way, as the core has it now: those of its spaces the user is in.
    let followed = FollowedRooms()
    @ObservationIgnored private var tellings = 0
    @ObservationIgnored private var readings: [String: SpaceReading] = [:]
    @ObservationIgnored private var infos: [String: RoomInfo] = [:]
    /// What the space a space is in says of it.
    @ObservationIgnored var known: [String: PublicRoom] = [:]

    init(_ session: Session, _ root: RoomSummary) {
        self.session = session
        self.root = root
    }

    var suspended: Bool { session.account == .suspended }
    var ids: [String] { [root.id] + path.map(\.space).filter { $0 != root.id } }

    /// A space the user is in, as it is now; nil where they are not in it.
    func joined(_ id: String) -> RoomSummary? {
        guard let list = followed.list else {
            return id == root.id ? root : session.rooms.first { $0.id == id && $0.isSpace && $0.membership == .joined }
        }
        return list.rooms.first { $0.id == id && $0.isSpace && $0.membership == .joined }
    }

    func reading(_ id: String) -> SpaceReading {
        if let read = readings[id] { return read }
        let made = SpaceReading(session.client, id)
        readings[id] = made
        return made
    }

    func info(_ id: String) -> RoomInfo {
        if let info = infos[id] { return info }
        let made = RoomInfo()
        infos[id] = made
        return made
    }

    func name(_ id: String) -> String {
        let seen = readings[id]?.home?.space ?? known[id]
        let names = [joined(id)?.name, seen?.name, seen?.alias]
        return names.compactMap { $0 }.first { !$0.isEmpty } ?? t("Unnamed space")
    }

    /// The pages behind a space's own are for those in it: left elsewhere meanwhile, its own page stays.
    func settle() {
        guard followed.list != nil, let first = path.firstIndex(where: { !$0.isHome && joined($0.space) == nil }) else { return }
        path = Array(path[..<first])
    }

    /// Says what was done, for four seconds.
    func tell(_ words: String) {
        told = words
        tellings += 1
        let mine = tellings
        Task {
            try? await Task.sleep(for: .seconds(4))
            if tellings == mine { told = nil }
        }
    }
}

private func called(_ room: PublicRoom) -> String { room.name ?? room.alias ?? room.id }

/// The sheet of a space's info: `root`, and from there the spaces inside it.
struct SpaceInfoSheet: View {
    let session: Session
    let root: RoomSummary
    /// Goes to a room; the sheet goes.
    let open: (String) -> Void
    /// Called with what was left, also where that was not all of it.
    let left: (SpaceDeparture) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var way: SpaceWay

    init(session: Session, root: RoomSummary, open: @escaping (String) -> Void, left: @escaping (SpaceDeparture) -> Void) {
        self.session = session
        self.root = root
        self.open = open
        self.left = left
        _way = State(initialValue: SpaceWay(session, root))
    }

    var body: some View {
        @Bindable var way = way
        NavigationStack(path: $way.path) {
            home(root.id)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("space-close")
                    }
                }
                .navigationDestination(for: SpacePage.self) { page in
                    switch page {
                    case .home(let id): home(id)
                    case .people(let id):
                        RoomPeoplePage(session: session, roomId: id, info: way.info(id), show: { to in
                            if case .person(let userId) = to { way.path.append(.person(id, userId: userId)) }
                        }, inSpace: true)
                    case .person(let id, let userId):
                        PersonPage(session: session, roomId: id, userId: userId, info: way.info(id), inSpace: true) {
                            if way.path.last == page { way.path.removeLast() }
                        }
                    case .settings(let id): SpaceSettingsPage(way: way, id: id)
                    case .security(let id): RoomSettingsPage(session: session, roomId: id, isSpace: true)
                    case .roles(let id): RoomSettingsPage(session: session, roomId: id, part: .roles, isSpace: true)
                    case .rooms(let id): SpaceRoomsPage(way: way, id: id)
                    case .packs(let id): RoomPacksPage(session: session, roomId: id, isSpace: true)
                    case .add(let id): AddRoomPage(way: way, id: id)
                    }
                }
        }
        .toast(way.told, id: "space-said")
        .onChange(of: way.ids, initial: true) { way.followed.follow(session.client, ids: way.ids) }
        .onChange(of: way.followed.list) {
            way.settle()
            // Left elsewhere, there is nothing more to look at.
            if way.joined(root.id) == nil { dismiss() }
        }
    }

    private func home(_ id: String) -> some View {
        SpaceHomePage(way: way, id: id, open: { roomId in
            dismiss()
            open(roomId)
        }, left: { departure in
            left(departure)
            guard departure.spaceLeft else { return }
            let words = t("You left {name}.", ["name": way.name(id)])
            if id == root.id {
                if session.listState.space == id { session.listState.space = nil }
                dismiss()
                // (Said over the list, the sheet being gone.)
                JoinsFailed.shared.tell(words)
            } else {
                way.tell(words)
            }
        })
    }
}

/// A row of a page of cards: what can be done, or (with a chevron at its end) the way to a page.
@MainActor private func cardRow(_ words: String, _ symbol: String, trailing: Trailing = .none, danger: Bool = false, _ action: @escaping () -> Void) -> ListRow {
    ListRow(words, leading: .icon(symbol), trailing: trailing, density: .oneLine, highlight: .card, danger: danger, action: action)
}

/// What a space is, at the head of its pages: its picture, its name and what it is about, with
/// what `between` adds under the name.
private struct SpaceHead<Between: View>: View {
    let session: Session
    let id: String
    let name: String
    let mxc: String?
    let topic: String?
    @ViewBuilder let between: Between

    var body: some View {
        VStack(spacing: Space.s) {
            OwnPicture(session: session, id: id, name: name, mxc: mxc, size: 88)
            Text(name).font(.titleLarge).multilineTextAlignment(.center)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("space-name")
            between
            if let topic, !topic.trimmed.isEmpty { FoldedTopic(topic: topic) }
        }
        .frame(maxWidth: .infinity)
    }
}

/// The end of what a space holds: that it is being asked for, or that it failed. The part after
/// what is there is asked for as the list comes to its end.
private struct SpaceEnd: View {
    let reading: SpaceReading

    var body: some View {
        if let problem = reading.problem {
            ErrorText(problem, id: "space-problem") { reading.next() }.raised()
        } else if reading.home == nil {
            LoadingRows(shape: .twoLine, words: t("Loading rooms…")).stateRow().raised()
        } else if let more = reading.home?.more {
            ProgressView()
                .frame(maxWidth: .infinity, minHeight: Touch.least)
                .accessibilityLabel(t("Loading rooms…"))
                .task { reading.next() }
                .raised()
                // (A row of its own for each part: come into sight, it asks once.)
                .id(more)
        }
    }
}

/// The page of a space: what it is, the ways to its other pages, and what it holds.
private struct SpaceHomePage: View {
    let way: SpaceWay
    let id: String
    let open: (String) -> Void
    let left: (SpaceDeparture) -> Void

    @State private var asking = JoinRequests()
    @State private var requestsOpen = false
    @State private var inviting = false
    @State private var leaving: RoomSummary?
    @State private var link: URL?
    @State private var problem: String?
    @State private var mayAdd = false
    /// Its emoji and stickers, for the row that leads to them.
    @State private var packs: HeldPacks?
    /// The joins of its rooms from this page, by room, and of the space itself.
    @State private var joins = ListState()
    /// Which of its rooms the user is in, as it is now.
    @State private var standing = FollowedRooms()
    @Environment(\.dynamicTypeSize) private var typeSize

    private var session: Session { way.session }
    private var client: Client { session.client }
    private var joined: RoomSummary? { way.joined(id) }
    private var reading: SpaceReading { way.reading(id) }
    /// Its details, for one the user is in.
    private var details: RoomDetails? { joined == nil ? nil : way.info(id).details }
    private var name: String { way.name(id) }
    private var mayLetIn: Bool {
        (details?.joining == .asking || details?.joining == .askingOrSpaceMembers) && details?.canInvite == true && !way.suspended
    }

    var body: some View {
        List {
            Section {
                WholePoints { head }.listRowBackground(Color.clear)
            }
            if let problem { ErrorText(problem, id: "space-home-problem").raised() }
            if let joined { ways(joined).raised() }
            if let home = reading.home { held(home) }
            SpaceEnd(reading: reading)
        }
        .surfaces()
        .navigationTitle(t("Space info"))
        .navigationBarTitleDisplayMode(.inline)
        .task { reading.start() }
        .task(id: joined == nil) {
            guard joined != nil else { return }
            way.info(id).open(session, roomId: id)
            asking.open(session, roomId: id)
        }
        .task(id: [joined?.id, details?.address]) {
            guard joined != nil, let made = try? await client.roomLink(roomId: id) else { return }
            link = URL(string: made)
        }
        // Whether the user may list rooms in it and take them out: asked again as it changes.
        .task(id: details) { mayAdd = await mayList(way, id) }
        // (Again as this page is come back to: some may have been made or deleted.)
        .task(id: [joined?.id, "\(way.path.count)"]) {
            guard joined != nil, let held = try? await client.roomPacks(roomId: id) else { return }
            packs = held
        }
        .onChange(of: reading.home?.rooms.map(\.id), initial: true) { _, ids in
            if let ids, !ids.isEmpty { standing.follow(client, ids: ids) }
        }
        .onChange(of: standing.list) { if standing.list?.hasMore == true { standing.showMore() } }
        .sheet(isPresented: $inviting) {
            InviteSheet(session: session, name: name, exclude: Set((details?.members ?? []).map(\.userId))) { person in
                attempt {
                    try await client.invite(roomId: id, userId: person.userId)
                    way.tell(t("Invited {who}.", ["who": person.displayName ?? localpart(person.userId)]))
                }
            }
        }
        .sheet(isPresented: $requestsOpen) { JoinRequestsList(session: session, roomId: id, asking: asking, keptWhenEmpty: true) }
        .sheet(item: $leaving) { space in LeaveSpaceSheet(session: session, space: space, left: left) }
    }

    /// Its picture, name, address, topic and how many are in it; and what is done with it first.
    private var head: some View {
        let seen = reading.home?.space ?? way.known[id]
        let address = details == nil ? seen?.alias : details?.address
        return VStack(spacing: Space.s) {
            SpaceHead(session: session, id: id, name: name,
                      mxc: details == nil ? joined?.avatarUrl ?? seen?.avatarUrl : details?.avatarUrl,
                      topic: details == nil ? joined?.topic ?? seen?.topic : details?.topic) {
                // A touch copies the address, and says so.
                if let address {
                    Button {
                        UIPasteboard.general.string = address
                        way.tell(t("Address copied."))
                    } label: {
                        Text(address).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant).multilineTextAlignment(.center).touchArea()
                    }
                    .buttonStyle(.borderless)
                    .accessibilityHint(t("Copy"))
                    .accessibilityIdentifier("info-address")
                }
            }
            if let members = joined?.memberCount ?? seen?.members {
                Text([peopleCount(members), details.flatMap { access($0.joining) }].compactMap { $0 }.joined(separator: " · "))
                    .font(.bodyMedium).foregroundStyle(Theme.onSurfaceVariant).multilineTextAlignment(.center)
                    .accessibilityIdentifier("space-members")
            }
            if joined != nil { headActions.padding(.top, Space.s) } else { joinSpace }
        }
        .frame(maxWidth: .infinity)
    }

    private var headActions: some View {
        let invitable = details?.canInvite == true && !way.suspended
        return Rounds(spacing: Space.xs, lineSpacing: Space.s, large: typeSize.isAccessibilitySize, most: 1 + (invitable ? 1 : 0) + (mayAdd ? 1 : 0)) {
            if let link {
                ShareLink(item: link, subject: Text(name)) { HeadRound(title: t("Share"), symbol: "square.and.arrow.up") }
                    .buttonStyle(.pressed)
                    .accessibilityIdentifier("head-share")
            } else {
                HeadRound(title: t("Share"), symbol: "square.and.arrow.up").opacity(0.38)
                    .accessibilityIdentifier("head-share")
            }
            if invitable {
                Button { inviting = true } label: { HeadRound(title: t("Invite"), symbol: "person.badge.plus") }
                    .buttonStyle(.pressed)
                    .accessibilityIdentifier("head-invite")
            }
            if mayAdd {
                Button { way.path.append(.add(id)) } label: { HeadRound(title: t("Add a room"), symbol: "plus") }
                    .buttonStyle(.pressed)
                    .accessibilityIdentifier("head-add")
            }
        }
    }

    /// The way into a space the user is not in.
    @ViewBuilder private var joinSpace: some View {
        let join = joins.join(of: id)
        Button(join.joining ? t("Joining…") : t("Join space")) {
            problem = nil
            // (The rooms in it that only its members see come with it.)
            join.join(name, ask: { try await client.join(address: id) }, failed: { problem = $0 }, joined: { _ in reading.anew() })
        }
        .buttonStyle(.filledPrimary)
        .controlSize(.large)
        .disabled(join.joining || way.suspended)
        .padding(.top, Space.s)
        .accessibilityIdentifier("join-space")
        if join.long {
            Text(joiningLongInList()).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant).multilineTextAlignment(.center)
        }
    }

    private func ways(_ joined: RoomSummary) -> some View {
        Section {
            cardRow(details?.membersComplete == true ? t("People ({size})", ["size": details?.members.count ?? 0]) : t("People"),
                    "person.2", trailing: .chevron()) { way.path.append(.people(id)) }
                .accessibilityIdentifier("people-row")
            if mayLetIn {
                let count = asking.requests.count
                cardRow(t("Requests to join"), "person.badge.plus", trailing: .chevron(aside: count > 0 ? "\(count)" : nil)) { requestsOpen = true }
                    .accessibilityHint(t("Show who asks to join"))
                    .accessibilityIdentifier("join-requests-row")
            }
            if let packs, packs.mayChange || !packs.packs.isEmpty {
                cardRow(t("Emoji and stickers"), "face.smiling", trailing: .chevron(aside: "\(packs.packs.count)")) { way.path.append(.packs(id)) }
                    .accessibilityHint(t("Show the emoji and stickers"))
                    .accessibilityIdentifier("space-packs")
            }
            cardRow(t("Space settings"), "gearshape", trailing: .chevron()) { way.path.append(.settings(id)) }
                .accessibilityIdentifier("space-settings")
            cardRow(t("Leave space"), "rectangle.portrait.and.arrow.right", danger: true) { leaving = joined }
                .accessibilityIdentifier("leave-space")
        }
    }

    /// The spaces inside the space, then its rooms, each under its header.
    @ViewBuilder private func held(_ home: SpaceHome) -> some View {
        // A space can hold one it is in itself: that one is not offered again on the way down.
        let above = Set([way.root.id] + way.path.prefix { $0 != .home(id) }.filter(\.isHome).map(\.space) + [id])
        let inside = home.subspaces.filter { !above.contains($0.id) }
        if !inside.isEmpty {
            Section {
                ForEach(inside, id: \.id) { child in
                    ListRow(called(child), supporting: peopleCount(child.members),
                            leading: .picture(session, id: child.id, name: called(child), mxc: child.avatarUrl),
                            trailing: .chevron(), highlight: .card) {
                        way.known[child.id] = child
                        way.path.append(.home(child.id))
                    }
                    .accessibilityIdentifier("space-inside \(called(child))")
                }
            } header: {
                SectionHeader(t("Spaces"), count: home.more == nil ? inside.count : nil, inCards: true)
            }
            .raised()
        }
        if !home.rooms.isEmpty {
            Section {
                ForEach(home.rooms, id: \.id) { room in row(room) }
            } header: {
                SectionHeader(t("Rooms"), count: home.more == nil ? home.rooms.count : nil, inCards: true)
            }
            .raised()
        } else if inside.isEmpty && home.more == nil {
            EmptyState(text: t("No rooms in this space."), id: "space-empty").stateRow().raised()
        }
    }

    /// One of its rooms: what it is, and at its end the way in, or the way to it where the user is in it.
    private func row(_ room: PublicRoom) -> some View {
        let name = called(room)
        let join = joins.join(of: room.id)
        // (Until all of the user's own have come, a room that is not among them may still be.)
        let now = standing.list?.rooms.first { $0.id == room.id }
        let inIt = now.map { $0.membership == .joined } ?? (standing.list?.hasMore != false && room.joined)
        let button = Group {
            if inIt && !join.joining {
                Button { open(room.id) } label: { Text(t("Open")).font(.labelLarge).touchArea() }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(t("Open: {name}", ["name": name]))
                    .accessibilityIdentifier("space-open \(name)")
            } else {
                Button(join.joining ? t("Joining…") : t("Join")) {
                    problem = nil
                    // (By its ID, for which the core has the ways in: its address is what the room
                    // says of itself, and may lead elsewhere.)
                    join.join(name, ask: { try await client.join(address: room.id) }, failed: { problem = $0 }, joined: open)
                }
                .buttonStyle(.filledPrimary)
                .disabled(join.joining || way.suspended)
                .accessibilityLabel(join.joining ? t("Joining…") : t("Join: {name}", ["name": name]))
                .accessibilityIdentifier("space-join \(name)")
            }
        }
        let about = [peopleCount(room.members), room.alias].compactMap { $0 }.joined(separator: " · ")
        let topic = room.topic.flatMap { $0.split(whereSeparator: \.isNewline).first.map(String.init) }
        return ListRow(name, supporting: join.long ? joiningLongInList() : about, thirdLine: join.long ? nil : topic,
                       leading: .picture(session, id: room.id, name: name, mxc: room.avatarUrl),
                       trailing: .control(AnyView(button)), highlight: .card, wrap: join.long)
            .accessibilityIdentifier("space-holds \(name)")
    }

    private func attempt(_ work: @escaping () async throws -> Void) {
        problem = nil
        Task {
            do { try await work() } catch { problem = said(error) }
        }
    }
}

/// Who may join a space, in a few words after how many are in it.
private func access(_ joining: Joining) -> String? {
    switch joining {
    case .invited: t("Invite only")
    case .anyone: t("Open to anyone")
    case .asking: t("Anyone may ask to join")
    default: nil
    }
}

/// Whether the user may list rooms in a space and take them out.
@MainActor private func mayList(_ way: SpaceWay, _ id: String) async -> Bool {
    guard way.joined(id) != nil, !way.suspended else { return false }
    return await way.session.client.spacesToAddTo().contains(id)
}

/// How a space is run: its picture, name and topic, and the ways to who may join, who may do what, and its rooms.
private struct SpaceSettingsPage: View {
    let way: SpaceWay
    let id: String
    @State private var chosen: PhotosPickerItem?
    @State private var editing = false
    @State private var mayAdd = false
    @State private var problem: String?

    private var client: Client { way.session.client }
    private var details: RoomDetails? { way.info(id).details }

    var body: some View {
        List {
            Section {
                WholePoints {
                    SpaceHead(session: way.session, id: id, name: way.name(id), mxc: details?.avatarUrl, topic: details?.topic) {
                        if details?.canSetPicture == true && !way.suspended {
                            PhotosPicker(selection: $chosen, matching: .images) {
                                Text(t("Change picture")).font(.labelLarge).touchArea()
                            }
                            .buttonStyle(.borderless)
                            .accessibilityIdentifier("change-picture")
                        }
                    }
                }
                .listRowBackground(Color.clear)
            }
            if let problem { ErrorText(problem, id: "space-settings-problem").raised() }
            Section {
                if (details?.canRename == true || details?.canChangeTopic == true) && !way.suspended {
                    cardRow(t("Name and topic"), "pencil", trailing: .chevron()) { editing = true }
                        .accessibilityIdentifier("space-edit")
                }
                cardRow(t("Security & privacy"), "lock", trailing: .chevron()) { way.path.append(.security(id)) }
                    .accessibilityHint(t("Show who may join"))
                    .accessibilityIdentifier("space-security")
                cardRow(t("Roles & permissions"), "shield", trailing: .chevron()) { way.path.append(.roles(id)) }
                    .accessibilityHint(t("Show who may do what"))
                    .accessibilityIdentifier("space-roles")
                if mayAdd {
                    cardRow(t("Rooms in this space"), "number", trailing: .chevron()) { way.path.append(.rooms(id)) }
                        .accessibilityIdentifier("space-rooms-row")
                }
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(t("Space settings"))
        .navigationBarTitleDisplayMode(.inline)
        .task(id: details) { mayAdd = await mayList(way, id) }
        .onChange(of: chosen) { takePicture() }
        .sheet(isPresented: $editing) {
            if let details {
                EditRoom(details: details, space: true) { newName, newTopic in
                    attempt {
                        if let newName { try await client.setRoomName(roomId: id, name: newName) }
                        if let newTopic { try await client.setRoomTopic(roomId: id, topic: newTopic) }
                    }
                }
            }
        }
    }

    private func takePicture() {
        guard let item = chosen else { return }
        chosen = nil
        Task {
            guard let data = try? await item.loadTransferable(type: Data.self), let picture = ownPicture(data) else {
                problem = t("That picture could not be read.")
                return
            }
            attempt { try await client.setRoomPicture(roomId: id, mime: "image/jpeg", bytes: picture) }
        }
    }

    private func attempt(_ work: @escaping () async throws -> Void) {
        problem = nil
        Task {
            do { try await work() } catch { problem = said(error) }
        }
    }
}

/// What a space holds, to take out of it; and the way to put a room in it.
private struct SpaceRoomsPage: View {
    let way: SpaceWay
    let id: String
    @State private var mayAdd = false
    @State private var taking: PublicRoom?
    @State private var busy = false
    @State private var problem: String?

    private var reading: SpaceReading { way.reading(id) }

    var body: some View {
        List {
            if let problem { ErrorText(problem, id: "space-rooms-problem").raised() }
            if mayAdd {
                Section {
                    cardRow(t("Add a room"), "plus", trailing: .chevron()) { way.path.append(.add(id)) }
                        .accessibilityIdentifier("space-add")
                }
                .raised()
            }
            if let home = reading.home {
                part(t("Spaces"), home.subspaces, whole: home.more == nil)
                part(t("Rooms"), home.rooms, whole: home.more == nil)
                if home.more == nil && home.rooms.isEmpty && home.subspaces.isEmpty {
                    EmptyState(text: t("No rooms in this space."), id: "space-empty").stateRow().raised()
                }
            }
            SpaceEnd(reading: reading)
        }
        .surfaces()
        .disabled(busy)
        .navigationTitle(t("Rooms in this space"))
        .navigationBarTitleDisplayMode(.inline)
        .task { reading.start() }
        .task(id: way.info(id).details) { mayAdd = await mayList(way, id) }
        .alert(t("Take {room} out of {space}?", ["room": taking.map(called) ?? "", "space": way.name(id)]),
               isPresented: Binding(get: { taking != nil }, set: { if !$0 { taking = nil } }), presenting: taking) { room in
            Button(t("Take out"), role: .destructive) { take(room) }
            Button(t("Cancel"), role: .cancel) {}
        } message: { _ in
            Text(t("It stays as it is, and everyone in it stays in it. It is no longer found through this space."))
        }
    }

    @ViewBuilder private func part(_ title: String, _ rooms: [PublicRoom], whole: Bool) -> some View {
        if !rooms.isEmpty {
            Section {
                ForEach(rooms, id: \.id) { room in
                    let name = called(room)
                    let button = Button { taking = room } label: { Text(t("Take out")).font(.labelLarge).foregroundStyle(Theme.error).touchArea() }
                        .buttonStyle(.borderless)
                        .accessibilityLabel(t("Take out: {name}", ["name": name]))
                        .accessibilityIdentifier("space-take-out \(name)")
                    ListRow(name, supporting: room.alias ?? peopleCount(room.members),
                            leading: .picture(way.session, id: room.id, name: name, mxc: room.avatarUrl),
                            trailing: mayAdd ? .control(AnyView(button)) : .none, highlight: .card)
                        .accessibilityIdentifier("space-held \(name)")
                }
            } header: {
                SectionHeader(title, count: whole ? rooms.count : nil, inCards: true)
            }
            .raised()
        }
    }

    private func take(_ room: PublicRoom) {
        busy = true
        problem = nil
        Task {
            do {
                try await way.session.client.removeRoomFromSpace(spaceId: id, roomId: room.id)
                way.tell(t("Taken out of the space."))
                reading.anew()
                way.session.listState.made += 1
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}

/// A room the user is in, chosen by name from all of them, to list in a space. Not those the
/// space holds already, also deeper down.
private struct AddRoomPage: View {
    let way: SpaceWay
    let id: String
    @State private var rooms = FollowedRooms()
    @State private var sought = ""
    @State private var held: Set<String>?
    @State private var failed: String?
    @State private var attempts = 0
    @State private var chosen: RoomSummary?
    @State private var busy = false
    @State private var problem: String?

    private var client: Client { way.session.client }
    private var choices: [RoomSummary]? {
        guard let held, let list = rooms.list else { return nil }
        return list.rooms.filter { $0.membership == .joined && !$0.isDirect && !$0.isSpace && $0.replacedBy == nil && !held.contains($0.id) }
    }

    var body: some View {
        List {
            Group {
                SearchField(t("Search rooms"), text: $sought, id: "space-add-search")
                    .padding(.vertical, Space.s)
                    .listRowInsets(EdgeInsets(top: 0, leading: Space.l, bottom: 0, trailing: Space.l))
                    .listRowSeparator(.hidden)
                if let problem { ErrorText(problem, id: "space-add-problem").stateInset() }
                if let failed {
                    ErrorText(failed, id: "space-add-failed") { attempts += 1 }.stateInset()
                } else if let choices {
                    ForEach(choices) { room in
                        let name = name(room)
                        ListRow(name, supporting: peopleCount(room.memberCount),
                                leading: .picture(way.session, id: room.pictureId, name: name, mxc: room.avatarUrl)) { chosen = room }
                            .accessibilityIdentifier("space-add-choice \(name)")
                    }
                    if rooms.list?.hasMore == true {
                        ProgressView()
                            .frame(maxWidth: .infinity, minHeight: Touch.least)
                            .task { rooms.showMore() }
                            .id(rooms.list?.rooms.count)
                    } else if choices.isEmpty {
                        EmptyState(text: sought.trimmed.isEmpty ? t("No rooms to add.") : t("No room with that name."), id: "space-add-none").stateRow()
                    }
                } else {
                    LoadingRows(shape: .twoLine, words: t("Loading rooms…")).stateRow()
                }
            }
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        .surfaces()
        .disabled(busy)
        .navigationTitle(t("Add a room"))
        .navigationBarTitleDisplayMode(.inline)
        .task { rooms.follow(client, filters: [.rooms]) }
        .onChange(of: sought) { rooms.find(sought.trimmed) }
        .task(id: attempts) {
            failed = nil
            do {
                held = Set(try await client.spaceRooms(spaceId: id).map(\.id))
            } catch {
                if !Task.isCancelled { failed = said(error) }
            }
        }
        .alert(t("Add {room} to {space}?", ["room": chosen.map(name) ?? "", "space": way.name(id)]),
               isPresented: Binding(get: { chosen != nil }, set: { if !$0 { chosen = nil } }), presenting: chosen) { room in
            Button(t("Add")) { add(room) }
            Button(t("Cancel"), role: .cancel) {}
        } message: { _ in
            Text(t("People who can see this space may discover the room. Who can join stays the same."))
        }
    }

    private func name(_ room: RoomSummary) -> String { room.name.isEmpty ? t("Unnamed room") : room.name }

    private func add(_ room: RoomSummary) {
        busy = true
        problem = nil
        Task {
            do {
                try await client.addRoomToSpace(spaceId: id, roomId: room.id)
                way.tell(t("Room added."))
                way.reading(id).anew()
                way.session.listState.made += 1
                if way.path.last == .add(id) { way.path.removeLast() }
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}
