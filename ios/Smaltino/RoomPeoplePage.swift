import SwiftUI

/// Someone looked at closely, by their Matrix ID: what a page or a sheet about them is
/// shown for; and what it asks or begins at once, when their menu in a conversation opened
/// it (PersonMenu.swift). (In the item, not in a state beside it: a sheet's content made
/// together with a change of another state saw that state as it was before.)
struct Looked: Identifiable, Hashable {
    let id: String
    var ask: PersonAsk?
}

/// The people of a room, on a page behind its info: in groups by what each may do here
/// (those who run it first, those invited after the rest, those banned last), found by name;
/// a touch shows someone. As on Android (ui/RoomDetails.kt, its page "people").
struct RoomPeoplePage: View {
    let session: Session
    let roomId: String
    /// The room's details, kept up to date by the info this page is behind.
    let info: RoomInfo
    /// Shows someone on a page behind this one as a value of the stack's path, where this
    /// page is one (`InfoPageView`); without it, the page presents theirs itself.
    var show: ((InfoPage) -> Void)?
    /// Whether they are the people of a space (SpaceInfo.swift), in words that do not speak of a room.
    var inSpace = false

    /// The name sought among the people.
    @State private var sought = ""
    @State private var looking: Looked?

    private func fits(_ name: String?, _ userId: String) -> Bool {
        let words = sought.trimmed
        return words.isEmpty || [name, localpart(userId)].compactMap { $0 }
            .contains { $0.localizedCaseInsensitiveContains(words) }
    }

    var body: some View {
        let members = info.details?.members ?? []
        let fitting = members.filter { fits($0.displayName, $0.userId) }
        let joined = fitting.filter { $0.membership == .joined }
        let groups: [(String, [Member])] = [
            (t("Admins"), joined.filter { $0.role == .creator || $0.role == .admin }),
            (t("Moderators"), joined.filter { $0.role == .moderator }),
            (t("Members"), joined.filter { $0.role == .member }),
            (t("Invited"), fitting.filter { $0.membership != .joined }),
        ]
        let banned = (info.details?.banned ?? []).filter { fits($0.displayName, $0.userId) }
        // A list of its own, flat, as the room list is (and as Android and the web have it):
        // its people are rows as they are everywhere in the app, under their groups' headers.
        List {
            Group {
                Section {
                    // (A field to search in that is not a row: its own capsule, over the rows.)
                    SearchField(inSpace ? t("Find someone") : t("Find someone in this room"), text: $sought, id: "people-search")
                        .padding(.vertical, Space.s)
                        .listRowInsets(EdgeInsets(top: 0, leading: Space.l, bottom: 0, trailing: Space.l))
                        .listRowSeparator(.hidden)
                    // Before the room's details: rows in the shape of its people's, as many as the
                    // room counts (it is known before the list), at most a screen's.
                    if info.details == nil {
                        LoadingRows(shape: .twoLine, count: waiting, words: t("Loading people…")).stateRow()
                    }
                    if !sought.trimmed.isEmpty && fitting.isEmpty && banned.isEmpty {
                        EmptyState(text: t("Nobody here by that name.")).stateRow()
                    }
                }
                ForEach(groups.filter { !$0.1.isEmpty }, id: \.0) { group, inIt in
                    Section {
                        ForEach(inIt, id: \.userId) { member in
                            row(Person(userId: member.userId, displayName: member.displayName, avatarUrl: member.avatarUrl),
                                trailing: memberTrailing(member), id: "member")
                        }
                    } header: {
                        SectionHeader(group, count: inIt.count)
                    }
                }
                // Those who may not come back: why, and a touch leads to the way to let them.
                if !banned.isEmpty {
                    Section {
                        ForEach(banned, id: \.userId) { person in
                            row(Person(userId: person.userId, displayName: person.displayName, avatarUrl: person.avatarUrl),
                                trailing: .chevron(aside: person.reason), id: "banned")
                        }
                    } header: {
                        SectionHeader(t("Banned ({size})", ["size": banned.count]))
                    }
                }
                // The people known so far, while the rest are fetched from the server: said at
                // the list's end, where they will come.
                if info.details?.membersComplete == false {
                    LoadingInline(words: t("Fetching the full list…"))
                        .frame(minHeight: Touch.least)
                        .stateRow()
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        .surfaces()
        // (People come, go and change groups as rows do, also as a name narrows them down:
        // `listMotion`.)
        .listMotion(groups.filter { !$0.1.isEmpty }.flatMap { [$0.0] + $0.1.map(\.userId) }
                    + (banned.isEmpty ? [] : ["banned"] + banned.map(\.userId)))
        .navigationTitle(t("People"))
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(item: $looking) { looked in
            PersonPage(session: session, roomId: roomId, userId: looked.id, info: info) { looking = nil }
        }
    }

    private func memberTrailing(_ member: Member) -> Trailing {
        .memberRole(marks(member))
    }

    /// A touch on the row shows the person on a page behind this one.
    private func row(_ person: Person, trailing: Trailing, id: String) -> some View {
        PersonRow(session: session, person: person, trailing: trailing) {
            if let show { show(.person(person.userId)) } else { looking = Looked(id: person.userId) }
        }
        .accessibilityIdentifier("\(id) \(person.displayName ?? localpart(person.userId))")
    }

    /// How many placeholder rows stand for the people while they come: as many as the room
    /// counts, one at least and at most a screen's.
    private var waiting: Int {
        let counted = Int(session.rooms.first { $0.id == roomId }?.memberCount ?? 1)
        return min(max(counted, 1), 8)
    }
}
