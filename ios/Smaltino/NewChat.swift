import SwiftUI

/// What the list's "+" offers to start, in the order of its menu.
enum Starting: String, Identifiable, CaseIterable {
    case person, room, space, join

    var id: String { rawValue }

    /// What it is called: in the menu of the "+", and over the form it opens.
    var title: String {
        switch self {
        case .person: t("Chat with someone")
        case .room: t("New room")
        case .space: t("New space")
        case .join: t("Join a room")
        }
    }

    var symbol: String {
        switch self {
        case .person: "person"
        case .room: "bubble.left.and.bubble.right"
        case .space: "square.grid.2x2"
        case .join: "arrow.right.to.line"
        }
    }
}

/// Starting something, as chosen from the list's "+": a conversation with one person, a new
/// room (in a space, if one is chosen), a new space, or joining a room that is there to be
/// joined. `opened` is called with the room to show, which the room list may not hold yet.
/// As on Android (ui/NewChat.kt).
struct NewChatView: View {
    let session: Session
    let kind: Starting
    let opened: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var busy = false
    @State private var problem: String?
    /// What is filled in for a new room: kept here while it is being made (the form goes
    /// then), and there again where the server refused it (its address, say), to be changed.
    @State private var room = RoomForm()
    /// A room is joined to the end also when this is closed on the way (Joins.swift).
    @State private var join = RoomJoin()

