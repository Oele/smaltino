import SwiftUI

/// A search starts with this many letters; the homeserver takes no fewer either.
private let shortest = 3

/// The two sides of the search: conversations by name, and messages by what they say.
enum SearchTab: Hashable { case chats, messages }

/// A period counted back from now.
enum Span: String, CaseIterable {
    case week, month, year

    var days: Int {
        switch self {
        case .week: 7
        case .month: 30
        case .year: 365
        }
    }
}

/// When a message was said, as the search's chip chooses it.
enum Period: Hashable {
    /// In the last 7 or 30 days or 12 months, counted back from now.
    case last(Span)
    /// In one year of the calendar.
    case year(Int)
    /// Between two days, both included, each given as its first moment here.
    case between(from: Date, to: Date)
}

/// A search as it stands: where it looks, what is typed, and what that found. Its screen
/// keeps it, so that it is still there when one of its finds has been looked at.
///
/// Where a message search happens is the core's decision, room by room: the server
/// searches a room it can read, and this device searches an encrypted one, among the
/// messages it holds. As on Android (ui/Search.kt).
@Observable @MainActor
final class Search {
    /// The conversation whose messages are searched: the one the search was opened from.
    /// None for all conversations.
    let roomId: String?
    /// What is looked for: conversations by their name, or messages by what they say.
    var tab: SearchTab
    var text = ""
    /// Who said it.
    var sender: Person?
    /// When it was said.
    var period: Period?
    /// What kind of message it is.
    var kind: SearchKind?

    private var results: SearchResults?
    /// What `results` were found for: the place searched, the words and the filters.
    private var resultsFor: String?
    /// What can be asked beside the words where the search is: the core's to say.
    private(set) var can: SearchAbilities?
    private(set) var busy = false
    /// Loading older messages, for a search here that reaches further back.
    private(set) var reaching = false
    private(set) var problem: String?
    /// The conversations whose name has what is typed; nil until the core has said.
    private(set) var chats: [RoomSummary]?
    private(set) var moreChats = false
    /// The room list of the search's own, narrowed down to a name: the list on the first
    /// screen stays whole.
    @ObservationIgnored private var listed: RoomListSubscription?

    init(roomId: String?) {
        self.roomId = roomId
        // From the list: conversations by name, first. From a conversation: its messages.
        tab = roomId == nil ? .chats : .messages
    }

    var wanted: String { text.trimmed }

    /// The period, if it can be asked where the search is.
    var periodHere: Period? { can?.period == true ? period : nil }

    /// The kind, if it can be asked where the search is.
    var kindHere: SearchKind? { kind.flatMap { can?.kinds.contains($0) == true ? $0 : nil } }

    /// Enough to search for: some words, or a filter alone where that can be searched for
    /// (the device always; a server that says it takes it).
    var enough: Bool {
        let filtered = sender != nil || periodHere != nil || kindHere != nil
        return wanted.count >= shortest || (wanted.isEmpty && filtered && can?.withoutWords == true)
    }

    /// The place searched, the words and the filters that can be asked there, as one name.
    var key: String {
        [roomId ?? "", wanted, sender?.userId ?? "", periodHere.map { "\($0)" } ?? "", kindHere.map { "\($0)" } ?? ""]
            .joined(separator: "\n")
    }

    /// What was found for the search as it stands now; nil when that was not searched for yet.
    var found: SearchResults? { resultsFor == key ? results : nil }

