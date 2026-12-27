import SwiftUI

// The lists users make of their own conversations ("Work", "Family"), as on the web
// (OwnLists.tsx) and Android (ui/OwnLists.kt): a chip for each after the filters above the
// list, which then holds that list's conversations, whatever space is chosen; the filters
// narrow it down as they do everything. Made and changed in a sheet with its name and the
// conversations to tick; from a conversation's menu ("Lists…") it is put in them or taken out.
// Nobody else sees them, and the account's other devices have the same (own_lists.rs).

/// How long a name may be, as the core has it.
private let longestName = 60

/// The sheet that is open about the user's own lists.
enum ListAsked: Identifiable {
    case new
    case edit(OwnList)
    /// Which of them a conversation is in.
    case holding(RoomSummary)

    var id: String {
        switch self {
        case .new: "new"
        case .edit(let list): "edit \(list.name)"
        case .holding(let room): "holding \(room.id)"
        }
    }
}

/// The user's own lists, and which of them is shown in place of all conversations, if one is.
@Observable @MainActor
final class OwnLists {
    /// In the user's order; nil until they are known.
    private(set) var lists: [OwnList]?
    /// What was chosen: its name, and the one before for as long as the core has yet to tell
    /// of the new one.
    private var names: [String] = []
    private var choice = 0
    /// Whether the chosen one was there: one that was just made is not yet, and stays chosen.
    @ObservationIgnored private var seen = false

    var asked: ListAsked?
    /// The one that is asked once more whether to delete it.
    var deleting: OwnList?

    /// The one that is shown.
    var shown: OwnList? {
        names.lazy.compactMap { name in self.lists?.first { $0.name == name } }.first
    }

    /// This choice, whatever the list is called and holds meanwhile.
    var key: Int? { shown == nil ? nil : choice }

    /// Takes in the lists as they are now. A chosen one that is gone, or that another device
    /// renamed, is no longer.
    private func take(_ now: [OwnList]) {
        lists = now
        if shown != nil { seen = true } else if seen { choose(nil) }
    }

    func choose(_ name: String?) {
        names = name.map { [$0] } ?? []
        choice += 1
        seen = shown != nil
    }

    /// Before it is renamed: the core can tell of the new name before the renaming is said to be
    /// done (`renamed`).
    func renaming(_ from: String, _ to: String) {
        if names.first == from { names = [from, to.split(whereSeparator: \.isWhitespace).joined(separator: " ")] }
    }

    /// Has a list that was renamed here stay the one that is shown.
    func renamed(_ from: String, _ to: String) {
        if names.first == from { names = [to, from] }
    }

    /// Follows the account's lists until the task that awaits this is cancelled.
    func follow(_ client: Client) async {
        guard !Task.isCancelled else { return }
        let (changes, tell) = AsyncStream.makeStream(of: [OwnList].self)
        let subscription = await client.subscribeOwnLists(listener: OwnListsHeard { tell.yield($0) })
        defer {
            subscription.cancel()
            tell.finish()
        }
        for await now in changes {
            guard !Task.isCancelled else { break }
            take(now)
        }
    }
}

/// What can be done with a list: the items of its chip's menu and of its dots'. `reorder` is
/// called with the order it is moved to.
struct OwnListMenu: View {
    let own: OwnLists
    let list: OwnList
    let reorder: ([String]) -> Void

    var body: some View {
        let names = own.lists?.map(\.name) ?? []
        let at = names.firstIndex(of: list.name)
        Button { own.asked = .edit(list) } label: { Label(t("Edit list"), systemImage: "pencil") }
            .accessibilityIdentifier("own-list-edit")
        Button { move(names, at, -1) } label: { Label(t("Move left"), systemImage: "arrow.left") }
            .disabled((at ?? 0) == 0)
            .accessibilityIdentifier("own-list-left")
        Button { move(names, at, 1) } label: { Label(t("Move right"), systemImage: "arrow.right") }
            .disabled(at == nil || at == names.count - 1)
            .accessibilityIdentifier("own-list-right")
        Divider()
        Button(role: .destructive) { own.deleting = list } label: {
            Label { Text(t("Delete list")) } icon: { dangerDrawing("trash") }
        }
        .accessibilityIdentifier("own-list-delete")
    }

    private func move(_ names: [String], _ at: Int?, _ by: Int) {
        guard let at, names.indices.contains(at + by) else { return }
        var order = names
        order.swapAt(at, at + by)
        reorder(order)
    }
}

/// What is asked about the lists, over the list of rooms.
struct OwnListsAsked: ViewModifier {
    let session: Session
    let own: OwnLists
    /// Deletes a list (what goes wrong is said over the list of rooms).
    let delete: (OwnList) -> Void