    var body: some View {
        NavigationStack {
            Form {
                if let problem {
                    ErrorText(problem, id: "problem").raised()
                }
                // (While it is being made, joined or opened: a spinner over the form, below.)
                if !busy && !join.joining {
                    switch kind {
                    // The conversation with them, if there is one, or a new one: encrypted.
                    case .person:
                        PeoplePicker(session: session, label: t("Who do you want to talk to?"), exclude: [session.userId], atOnce: true) { person in
                            start { try await session.client.startDirectChat(userId: person.userId) }
                        }
                        .raised()
                    case .room:
                        NewRoom(session: session, form: room) {
                            let form = room
                            start {
                                let roomId = try await session.client.createRoom(
                                    name: form.name.trimmed.isEmpty ? nil : form.name.trimmed, invite: form.invited.map(\.userId),
                                    encrypted: form.encrypted, space: form.space, publicRoom: form.publicRoom,
                                    address: form.publicRoom && !form.address.isEmpty ? form.address : nil)
                                // (The space's rooms are asked again: RoomList.swift.)
                                session.listState.made += 1
                                return roomId
                            }
                        }
                        .raised()
                    // A new space is not opened as a conversation: it is chosen above the
                    // list, once the list has it, and its rooms are made from there.
                    case .space:
                        NewSpace(session: session) { name, invited in
                            busy = true
                            problem = nil
                            Task {
                                do {
                                    session.listState.awaited = try await session.client.createSpace(name: name, invite: invited)
                                    dismiss()
                                } catch {
                                    problem = said(error)
                                    busy = false
                                }
                            }
                        }
                        .raised()
                    case .join:
                        JoinRoom(
                            session: session,
                            join: { address in joinRoom(address) { try await session.client.join(address: address) } },
                            ask: { address, reason in joinRoom(address) { try await session.client.knock(address: address, reason: reason) } },
                            open: { roomId in
                                dismiss()
                                opened(roomId)
                            })
                            .raised()
                    }
                }
            }
            .surfaces()
            // What is being waited for, as the web says it.
            .overlay {
                if join.joining {
                    JoiningView(join: join)
                } else if busy {
                    LoadingView(words: kind == .room || kind == .space ? t("Creating…") : t("Opening…"))
                }
            }
            .navigationTitle(kind.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    // (Closing does not cancel a join, so it is not called that.)
                    Button(join.joining ? t("Close") : t("Cancel")) {
                        join.close()
                        dismiss()
                    }
                    .onGlass().accessibilityIdentifier("cancel")
                }
            }
        }
        .onDisappear { join.close() }
    }

    private func joinRoom(_ address: String, _ ask: @escaping () async throws -> String) {
        problem = nil
        join.join(address, ask: ask, failed: { problem = $0 }, joined: { roomId in
            dismiss()
            opened(roomId)
        })
    }

    private func start(_ make: @escaping () async throws -> String) {
        busy = true
        problem = nil
        room.addressProblem = nil
        Task {
            do {
                let roomId = try await make()
                dismiss()
                opened(roomId)
            } catch ClientError.AddressTaken {
                // What was wrong with the address is said beside it, where it is changed.
                room.addressProblem = t("Another room has this address. Choose another.")
                busy = false
            } catch ClientError.AddressInvalid {
                room.addressProblem = t("This address cannot be used. Choose another.")
                busy = false
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}

/// A full Matrix ID: `@name:server`.
private let fullId = /@[^:\s]+:\S+/

/// Someone, in a row of two lines (`ListRow`): their picture, their name, and their address
/// under it; at its end what is known of them, or a control. A touch does `action`, where
/// it is given. As on Android (ui/People.kt, `PersonRow`).
struct PersonRow: View {
    let session: Session
    let person: Person
    var trailing: Trailing = .none
    var highlight: RowHighlight = .inset
    var action: (() -> Void)?

    var body: some View {
        let name = person.displayName ?? localpart(person.userId)
        ListRow(name, supporting: person.userId,
                leading: .picture(session, id: person.userId, name: name, mxc: person.avatarUrl),
                trailing: trailing, density: .twoLine, highlight: highlight, action: action)
    }
}

/// A field for finding someone: a name searches the server's directory, a full Matrix ID
/// (@name:server) looks that exact person up. A section of a form.
struct PeoplePicker: View {
    let session: Session
    let label: String
    var exclude: Set<String> = []
    var localPerson: Person? = nil
    /// Whether the field has the keyboard as it comes: where finding someone is what the sheet
    /// is for (not among the fields of a new room, whose name has it).
    var atOnce = false
    let pick: (Person) -> Void
    @State private var query = ""
    @FocusState private var typing: Bool
    @State private var people: [Person] = []
    /// What to say under the field, if anything.
    @State private var status: String?
    @State private var failed = false
    /// Whether the search is under way (`status` says so).
    @State private var searching = false

    private var localMatch: Person? {
        let text = query.trimmed
        guard text.count >= 2, let person = localPerson,
              person.userId.localizedCaseInsensitiveContains(text) || person.displayName?.localizedCaseInsensitiveContains(text) == true
        else { return nil }
        return person
    }

    var body: some View {
        Section {
            TextField(label, text: $query, prompt: .quiet(t("Name or @user:server")))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .focused($typing)
                .focusedAtOnce($typing, atOnce)
                .accessibilityLabel(label)
                .accessibilityIdentifier("people")
            // What came of the search: still asked, nobody, or a failure (whose words say to
            // try again: typing again asks again).
            if let status, searching || failed || localMatch == nil {
                if failed {
                    ErrorText(status, id: "people-problem")
                } else if searching {
                    LoadingInline(words: status).frame(minHeight: Touch.least).stateRow()
                } else {
                    EmptyState(text: status).stateRow()
                }
            }
            // (Rows of the form's card: their pictures where the field's words begin.)
            let found = localMatch.map { person in [person] + people.filter { $0.userId != person.userId } } ?? people
            ForEach(found.filter { !exclude.contains($0.userId) }, id: \.userId) { person in
                PersonRow(session: session, person: person, highlight: .card) {
                    pick(person)
                    query = ""
                }
                .accessibilityIdentifier("pick \(person.displayName ?? localpart(person.userId))")
            }
        } header: {
            // (What the field is for, over its card, as a form's other headers are.)
            SectionHeader(label, tone: .primary, inCards: true)
        }
        // Asked a moment after the last key; typing on drops the question that was on its way.
        .task(id: query) { await search() }
    }

    private func search() async {
        let text = query.trimmed
        people = []
        failed = false
        searching = false
        guard text.count >= 2 else {
            status = nil
            return
        }
        status = t("Searching…")
        searching = true
        try? await Task.sleep(for: .milliseconds(250))
        guard !Task.isCancelled else { return }
        let exact = text.wholeMatch(of: fullId) != nil
        defer { if !Task.isCancelled { searching = false } }
        do {
            let found: [Person] = if exact {
                [try await session.client.findPerson(userId: text)].compactMap { $0 }
            } else {
                try await session.client.searchPeople(query: text.hasPrefix("@") ? String(text.dropFirst()) : text, limit: 8)
            }
            guard !Task.isCancelled else { return }
            people = found
            status = !found.isEmpty ? nil
                : exact ? t("Nobody has that address.")
                : t("Nobody found. Try their full address, like @name:server.")
        } catch {
            guard !Task.isCancelled else { return }
            failed = true
            status = t("The search failed. Try again.")
        }
    }
}

/// What is filled in for a new room (`NewRoom`), kept by the sheet. A public room's address
/// is the part before the colon, made from the name until the user writes one of their own
/// (as Element X proposes one). As on Android (ui/NewChat.kt).
@Observable @MainActor
final class RoomForm {
    var name = ""
    var encrypted = true
    /// Those who are invited as the room is made; more can be invited later.
    var invited: [Person] = []
    /// The space it goes into: the one chosen above the list, to begin with (once: `begun`).
    var space: String?
    var begun = false
    var publicRoom = false
    /// The address the user wrote; until then, the one proposed from the name.
    var ownAddress: String?
    /// What the server said of the address, until it is changed.
    var addressProblem: String?

    /// The address the room is to have: the part before the colon.
    var address: String { ownAddress ?? roomAddressProposal(name: name) }
}

/// A new room: its name, the space it goes into (if any), whether it is public, and then
/// its address (the server's part said after it, not typed), whether it is encrypted, and
/// who is invited as it is made.
private struct NewRoom: View {
    let session: Session
    @Bindable var form: RoomForm
    let create: () -> Void
    /// The spaces it can be put in: those the user is in and may add to, asked once.
    @State private var offered: [RoomSummary] = []
    @FocusState private var naming: Bool
    @Environment(\.accessibilityReduceMotion) private var reduced

    /// The user's own server, the part of the address after the colon.
    private var server: String {
        session.userId.firstIndex(of: ":").map { String(session.userId[session.userId.index(after: $0)...]) } ?? ""
    }

    var body: some View {
        Section {
            TextField(t("Room name"), text: $form.name, prompt: .quiet(t("For example: Weekend plans")))
                .focused($naming)
                .accessibilityLabel(t("Room name"))
                .accessibilityIdentifier("room-name")
                // Made from the sheet's bar, at its end (Buttons.swift). (On the one row that
                // is always there: on a view of several sections it would be on each.)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        SheetAnswer(title: t("Create room"), id: "create-room", action: create)
                    }
                }
        } header: {
            SettingsHeader(t("Room name"), id: "room-name-head")
        }
        if !offered.isEmpty {
            Section {
                Picker(t("In space"), selection: $form.space) {
                    Text(t("None")).tag(String?.none)
                    ForEach(offered) { one in
                        Text(one.name.isEmpty ? t("Unnamed space") : one.name).tag(String?.some(one.id))
                    }
                }
                .accessibilityIdentifier("in-space")
            } footer: {
                if form.space != nil {
                    Text(t("Members of the space can join it without being invited.")).formNote()
                }
            }
        }
        Section {
            // A setting: what it means under it, the whole row its switch.
            ListRow(t("Public room"), supporting: t("Anyone can find it in the server's room directory and join without being invited."),
                    trailing: .toggle(form.publicRoom, change: { on in
                        withAnimation(reduced ? nil : Motion.standard()) { form.publicRoom = on }
                    }), highlight: .card, wrap: true)
                .accessibilityIdentifier("public-room")
        }
        // Its address, while it is public: what is typed made into one as it is typed.
        if form.publicRoom {
            Section {
                HStack(spacing: 0) {
                    Text(verbatim: "#").foregroundStyle(Theme.onSurfaceVariant)
                    Field(t("Address"), text: Binding(get: { form.address }, set: { typed in
                              form.ownAddress = typed
                              form.addressProblem = nil
                          }),
                          id: "room-address", supporting: t("Others can join by this address. It can be left empty."),
                          error: form.addressProblem, errorId: "room-address-problem",
                          keyboard: .URL, asTyped: true, row: true)
                    // (Measured before the field, which would take the whole row: cut short in
                    // its middle only where a server's name leaves the field no room.)
                    Text(verbatim: ":\(server)")
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .layoutPriority(1)
                        .accessibilityIdentifier("room-address-server")
                }
                // Made an address as it is typed: capitals small, white space a `-`, what may
                // not be in one left out. (Put right once it is in the field, as `Field` keeps
                // a code to its digits: a value put right in the binding itself, the same as
                // before, left the field showing what was typed.)
                .onChange(of: form.ownAddress) { _, typed in
                    guard let typed else { return }
                    let made = roomAddressPart(typed: typed)
                    if made != typed { form.ownAddress = made }
                }
            } header: {
                SettingsHeader(t("Address"), id: "room-address-head")
            } footer: {
                // (What was wrong with it in the place of what it is for.)
                if let problem = form.addressProblem {
                    ErrorText(problem, kind: .field, id: "room-address-problem")
                } else {
                    Text(t("Others can join by this address. It can be left empty.")).formNote()
                }
            }
        }
        Section {
            // A setting: what it means under it, the whole row its switch.
            ListRow(t("End-to-end encrypted"), supporting: t("Cannot be turned off later. Only the people in the room can read what is said."),
                    trailing: .toggle(form.encrypted, change: { form.encrypted = $0 }), highlight: .card, wrap: true)
                .accessibilityIdentifier("encrypted")
        }
        Inviting(session: session, invited: $form.invited)
            .onAppear { naming = true }
        .task {
            let addable = Set(await session.client.spacesToAddTo())
            offered = session.rooms.filter { $0.isSpace && $0.membership == .joined && addable.contains($0.id) }
            if !form.begun {
                form.begun = true
                if let chosen = session.listState.shownSpace, offered.contains(where: { $0.id == chosen }) { form.space = chosen }
            }
        }
    }
}