    /// The filter for the core, as of now ("the last 7 days" are counted back from this
    /// moment), as far as it can be asked where the search is: in a room the server
    /// searches, only what the server applies itself.
    func filter(now: Date = .now) -> SearchFilter {
        let calendar = Calendar.current
        func millis(_ date: Date?) -> UInt64? { date.map { UInt64(max($0.timeIntervalSince1970, 0) * 1000) } }
        func startOfYear(_ year: Int) -> Date? { calendar.date(from: DateComponents(year: year, month: 1, day: 1)) }
        let (after, before): (Date?, Date?) = switch periodHere {
        case nil: (nil, nil)
        case let .last(span): (now.addingTimeInterval(-Double(span.days) * 24 * 60 * 60), nil)
        // From the first moment of the year to the first of the next, in the user's own time.
        case let .year(year): (startOfYear(year), startOfYear(year + 1))
        // From the start of the first day to the end of the last, in the user's own time.
        case let .between(from, to): (from, calendar.date(byAdding: .day, value: 1, to: to))
        }
        return SearchFilter(senders: sender.map { [$0.userId] } ?? [], after: millis(after), before: millis(before), kind: kindHere)
    }

    /// Begins: what can be asked here, and the conversations to find one among.
    func open(_ client: Client) async {
        if listed == nil {
            listed = client.subscribeRooms(listener: RoomListHeard { [weak self] list in
                onMain {
                    self?.chats = list.rooms
                    self?.moreChats = list.hasMore
                }
            })
            listed?.find(text: wanted)
        }
        if can == nil { can = try? await client.searchAbilities(roomId: roomId) }
    }

    /// Narrows the conversations down to those whose name has what is typed.
    func findChats() { listed?.find(text: wanted) }

    func showMoreChats() { listed?.showMore() }

    private func ask(_ client: Client, _ words: String, _ filter: SearchFilter, more: String?) async throws -> SearchResults {
        if let roomId {
            try await client.searchRoom(roomId: roomId, text: words, filter: filter, more: more)
        } else {
            try await client.searchAll(text: words, filter: filter, more: more)
        }
    }

    /// Searches for what is typed, a moment after the last key: typing on drops the search
    /// that was on its way (the screen gives this up, and asks again). What is already
    /// found for these words is not looked for again.
    func look(_ client: Client) async {
        problem = nil
        let key = key
        // (Not waiting for what can be asked: who said it always can, the rest once known.)
        guard tab == .messages, enough, resultsFor != key else {
            busy = false
            return
        }
        busy = true
        try? await Task.sleep(for: .milliseconds(300))
        guard !Task.isCancelled else { return }
        do {
            let found = try await ask(client, wanted, filter(), more: nil)
            guard !Task.isCancelled else { return }
            results = found
            resultsFor = key
        } catch {
            guard !Task.isCancelled else { return }
            problem = said(error)
        }
        busy = false
    }

    /// Whether what was found was looked for before this device had caught up with the server
    /// (the app just started).
    var behind: Bool { found?.behind == true }

    /// Looks once more when it has caught up, in place, for what came meanwhile.
    func lookAgain(_ client: Client) async {
        guard behind else { return }
        let key = key
        guard await client.caughtUp(), !Task.isCancelled,
              var again = try? await ask(client, wanted, filter(), more: nil),
              !Task.isCancelled, resultsFor == key else { return }
        again.behind = false
        results = again
    }

    /// The rest of what the server found.
    func more(_ client: Client) async {
        guard let had = found, let more = had.more else { return }
        let key = key
        busy = true
        do {
            let next = try await ask(client, wanted, filter(), more: more)
            // The server's next results can be older than some, and newer than others, of
            // what this device found.
            if resultsFor == key {
                var all = had
                all.hits = (had.hits + next.hits).sorted { $0.timestamp > $1.timestamp }
                all.more = next.more
                results = all
            }
        } catch {
            problem = said(error)
        }
        busy = false
    }

    /// Older messages of what this device searches, loaded and searched too.
    func further(_ client: Client) async {
        let key = key
        let (words, filter) = (wanted, filter())
        reaching = true
        problem = nil
        do {
            try await client.searchFurtherBack(roomId: roomId)
            let found = try await ask(client, words, filter, more: nil)
            if resultsFor == key { results = found }
        } catch {
            problem = said(error)
        }
        reaching = false
    }
}

/// What of a search is looked at, in its conversation, on top of the search: a conversation
/// found by its name, or the one a found message is in, at that message.
private struct LookedAt: Hashable {
    let roomId: String
    let eventId: String?
}