    func body(content: Content) -> some View {
        content
            .sheet(item: Bindable(own).asked) { asked in
                switch asked {
                case .new:
                    EditList(session: session) { own.choose($0) }
                case .edit(let list):
                    EditList(session: session, list: list, renaming: own.renaming, renamed: own.renamed)
                case .holding(let room):
                    RoomLists(session: session, room: room, own: own)
                }
            }
            .alert(t("Delete the list {name}?", ["name": own.deleting?.name ?? ""]),
                   isPresented: Binding(get: { own.deleting != nil }, set: { if !$0 { own.deleting = nil } }), presenting: own.deleting) { list in
                Button(t("Delete"), role: .destructive) { delete(list) }
                Button(t("Cancel"), role: .cancel) {}
            } message: { _ in
                Text(t("Its conversations stay as they are."))
            }
            // (Parental control: the lists stay as they are while it holds.)
            .onChange(of: ParentalControl.shared.locked) { _, locked in
                if locked {
                    own.asked = nil
                    own.deleting = nil
                }
            }
    }
}

private func nameOf(_ room: RoomSummary) -> String { room.name.isEmpty ? t("Unnamed room") : room.name }

/// Whether a conversation can stand in a list.
private func listable(_ room: RoomSummary) -> Bool {
    room.membership == .joined && !room.isSpace && room.replacedBy == nil
}

/// A list's name and what is in it, in a sheet: for one that is there, or a new one (`begun`:
/// the conversations it begins with). Those in it come first, then all others; each stays where
/// it is while it is ticked or not. Only what was ticked or not here is changed: what the list
/// holds that has not been shown stays. `done` is given its name, as it is kept.
private struct EditList: View {
    let session: Session
    let list: OwnList?
    /// What it held as this opened: the order of the rows goes by that.
    let held: [String]
    let renaming: (String, String) -> Void
    let renamed: (String, String) -> Void
    let done: (String) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var name: String
    /// What it is called at the server, once it is there: trying again after a part of it
    /// failed goes on from that.
    @State private var kept: String?
    @State private var sought = ""
    /// The ticks that differ from what it held.
    @State private var changed: [String: Bool] = [:]
    @State private var busy = false
    @State private var problem: String?
    @State private var inside = FollowedRooms()
    @State private var all = FollowedRooms()
    @FocusState private var naming: Bool

    init(session: Session, list: OwnList? = nil, begun: [String] = [], renaming: @escaping (String, String) -> Void = { _, _ in },
         renamed: @escaping (String, String) -> Void = { _, _ in },
         done: @escaping (String) -> Void = { _ in }) {
        self.session = session
        self.list = list
        held = list?.roomIds ?? begun
        self.renaming = renaming
        self.renamed = renamed
        self.done = done
        _name = State(initialValue: list?.name ?? "")
        _kept = State(initialValue: list?.name)
    }

    private func ticked(_ id: String) -> Bool { changed[id] ?? held.contains(id) }

    private func tick(_ id: String) {
        let on = !ticked(id)
        changed[id] = on == held.contains(id) ? nil : on
    }

    var body: some View {
        let first = (inside.list?.rooms ?? []).filter(listable)
        let others = (all.list?.rooms ?? []).filter { listable($0) && !held.contains($0.id) }
        NavigationStack {
            List {
                Group {
                    Field(t("Name of the list"), text: $name, id: "own-list-name",
                          supporting: t("Only you see your lists, on all your devices."), limit: longestName, focus: $naming)
                        .focusedAtOnce($naming, list == nil)
                        .stateInset()
                        .listRowSeparator(.hidden)
                    if let problem { ErrorText(problem, id: "own-list-problem").stateInset().listRowSeparator(.hidden) }
                    SearchField(t("Search conversations"), text: $sought, id: "own-list-search", size: .compact)
                        .stateInset()
                        .listRowSeparator(.hidden)
                    if all.list == nil || (!held.isEmpty && inside.list == nil) {
                        LoadingRows(shape: .twoLine, words: t("Loading your conversations…")).stateRow()
                    } else {
                        if first.isEmpty {
                            rows(others)
                        } else {
                            Section { rows(first) } header: { SectionHeader(t("In this list")) }
                            if !others.isEmpty {
                                Section { rows(others) } header: { SectionHeader(t("Other conversations")) }
                            }
                        }
                        if all.list?.hasMore == true {
                            ProgressView()
                                .frame(maxWidth: .infinity, minHeight: Touch.least)
                                .listRowSeparator(.hidden)
                                .task { all.showMore() }
                                .id(all.list?.rooms.count)
                        } else if first.isEmpty && others.isEmpty {
                            EmptyState(text: sought.trimmed.isEmpty ? t("No conversations yet.") : t("No conversation has that name."), id: "own-list-none")
                                .stateRow()
                        }
                    }
                }
                .flat()
            }
            .listStyle(.plain)
            .listOfRows()
            .surfaces()
            .disabled(busy)
            .navigationTitle(list == nil ? t("New list") : t("Edit list"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }.disabled(busy).onGlass().accessibilityIdentifier("cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    SheetAnswer(title: list == nil ? t("Make list") : t("Save"), id: "own-list-save", enabled: !busy && !name.trimmed.isEmpty, action: save)
                }
            }
        }
        .interactiveDismissDisabled(busy)
        .task {
            all.follow(session.client)
            if !held.isEmpty { inside.follow(session.client, ids: held) }
        }
        .onChange(of: sought) {
            all.find(sought.trimmed)
            inside.find(sought.trimmed)
        }
        .onChange(of: inside.list) { if inside.list?.hasMore == true { inside.showMore() } }
    }