/// Those who are invited as a room or a space is made: each with a way out, and a field
/// for one more.
private struct Inviting: View {
    let session: Session
    @Binding var invited: [Person]

    var body: some View {
        if !invited.isEmpty {
            Section {
                ForEach(invited, id: \.userId) { person in
                    let way = Button {
                        invited.removeAll { $0.userId == person.userId }
                    } label: {
                        Image(systemName: "xmark.circle.fill").foregroundStyle(Theme.onSurfaceVariant).touchArea()
                    }
                    .buttonStyle(.pressed)
                    .accessibilityLabel(t("Do not invite {name}", ["name": person.displayName ?? person.userId]))
                    PersonRow(session: session, person: person, trailing: .control(AnyView(way)), highlight: .card)
                        .accessibilityIdentifier("invited \(person.displayName ?? localpart(person.userId))")
                }
            }
        }
        PeoplePicker(session: session,
                     label: invited.isEmpty ? t("Invite someone (optional)") : t("Invite someone else"),
                     exclude: Set(invited.map(\.userId)).union([session.userId])) { invited.append($0) }
    }
}

/// A space: its name, and who is invited to it.
private struct NewSpace: View {
    let session: Session
    let create: (String, [String]) -> Void
    @State private var name = ""
    @State private var invited: [Person] = []
    @FocusState private var naming: Bool