private extension SearchHit {
    var place: LookedAt { LookedAt(roomId: roomId, eventId: eventId) }
}

/// A choice of the search's filters that needs a form of its own.
private enum Choosing: String, Identifiable {
    case sender, days
    var id: String { rawValue }
}

/// The one search of the app, from the room list or from a conversation: one box, and as
/// soon as something is typed two tabs. Chats are the conversations whose name has it (as
/// the room list's own finding did), a touch opens one. Messages are those that say it: in
/// the room the search was opened from, else in all conversations; a touch on one goes to
/// it, in its own room. What is opened lies on top of the search, which is there again,
/// as it was, on the way back.
///
/// Who searched, the server or this device, and how far, is said under the results.
/// As on Android (ui/Search.kt).
struct SearchView: View {
    let session: Session
    @Environment(Account.self) private var account

    /// Pushes what a find opens over the search, as a page of the stack's path (`RoomPage`);
    /// without it, the search presents it itself (`looked`).
    private let pages: ((RoomPage) -> Void)?
    @State private var search: Search
    @State private var looked: LookedAt?
    @State private var lastOpened: LookedAt?
    @State private var choosing: Choosing?
    @State private var ownProfile: Person?
    @FocusState private var typing: Bool

    /// `roomId` is the conversation the search is opened from, whose messages it searches;
    /// without one it searches all conversations.
    init(session: Session, roomId: String? = nil, pages: ((RoomPage) -> Void)? = nil) {
        self.session = session
        self.pages = pages
        _search = State(initialValue: Search(roomId: roomId))
    }

    private var everywhere: Bool { search.roomId == nil }

    var body: some View {
        VStack(spacing: 0) {
            head
            if search.tab == .chats { chats } else { messages }
        }
        .navigationTitle(t("Search"))
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(item: $looked) { place in
            if let eventId = place.eventId {
                FoundRoom(session: session, roomId: place.roomId, sought: eventId) { looked = nil }
            } else {
                // (A conversation found by its name, as it stands for the user: an invitation
                // shows what the room is, as from the list.)
                AskedOrRoom(session: session, roomId: place.roomId, back: { looked = nil }) {
                    FoundRoom(session: session, roomId: place.roomId) { looked = nil }
                }
            }
        }
        .task { await search.open(session.client) }
        .onChange(of: search.key) { lastOpened = nil }
        // A moment after the last key, and when a filter changes.
        .task(id: [search.key, "\(search.tab)", "\(search.enough)"]) { await search.look(session.client) }
        // And once this device has caught up with the server, if it had not.
        .task(id: [search.key, "\(search.behind)"]) { await search.lookAgain(session.client) }
        .onChange(of: [search.wanted, "\(search.tab)"], initial: true) {
            if search.tab == .chats { search.findChats() }
        }
        // Ready to type in, once the screen has come in. Not when the way back from a find
        // leads here.
        .task {
            guard search.text.isEmpty else { return }
            try? await Task.sleep(for: .milliseconds(500))
            if !Task.isCancelled { typing = true }
        }
        .sheet(item: $choosing) { which in
            switch which {
            case .sender: fromWhom
            case .days:
                ChooseDays(cancel: { choosing = nil }) { from, to in
                    search.period = .between(from: from, to: to)
                    choosing = nil
                }
            }
        }
    }