    /// Conversations to tick: each with its picture and its name.
    private func rows(_ rooms: [RoomSummary]) -> some View {
        ForEach(rooms) { room in
            let name = nameOf(room)
            ListRow(name, leading: .picture(session, id: room.pictureId, name: name, mxc: room.avatarUrl),
                    trailing: .check(ticked(room.id)), density: .compact) { tick(room.id) }
                .accessibilityIdentifier("own-list-room \(name)")
        }
    }

    private func save() {
        busy = true
        problem = nil
        let client = session.client
        if let was = kept, was != name { renaming(was, name) }
        Task {
            do {
                let called: String
                if let was = kept {
                    called = was == name ? was : try await client.renameOwnList(name: was, to: name)
                    if called != was { renamed(was, called) }
                } else {
                    called = try await client.makeOwnList(name: name)
                }
                kept = called
                // (A new one holds nothing yet of what it begins with.)
                let shown = list == nil ? held + changed.keys.filter { !held.contains($0) } : Array(changed.keys)
                let chosen = shown.filter(ticked)
                if !(list == nil ? chosen : shown).isEmpty {
                    try await client.chooseInOwnList(name: called, shown: shown, chosen: chosen)
                }
                done(called)
                dismiss()
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}

/// Which of the lists a conversation is in, from its menu, in a sheet: a tick for each, done at
/// once; and a new one that begins with it.
private struct RoomLists: View {
    let session: Session
    let room: RoomSummary
    let own: OwnLists

    @Environment(\.dismiss) private var dismiss
    /// What was ticked or not here, by the list's name, until the lists have it.
    @State private var wanted: [String: Bool] = [:]
    @State private var making = false
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            List {
                Group {
                    if let problem { ErrorText(problem, id: "room-lists-problem").stateInset().listRowSeparator(.hidden) }
                    if let lists = own.lists {
                        if lists.isEmpty {
                            EmptyState(text: t("Put conversations together in a list of your own, such as Work or Family. Only you see it, on all your devices."),
                                       id: "room-lists-none")
                                .stateRow()
                        }
                        ForEach(lists, id: \.name) { list in
                            let on = wanted[list.name] ?? list.roomIds.contains(room.id)
                            ListRow(list.name, supporting: list.roomIds.count == 1 ? t("1 conversation") : t("{n} conversations", ["n": list.roomIds.count]),
                                    leading: .check(on)) { put(list.name, !on) }
                                .accessibilityIdentifier("in-list \(list.name)")
                        }
                        ListRow(t("New list"), leading: .icon("plus")) { making = true }
                            .accessibilityIdentifier("room-lists-new")
                    } else {
                        LoadingRows(shape: .twoLine, words: t("Loading your lists…")).stateRow()
                    }
                }
                .flat()
            }
            .listStyle(.plain)
            .listOfRows()
            .surfaces()
            .navigationTitle(t("Lists with {name}", ["name": nameOf(room)]))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    SheetAnswer(title: t("Done"), id: "room-lists-done") { dismiss() }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .onChange(of: own.lists) { _, lists in
            wanted = wanted.filter { name, on in
                lists?.contains { $0.name == name && $0.roomIds.contains(room.id) != on } ?? false
            }
        }
        .sheet(isPresented: $making) { EditList(session: session, begun: [room.id]) }
    }

    private func put(_ name: String, _ on: Bool) {
        wanted[name] = on
        problem = nil
        let client = session.client
        Task {
            do {
                try await client.chooseInOwnList(name: name, shown: [room.id], chosen: on ? [room.id] : [])
            } catch {
                problem = said(error)
                wanted[name] = nil
            }
        }
    }
}