    var body: some View {
        Section {
            TextField(t("Space name"), text: $name, prompt: .quiet(t("For example: Pottery club")))
                .focused($naming)
                .accessibilityLabel(t("Space name"))
                .accessibilityIdentifier("space-name")
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        SheetAnswer(title: t("Create space"), id: "create-space", enabled: !name.trimmed.isEmpty) {
                            create(name.trimmed, invited.map(\.userId))
                        }
                    }
                }
        } header: {
            SettingsHeader(t("Space name"), id: "space-name-head")
        } footer: {
            Text(t("A space groups rooms. Only those you invite can join it; the rooms you make in it, its members can join."))
                .formNote()
        }
        Inviting(session: session, invited: $invited)
            .onAppear { naming = true }
    }
}

/// What a room that is looked at before it is joined says of who may join it.
private func accessOf(_ access: Access) -> String? {
    switch access {
    case .open: t("Anyone can join.")
    case .invited: t("Only those invited can join.")
    case .asking: t("Only those who ask and are let in can join.")
    case .spaceMembers: t("Members of its space can join.")
    case .unknown: nil
    }
}

func peopleCount(_ members: UInt64) -> String {
    members == 1 ? t("1 person") : t("{n} people", ["n": members])
}

/// What the server told of a room that is not joined yet: its picture, name, address and topic,
/// and who is and may be in it.
struct RoomSeen: View {
    let session: Session
    let room: RoomPreview
    /// What it was looked for by, for one without a name.
    var address: String?