    /// The box, the two tabs, the filters, and what there is to say about the search.
    private var head: some View {
        VStack(alignment: .leading, spacing: Space.s) {
            SearchField(everywhere ? t("Search") : t("Search this conversation"), text: $search.text, id: "search",
                        focus: $typing)
            // The two tabs, once something is typed. (Parental control refuses a search of
            // all messages: then there are only chats.)
            if !search.text.isEmpty && !(everywhere && ParentalControl.shared.locked) {
                Picker(t("Search"), selection: $search.tab) {
                    Text(t("Chats")).tag(SearchTab.chats)
                    Text(t("Messages")).tag(SearchTab.messages)
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("search-tabs")
                .chipsAtLargeText(t("Search"), id: "search-tabs",
                                  options: [(SearchTab.chats, t("Chats")), (.messages, t("Messages"))], chosen: search.tab) { search.tab = $0 }
            }
            if search.tab == .messages {
                SearchFilters(search: search, ownId: session.userId) { choosing = $0 }
                // How it stands, in a line that is heard as it changes: with a small spinner
                // while the server is asked (an inline loader), in the words of an empty state
                // where nothing says that.
                HStack(spacing: Space.s) {
                    if search.busy || search.reaching { ProgressView().accessibilityHidden(true) }
                    Text(status)
                        .font(.bodyMedium)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .accessibilityIdentifier("search-status")
                }
                if !search.busy && (search.found?.hits.isEmpty ?? true) {
                    Text(t("\"Quotes\" find words together, -word leaves a word out, and or finds either."))
                        .font(.bodySmall)
                        .foregroundStyle(Theme.onSurfaceVariant)
                }
            } else if !search.wanted.isEmpty && search.chats != nil && named.isEmpty {
                Text(t("No conversation by that name."))
                    .font(.bodyMedium)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .accessibilityIdentifier("search-status")
            }
            if let problem = search.problem {
                ErrorText(problem, id: "problem")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
    }

    /// How the search of messages stands, in a line.
    private var status: String {
        if search.reaching { return t("Loading older messages…") }
        if search.busy { return t("Searching…") }
        guard let found = search.found else {
            return search.can?.withoutWords == true
                ? t("Type {SHORTEST} letters or more, or choose a filter.", ["SHORTEST": shortest])
                : t("Type {SHORTEST} letters or more.", ["SHORTEST": shortest])
        }
        let count = found.hits.count
        if count == 0 { return t("No message says that.") }
        return (count == 1 ? t("1 message") : t("{n} messages", ["n": count])) + (found.more != nil ? t(", and more") : "")
    }

    /// The conversations whose name has what is typed. (A space is no conversation: as in
    /// the list of rooms, which leaves them out.)
    private var named: [RoomSummary] {
        search.wanted.isEmpty ? [] : (search.chats ?? []).filter { !$0.isSpace || $0.membership == .invited }
    }

    private var chats: some View {
        List {
            Group {
                // While the conversations come: rows in their shape.
                if search.chats == nil && !search.wanted.isEmpty {
                    LoadingRows(shape: .twoLine, words: t("Loading your conversations…")).stateRow()
                }
                // (The room list's own rows: RoomsView.swift.)
                ForEach(named) { room in
                    if room.membership == .invited {
                        // (Opened, what the room is and who invited, as from the list:
                        // `AskedOrRoom`, around what is looked at.)
                        InvitationRow(session: session, room: room, open: { look(at: room.id) }, joined: { look(at: room.id) })
                    } else {
                        RoomRow(session: session, room: room) { look(at: room.id) }
                            .accessibilityIdentifier("chat \(room.name)")
                    }
                }
                if search.moreChats && !search.wanted.isEmpty {
                    ProgressView()
                        .frame(maxWidth: .infinity)
                        .onAppear { search.showMoreChats() }
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        // (What is found comes and goes as rows do, as more is typed: `listMotion`.)
        .listMotion(named.map(\.id))
        .scrollDismissesKeyboard(.immediately)
    }

    @ViewBuilder private var messages: some View {
        if let found = search.found {
            ScrollViewReader { reader in
                hitList(found)
                    .onAppear {
                        if let lastOpened { reader.scrollTo(lastOpened) }
                    }
            }
        } else {
            Spacer(minLength: 0)
        }
    }

    private func hitList(_ found: SearchResults) -> some View {
        List {
            Group {
                ForEach(found.hits, id: \.place) { hit in
                    let selected = lastOpened == hit.place
                    Button { look(at: hit.roomId, hit.eventId) } label: {
                        // What of it says what was searched for (the core's excerpt), marked.
                        HitRow(hit: hit, withRoom: everywhere, marks: found.marks, selected: selected)
                    }
                    .accessibilityAddTraits(selected ? .isSelected : [])
                    .accessibilityIdentifier("hit")
                    .pressedRow(raised: false)
                }
                if found.more != nil {
                    Button(t("More results")) { Task { await search.more(session.client) } }
                        .disabled(search.busy)
                        .accessibilityIdentifier("search-more")
                }
                Text(everywhere ? searchedEverywhere(found) : searchedHere(found))
                    .font(.bodySmall)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .listRowSeparator(.hidden)
                    .accessibilityIdentifier("searched")
                // Older messages of what this device searches, loaded and searched too.
                if found.roomsHere > 0 && !found.wholeHistoryHere {
                    Button(t("Search further back")) { Task { await search.further(session.client) } }
                        .disabled(search.busy || search.reaching)
                        .accessibilityIdentifier("search-further")
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        // (More found, and further back, comes in as rows do: `listMotion`.)
        .listMotion(found.hits.map(\.place))
        .scrollDismissesKeyboard(.immediately)
    }

    /// Opens a conversation on top of the search, at a message in it if one is given.
    private func look(at roomId: String, _ eventId: String? = nil) {
        typing = false
        let place = LookedAt(roomId: roomId, eventId: eventId)
        if eventId != nil { lastOpened = place }
        if let pages { pages(.found(roomId: roomId, sought: eventId)) } else { looked = place }
    }

    /// Whose messages: someone found by name or address, or anyone's again.
    private var fromWhom: some View {
        let me = ownProfile?.userId == session.userId ? ownProfile : nil
        let person = me ?? Person(userId: session.userId, displayName: account.names[session.userId], avatarUrl: nil)
        return NavigationStack {
            Form {
                Section {
                    Button(t("From me")) {
                        search.sender = person
                        choosing = nil
                    }
                    .accessibilityAddTraits(search.sender?.userId == session.userId ? .isSelected : [])
                    .accessibilityIdentifier("search-from-me")
                    Button(t("From anyone")) {
                        search.sender = nil
                        choosing = nil
                    }
                    .accessibilityAddTraits(search.sender == nil ? .isSelected : [])
                    .accessibilityIdentifier("search-from-anyone")
                }
                .raised()
                PeoplePicker(session: session, label: t("From whom?"), localPerson: person, atOnce: true) { person in
                    search.sender = person
                    choosing = nil
                }
                .raised()
            }
            .surfaces()
            .task(id: session.userId) {
                if ownProfile?.userId != session.userId {
                    ownProfile = try? await session.client.profile()
                }
            }
            .navigationTitle(t("From whom?"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { choosing = nil }.onGlass().accessibilityIdentifier("cancel")
                }
            }
        }
    }
}

/// The search's filters, as filter chips: who said it, when, and what kind of message it is.
/// Each opens its choices (whose, on a sheet; when and what kind, in a menu); "anyone", "any
/// time" and "any kind" are among them. Chosen while it narrows the search down.
private struct SearchFilters: View {
    let search: Search
    let ownId: String
    let choose: (Choosing) -> Void

    private var senderName: String {
        guard let sender = search.sender else { return t("From anyone") }
        if sender.userId == ownId { return t("From me") }
        return t("From {name}", ["name": sender.displayName ?? localpart(sender.userId)])
    }

    var body: some View {
        // (Each touched over 44 points, without moving: `SidewaysRow`.)
        SidewaysRow {
            HStack(spacing: Space.s) {
                Chip(senderName, kind: .filter, chosen: search.sender != nil) { choose(.sender) }
                    .accessibilityIdentifier("search-from")
                // Only what can be asked here: in a room the server searches, what the server applies.
                if search.can?.period == true {
                    Chip(filter: search.period.map(periodName) ?? t("Any time"), chosen: search.period != nil, menu: {
                        choice(t("Any time"), "search-any-time", search.period == nil) { search.period = nil }
                        ForEach(Span.allCases, id: \.self) { span in
                            choice(spanName(span), "search-last-\(span.rawValue)", search.period == .last(span)) { search.period = .last(span) }
                        }
                        let thisYear = Calendar.current.component(.year, from: .now)
                        choice(String(thisYear), "search-year-this", search.period == .year(thisYear)) { search.period = .year(thisYear) }
                        choice(String(thisYear - 1), "search-year-before", search.period == .year(thisYear - 1)) { search.period = .year(thisYear - 1) }
                        Button(t("Between these days") + "…") { choose(.days) }
                            .accessibilityIdentifier("search-between")
                    })
                    .accessibilityIdentifier("search-when")
                }
                if let kinds = search.can?.kinds, !kinds.isEmpty {
                    Chip(filter: search.kindHere.map(kindName) ?? t("Any kind"), chosen: search.kindHere != nil, menu: {
                        choice(t("Any kind"), "search-kind-any", search.kindHere == nil) { search.kind = nil }
                        ForEach(kinds, id: \.self) { kind in
                            choice(kindName(kind), "search-kind-\(kind)", search.kindHere == kind) { search.kind = kind }
                        }
                    })
                    .accessibilityIdentifier("search-kind")
                }
            }
        }
        .accessibilityIdentifier("search-filters")
    }

    /// One choice of a chip's menu, with a mark on the one that holds.
    private func choice(_ name: String, _ identifier: String, _ holds: Bool, _ choose: @escaping () -> Void) -> some View {
        Button(action: choose) {
            if holds { Label(name, systemImage: "checkmark") } else { Text(name) }
        }
        .accessibilityIdentifier(identifier)
    }
}

/// Choosing two days, up to today; each given as the start of that day, here. One day
/// chosen twice is that day alone.
private struct ChooseDays: View {
    let cancel: () -> Void
    let chosen: (Date, Date) -> Void
    @State private var from = Date.now
    @State private var to = Date.now

    var body: some View {
        NavigationStack {
            Form {
                // (The first no later than the last, the last no later than today.)
                DateField(t("From"), date: $from, in: Date.distantPast...to, id: "search-days-from")
                    .raised()
                DateField(t("To"), date: $to, in: from...Date.now, id: "search-days-to")
                    .raised()
                Section {
                    Button(t("Between these days")) {
                        let calendar = Calendar.current
                        chosen(calendar.startOfDay(for: from), calendar.startOfDay(for: to))
                    }
                    .accessibilityIdentifier("search-days-go")
                }
                .raised()
            }
            .surfaces()
            .environment(\.locale, Locale(identifier: Language.current))
            .navigationTitle(t("When"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel"), action: cancel).onGlass().accessibilityIdentifier("cancel")
                }
            }
        }
        .presentationDetents([.medium])
    }
}

/// A message that says what was searched for: where and by whom it was said, when, and
/// the part of it that says so.
private struct HitRow: View {
    let hit: SearchHit
    let withRoom: Bool
    let marks: [String]
    let selected: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            if withRoom {
                Text(hit.roomName.isEmpty ? t("Unnamed room") : hit.roomName)
                    .font(.labelSmall)
                    .foregroundStyle(selected ? Theme.onTertiaryContainer : Theme.onSurfaceVariant)
                    .lines(1)
            }
            HStack(alignment: .firstTextBaseline, spacing: Space.s) {
                Text(hit.sender.displayName ?? localpart(hit.sender.userId))
                    .font(.titleSmall)
                    .lines(1)
                Text("\(dayLabel(hit.timestamp)), \(clockTime(hit.timestamp))")
                    .font(.labelSmall)
                    .foregroundStyle(selected ? Theme.onTertiaryContainer : Theme.onSurfaceVariant)
                    .lineLimit(1)
            }
            // Not cut short: the excerpt is short already, and shows each place that matches.
            Text(marked(hit.excerpt, marks))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .foregroundStyle(selected ? Theme.onTertiaryContainer : Theme.onSurface)
        .padding(.vertical, Space.xxs)
        .padding(.leading, Space.s)
        .background(alignment: .leading) {
            if selected {
                Theme.tertiaryContainer
                    .overlay(alignment: .leading) {
                        Rectangle().fill(Theme.onTertiaryContainer).frame(width: Space.xxs)
                    }
                    .accessibilityHidden(true)
            }
        }
        .contentShape(Rectangle())
    }
}

/// `text` with every word and phrase that was searched for (`marks`, the core's) marked in it.
private func marked(_ text: String, _ marks: [String]) -> AttributedString {
    var shown = AttributedString(text)
    for mark in marks where !mark.isEmpty {
        var from = text.startIndex
        while let found = text.range(of: mark, options: .caseInsensitive, range: from..<text.endIndex) {
            if let range = Range(found, in: shown) {
                shown[range].backgroundColor = Theme.primaryContainer
                shown[range].foregroundColor = Theme.onPrimaryContainer
            }
            from = found.upperBound
        }
    }
    return shown
}

/// A kind of message, by its name.
private func kindName(_ kind: SearchKind) -> String {
    switch kind {
    case .pictures: t("Pictures and videos")
    case .files: t("Files")
    case .links: t("Links")
    case .attachments: t("With an attachment")
    }
}

/// A period counted back from now, by its name. Not "last year": that was read as the year
/// before this one, so the years of the calendar are choices of their own.
private func spanName(_ span: Span) -> String {
    switch span {
    case .week: t("Last 7 days")
    case .month: t("Last 30 days")
    case .year: t("Last 12 months")
    }
}

/// What the chip of a period says.
private func periodName(_ period: Period) -> String {
    switch period {
    case let .last(span): return spanName(span)
    case let .year(year): return String(year)
    case let .between(from, to):
        let day = { (date: Date) in
            date.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted).locale(Locale(identifier: Language.current)))
        }
        return from == to ? day(from) : "\(day(from)) – \(day(to))"
    }
}

/// A day as it reads inside a sentence: "today" and "yesterday" without their capital.
private func since(_ timestamp: UInt64) -> String {
    let day = dayLabel(timestamp)
    return day == t("Today") || day == t("Yesterday") ? day.lowercased() : day
}

/// Who searched one room, and how far.
private func searchedHere(_ results: SearchResults) -> String {
    if results.onServer { return t("The server searched all of this room's history.") }
    guard let oldest = results.oldest else {
        return t("Searched on this device, which holds no messages of this room yet.")
    }
    return t("Searched on this device: the {n} messages it holds of this room, back to {since}. The room is encrypted, so the server cannot search it.",
             ["n": results.lookedThrough, "since": since(oldest)])
        + (results.wholeHistoryHere ? " " + t("That is all of its history.") : "")
}

/// Who searched which conversations, and how far.
private func searchedEverywhere(_ results: SearchResults) -> String {
    // Each with one conversation and with several: languages differ in more than a letter.
    var said: [String] = []
    let (there, here) = (results.roomsOnServer, results.roomsHere)
    if there > 0 {
        said.append(there == 1
            ? t("The server searched all the history of the 1 conversation it can read.")
            : t("The server searched all the history of the {n} conversations it can read.", ["n": there]))
    }
    if here > 0 {
        if let oldest = results.oldest {
            said.append(here == 1
                ? t("This device searched the 1 encrypted conversation, which the server cannot search: the {messages} messages it holds of them, back to {since}.",
                    ["messages": results.lookedThrough, "since": since(oldest)])
                : t("This device searched the {n} encrypted conversations, which the server cannot search: the {messages} messages it holds of them, back to {since}.",
                    ["n": here, "messages": results.lookedThrough, "since": since(oldest)]))
            if results.wholeHistoryHere {
                said.append(here == 1 ? t("That is all of its history.") : t("That is all of their history."))
            }
        } else {
            said.append(here == 1
                ? t("This device holds no messages yet of the 1 encrypted conversation, which the server cannot search.")
                : t("This device holds no messages yet of the {n} encrypted conversations, which the server cannot search.", ["n": here]))
        }
    }
    return said.joined(separator: " ")
}