    var body: some View {
        let name = room.name ?? room.alias ?? address ?? room.id
        VStack(spacing: Space.xs) {
            Avatar(session: session, id: room.id, name: name, mxc: room.avatarUrl, size: 72)
            Text(name).font(.titleMedium).multilineTextAlignment(.center)
            if let alias = room.alias, alias != name {
                Text(alias).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant)
            }
            if let topic = room.topic {
                Text(topic).multilineTextAlignment(.center).lineLimit(4)
            }
            Text([room.isSpace ? t("A space") : nil, peopleCount(room.members), accessOf(room.access)]
                .compactMap { $0 }.joined(separator: " · "))
                .font(.bodySmall)
                .foregroundStyle(Theme.onSurfaceVariant)
                .multilineTextAlignment(.center)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("room-preview")
    }
}

/// A room looked at before it is joined: its picture, name, address and topic, how many are
/// in it, and who may join. Asked a moment after `address` stops changing; where nothing can be
/// told, or not soon enough (the core waits 20 seconds), that is said in its place: the room can
/// be joined all the same. (Also asked before a room that a link leads to is joined:
/// MatrixLinks.swift.)
struct RoomPreviewCard: View {
    let session: Session
    let address: String
    /// Told what the server said of the room (nil while it is asked, or where it could not say).
    let seen: (RoomPreview?) -> Void
    @State private var room: RoomPreview?
    @State private var asked = false

    var body: some View {
        // (One view that stays, whatever it holds: the asking below belongs to it, and would
        // begin again with every view that took another's place.)
        VStack {
            if !asked {
                LoadingInline(words: t("Looking the room up…"))
            } else if let room {
                RoomSeen(session: session, room: room, address: address)
            } else {
                Text(t("Details of this room aren't available. You can still try to join it."))
                    .font(.bodySmall)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .multilineTextAlignment(.center)
                    .accessibilityIdentifier("room-not-told")
            }
        }
        .frame(maxWidth: .infinity)
        .task(id: address) {
            asked = false
            room = nil
            seen(nil)
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            let found = try? await session.client.roomPreview(address: address)
            guard !Task.isCancelled else { return }
            room = found
            asked = true
            seen(found)
        }
    }
}

/// A room's address, such as `#pottery:example.org`, or its ID. (An alias has its server
/// after a colon; a room ID may not: room version 12 has `!` and a hash.)
private let roomAddress = /#\S+:\S+|![^\s:]+:\S+|![^\s:]{8,}/

/// Rooms that are there to be joined: those the homeserver lists as public, narrowed down by
/// what is typed, and any room by its address.
private struct JoinRoom: View {
    let session: Session
    let join: (String) -> Void
    /// For a room that only lets in those who ask: asks, with why if given.
    let ask: (String, String?) -> Void
    let open: (String) -> Void
    @State private var sought = ""
    @State private var server = ""
    @State private var problem: String?
    /// The public rooms found; nil while they are asked for.
    @State private var rooms: [PublicRoom]?
    /// Whether the room at the address lets in only those who ask; and why the user asks.
    @State private var asking = false
    @State private var reason = ""
    @FocusState private var seeking: Bool

    private var typed: String { sought.trimmed }
    private var address: String? { typed.wholeMatch(of: roomAddress) != nil ? typed : nil }

    var body: some View {
        Section {
            TextField(t("Room name or address"), text: $sought, prompt: .quiet(t("pottery, or #pottery:example.org")))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .focused($seeking)
                .focusedAtOnce($seeking)
                .accessibilityLabel(t("Room name or address"))
                .accessibilityIdentifier("join-sought")
                // The public rooms, asked a moment after the typing stops; an older question is
                // given up for the newer. (On the field, which stays: on the section of the
                // rooms, each of its rows asked again as it came, the rooms that came among
                // them, and so on without end, the list never standing.)
                .task(id: [typed, server.trimmed]) { if address == nil { await look() } }
            TextField(t("On another server (optional)"), text: $server, prompt: .quiet(verbatim: "example.org"))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.URL)
                .accessibilityLabel(t("On another server (optional)"))
        } header: {
            SectionHeader(t("Room name or address"), tone: .primary, inCards: true)
        } footer: {
            Text(t("On another server (optional)")).formNote()
        }
        if let address {
            Section {
                RoomPreviewCard(session: session, address: address) { asking = $0?.access == .asking }
                if asking {
                    TextField(t("Why you ask (optional)"), text: $reason, prompt: .quiet(t("Why you ask (optional)")))
                        .accessibilityLabel(t("Why you ask (optional)"))
                        .accessibilityIdentifier("knock-reason")
                    Button(t("Ask to join")) { ask(address, reason.trimmed.isEmpty ? nil : reason.trimmed) }
                        .accessibilityIdentifier("ask-to-join")
                } else {
                    Button(t("Join {address}", ["address": address])) { join(address) }
                        .accessibilityIdentifier("join-address")
                }
            }
        } else {
            Section {
                // (The server could not be asked: the way to ask it again.)
                if let problem { ErrorText(problem, id: "public-problem") { Task { await look() } } }
                if let rooms {
                    if rooms.isEmpty && problem == nil {
                        EmptyState(text: typed.isEmpty ? t("This server lists no public rooms.") : t("No public room by that name."))
                            .stateRow()
                    }
                    ForEach(rooms, id: \.id) { room in listed(room) }
                } else {
                    // While they come: rows of three lines, as the rooms' are.
                    LoadingRows(shape: .threeLine, words: t("Looking for public rooms…")).stateRow()
                }
            }
        }
    }

    /// A room the server lists: a row of the form's card (its picture where the fields' words
    /// begin), how many are in it and its address under its name, and its topic a third line,
    /// cut short on its own; at its end a filled "Join", or "Open" where the user is in it. As
    /// on Android and the web.
    private func listed(_ room: PublicRoom) -> some View {
        let name = room.name ?? room.alias ?? room.id
        let topic = room.topic.flatMap { $0.trimmed.isEmpty ? nil : $0 }
        return ListRow(name, supporting: peopleCount(room.members) + (room.alias.map { " · \($0)" } ?? ""), thirdLine: topic,
                       leading: .picture(session, id: room.id, name: name, mxc: room.avatarUrl),
                       trailing: .control(way(into: room)), density: .twoLine, highlight: .card)
            .accessibilityIdentifier("public \(name)")
    }

    private func way(into room: PublicRoom) -> AnyView {
        if room.joined {
            AnyView(Button(t("Open")) { open(room.id) }.buttonStyle(.borderless))
        } else {
            AnyView(Button(t("Join")) { join(room.alias ?? room.id) }.buttonStyle(.filledPrimary))
        }
    }

    private func look() async {
        problem = nil
        rooms = nil
        try? await Task.sleep(for: .milliseconds(300))
        guard !Task.isCancelled else { return }
        do {
            let found = try await session.client.publicRooms(
                sought: typed.isEmpty ? nil : typed, server: server.trimmed.isEmpty ? nil : server.trimmed)
            guard !Task.isCancelled else { return }
            rooms = found
        } catch {
            guard !Task.isCancelled else { return }
            problem = said(error)
            rooms = []
        }
    }
}
