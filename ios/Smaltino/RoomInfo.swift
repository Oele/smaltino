import PhotosUI
import SwiftUI

/// A room's details, kept up to date for as long as this is.
@Observable @MainActor
final class RoomInfo {
    private(set) var details: RoomDetails?
    @ObservationIgnored private var heard: Subscription?

    func open(_ session: Session, roomId: String) {
        guard heard == nil else { return }
        heard = try? session.client.subscribeRoomDetails(roomId: roomId, listener: RoomDetailsHeard { [weak self] details in
            onMain { self?.details = details }
        })
    }
}

/// What someone is in a room besides a member, in a word; nothing for most.
func marks(_ member: Member) -> String? {
    let all = [
        member.isOwn ? t("You") : nil,
        { switch member.role {
        case .creator: t("Creator")
        case .admin: t("Admin")
        case .moderator: t("Moderator")
        case .member: nil
        } }(),
        member.membership == .invited ? t("Invited") : nil,
        member.verified == true ? t("Verified") : nil,
    ].compactMap { $0 }
    return all.isEmpty ? nil : all.joined(separator: " · ")
}

/// Goes to another room, whatever is open: the conversation with someone, or the room an
/// upgrade made. (The list of rooms decides what is shown, and follows this as it follows a
/// notification that was touched.)
@MainActor func openRoom(_ roomId: String) {
    Push.shared.opened = roomId
}

/// One of a few choices in a form: a row (`ListRow`) with its choice where the drawings of
/// rows stand, which the whole row chooses, and its words, all of them; as a room's
/// notifications have their choices, and as on Android. Out of reach (`.disabled`), faded.
struct ChoiceRow: View {
    let label: String
    let chosen: Bool
    let id: String
    let choose: () -> Void

    var body: some View {
        ListRow(label, leading: .radio(chosen), density: .oneLine, highlight: .card, wrap: true, action: choose)
            .accessibilityIdentifier(id)
    }
}

/// How much is heard of a room, in the order it is offered (in its info, and in its menu in
/// the list: RoomList.swift), with the name the tests know each by.
let hearingChoices: [(how: Notifying, name: String)] = [(.all, "all"), (.mentions, "mentions"), (.mute, "mute")]

extension Notifying {
    /// How much is heard, in the words of its choice.
    var words: String {
        switch self {
        case .all: t("All messages")
        case .mentions: t("Mentions only")
        case .mute: t("Mute")
        }
    }
}

/// The pages behind a room's info, each a row that leads to it.
enum InfoPage: Hashable, Identifiable {
    case people, files, polls, threads, settings, roles, developer
    /// Someone looked at closely: the other person of a conversation of two.
    case person(String)
    var id: Self { self }
}

/// What a page behind a room's info takes from it: the room's details as the info keeps them
/// up to date, and what the info has of its surroundings, handed on (a page pushed as a value
/// of the stack's path does not have them).
struct FromInfo: Hashable {
    let roomId: String
    let info: RoomInfo
    let stay: RoomStay?
    let showInConversation: ((String) -> Void)?

    static func == (one: FromInfo, other: FromInfo) -> Bool { one.info === other.info }
    func hash(into hasher: inout Hasher) { hasher.combine(ObjectIdentifier(info)) }
}

/// A page behind a room's info (`InfoPage`): `push` pushes another behind it as a value of the
/// stack's path, where it is one (`RoomPage.behindInfo`); `back` takes it away.
struct InfoPageView: View {
    let session: Session
    let page: InfoPage
    let from: FromInfo
    let push: ((InfoPage) -> Void)?
    let back: () -> Void

    var body: some View {
        Group {
            switch page {
            case .people: RoomPeoplePage(session: session, roomId: from.roomId, info: from.info, show: push)
            case .files: RoomFilesPage(session: session, roomId: from.roomId)
            case .polls: RoomPollsPage(session: session, roomId: from.roomId)
            case .threads: RoomThreadsPage(session: session, roomId: from.roomId)
            case .settings: RoomSettingsPage(session: session, roomId: from.roomId)
            case .roles: RoomSettingsPage(session: session, roomId: from.roomId, part: .roles)
            case .developer: RoomDeveloperTools(session: session, roomId: from.roomId)
            case .person(let userId): PersonPage(session: session, roomId: from.roomId, userId: userId, info: from.info) { back() }
            }
        }
        .environment(\.showInConversation, from.showInConversation)
        .environment(\.roomStay, from.stay)
    }
}

/// A room's info, from its name over its conversation (RoomTitle.swift): its picture, name and
/// topic, and what can be done here: change those, invite, copy a link to it, say how much to
/// hear of it, report it, leave; and behind it its people, the files sent into it, its threads
/// and how it is run, each a page that slides in from the side. Only what the core says the
/// user may do is offered; and the conversation exported. As on Android (ui/RoomDetails.kt):
/// each a row of one line with its drawing (`ListRow`), those that lead to a page with a
/// chevron, reporting and leaving in the error colour; in iOS's own cards, as a page of its
/// kind is (the design inventory's 6.4).
struct RoomInfoView: View {
    let session: Session
    let roomId: String
    /// Called when the room was left: nothing of it is to be shown any longer. And when it was
    /// marked as unread from here: the conversation is left for the list, as a mail app leaves
    /// a mail marked so, where it would be read again as it is looked at.
    let left: () -> Void
    /// A page behind the info to go on to at once: where the lock's popover led (RoomLock.swift).
    var start: InfoStart?
    /// How many messages the room keeps pinned, as the conversation's bar counts them.
    var pinned = 0
    /// Shows them over the conversation, as its bar does (PinnedPage.swift).
    var showPinned: (() -> Void)?
    /// Pushes a page behind the info as a value of the stack's path, where the info is one
    /// (`RoomPage.behindInfo`, RoomsView.swift); without it, the info presents them itself.
    var push: ((RoomPage) -> Void)?
    /// Whether that was gone to: once, not again when the info is back on screen.
    @State private var started = false
    /// The way from a file to its message in the conversation (RoomFilesPage.swift).
    @Environment(\.showInConversation) private var showInConversation
    /// The stay in the room the info is of, handed on to the pages behind it (Found.swift).
    @Environment(\.roomStay) private var stay
    /// Whether the account is suspended (Restricted.swift).
    private var suspended: Bool { session.account == .suspended }

    @State private var info = RoomInfo()
    @State private var inviting = false
    @State private var editing = false
    @State private var leaving = false
    @State private var reporting = false
    @State private var exporting = false
    /// Why the room is reported.
    @State private var why = ""
    /// A picture chosen from the library to be the room's.
    @State private var chosen: PhotosPickerItem?
    /// How the user keeps the room: how much they hear of it, once the core has said.
    @State private var tending: Tending?
    /// How often sync brought the account's rules for what is heard while the info was open,
    /// with no choice of its own on its way: how the room is kept is asked again each time.
    @State private var rules = 0
    /// Which question about that was asked last: only its answer is taken, and a choice made
    /// since makes every answer still on its way an old one.
    @State private var asked = 0
    /// How many choices made here are on their way to the server. Meanwhile what sync brings
    /// is not asked about: a choice can take the rules through a step between the two (mute,
    /// say, is taken away before mentions are put in), which would show for a moment.
    @State private var choosing = 0
    /// What went wrong, said above the rest (ErrorText's block).
    @State private var problem: String?
    /// What was done, said for a moment in the page's toast.
    @State private var told: String?
    @State private var tellings = 0
    /// The page behind the info that is open.
    @State private var page: InfoPage?
    /// Whether the room is among the favourites, as chosen here until the list says the same.
    @State private var favouriteNow: Bool?
    /// Those who ask to join, and whether their list is open (Knocking.swift).
    @State private var asking = JoinRequests()
    @State private var requestsOpen = false
    /// Whether a long topic is unfolded; and how high it is folded and whole, as last laid out
    /// folded (unfolded, these stay as they were: the way back keeps its place).
    @State private var topicUnfolded = false
    @State private var topicFolded: CGFloat = 0
    @State private var topicWhole: CGFloat = 0
    @Environment(\.dynamicTypeSize) private var typeSize

    private var client: Client { session.client }
    private var room: RoomSummary? { session.rooms.first { $0.id == roomId } }
    private var name: String {
        let given = info.details?.name ?? room?.name ?? ""
        return given.isEmpty ? t("Unnamed room") : given
    }
    /// A conversation of two is about the other person, as Element X has it: their Matrix ID
    /// under the name, where a room has its address, and a row to them.
    private var other: String? { room?.isDirect == true ? room?.directWith : nil }
    private var favourite: Bool { favouriteNow ?? room?.isFavourite ?? false }

    /// All that is on the page.
    private var list: some View {
        List {
            Section {
                WholePoints {
                    VStack(spacing: Space.s) {
                        OwnPicture(session: session, id: roomId, name: name, mxc: room?.avatarUrl ?? info.details?.avatarUrl, size: 88)
                        if info.details?.canSetPicture == true {
                            // (Words a line high, touched over `Touch.least`.)
                            PhotosPicker(selection: $chosen, matching: .images) {
                                Text(t("Change picture")).font(.labelLarge).touchArea()
                            }
                            .buttonStyle(.borderless)
                            .accessibilityIdentifier("change-picture")
                        }
                        Text(name).font(.titleLarge).multilineTextAlignment(.center)
                            .accessibilityIdentifier("room-name")
                        // The address the room goes by, under its name, as Element X has it (in a
                        // conversation of two, the other person's): to be selected and copied, as
                        // someone's Matrix ID under theirs (PersonPage.swift). A room without one
                        // has no line.
                        // A touch copies it, and says so.
                        if let address = other ?? info.details?.address {
                            Button {
                                UIPasteboard.general.string = address
                                tell(other != nil ? t("Matrix ID copied.") : t("Address copied."))
                            } label: {
                                Text(address).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant).multilineTextAlignment(.center)
                                    .touchArea()
                            }
                            .buttonStyle(.borderless)
                            .accessibilityHint(t("Copy"))
                            .accessibilityIdentifier("info-address")
                        }
                        if let topic = info.details?.topic, !topic.isEmpty {
                            foldedTopic(topic)
                        }
                        // What kind of room it is, as Element X's marks say it: encrypted or not,
                        // and whether anyone may join. Side by side; one under the other at the
                        // accessibility sizes of text (LargeText.swift). (Not by ViewThatFits:
                        // in this list's head, under WholePoints, it kept the page's layout
                        // going round, the app stuck as the info opened.)
                        let layout = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: Space.xs))
                            : AnyLayout(HStackLayout(spacing: Space.m))
                        layout { marks }
                    }
                    .frame(maxWidth: .infinity)
                }
                .listRowBackground(Color.clear)
            }
            if let problem {
                ErrorText(problem)
                    .accessibilityIdentifier("room-info-problem")
                    .id(Self.saidRow)
                    .raised()
            }
            Section {
                // (Suspended: what changes the room for others is not offered: Restricted.swift.)
                if (info.details?.canRename == true || info.details?.canChangeTopic == true) && !suspended {
                    row(t("Edit"), "pencil") { editing = true }
                        .accessibilityIdentifier("edit-room")
                }
                // (Not while parental control holds: Parental.swift. Nor the settings, exporting, reporting and leaving, below.)
                if info.details?.canInvite == true && !ParentalControl.shared.locked && !suspended {
                    row(t("Invite"), "person.badge.plus") { inviting = true }
                        .accessibilityIdentifier("invite")
                }
                row(t("Copy link"), "link", copyLink)
                    .accessibilityIdentifier("copy-link")
            }
            .raised()
            pages.raised()
            // How much is heard of the room: one of three, each a row with its choice where the
            // drawings are, marked once the core has said how it stands. As on Android, under a
            // header of the app's own, its words in line with the choices'.
            Section {
                ForEach(hearingChoices, id: \.name) { how, name in
                    ListRow(how.words, leading: .radio(tending?.notifying == how), density: .oneLine, highlight: .card) { hear(how) }
                        .accessibilityIdentifier("hear-\(name)")
                }
            } header: {
                SectionHeader(t("Notifications"), inCards: true)
                    .accessibilityIdentifier("notifications-head")
            }
            .raised()
            // Kept among the favourites, as in Element X: a switch, as in the room's menu in the
            // list an entry.
            Section {
                ListRow(t("Favourite"), leading: .icon("star"), trailing: .toggle(favourite, change: chooseFavourite),
                        density: .oneLine, highlight: .card)
                    .accessibilityIdentifier("favourite-room")
                // Marked as unread, to come back to; or read, where something waits in it: as the
                // room's menu in the list has it, in the same words.
                row(unread ? t("Mark as read") : t("Mark as unread"), unread ? "envelope.open" : "envelope.badge", markUnread)
                    .accessibilityIdentifier("mark-unread")
            }
            .raised()
            Section {
                row(t("Export conversation"), "square.and.arrow.down") { exporting = true }
                    .accessibilityIdentifier("export-room")
            }
            .raised()
            .unlessParental()
            Section {
                // To those who run the server; nobody in the room is told.
                row(t("Report room"), "exclamationmark.bubble", danger: true) {
                    why = ""
                    reporting = true
                }
                .accessibilityIdentifier("report-room")
                row(t("Leave room"), "rectangle.portrait.and.arrow.right", danger: true) { leaving = true }
                    .accessibilityIdentifier("leave-room")
            }
            .raised()
            .unlessParental()
            // What the room is to the server, for those who need it (a bug report, a bot): its
            // ID, which a touch copies, as Element's advanced settings have it.
            Section {
                ListRow(t("Room ID"), supporting: roomId, leading: .icon("number"), density: .twoLine, highlight: .card) {
                    UIPasteboard.general.string = roomId
                    tell(t("Room ID copied."))
                }
                .accessibilityHint(t("Copy"))
                .accessibilityIdentifier("room-id")
            } header: {
                SectionHeader(t("Advanced"), inCards: true)
                    .accessibilityIdentifier("advanced-head")
            }
            .raised()
        }
        // On pure black where black was chosen, as the rest of the app (Looks.swift).
        .surfaces()
    }

    /// The name of the line that says what went wrong, to go to it.
    private static let saidRow = "problem"

    /// How many lines of a long topic show until "Show more" is touched.
    private static let topicLines = 3

    /// The room's topic under its name: a long one folded to its first lines, with the way to
    /// the rest and back under it, as Element X has it. One that fits shows whole, with no way.
    /// Whether it is long is measured by laying it out whole beside the folded one, unseen (not
    /// by ViewThatFits, which kept this list's head laying itself out again: see the marks).
    @ViewBuilder private func foldedTopic(_ topic: String) -> some View {
        Text(topic).font(.bodyMedium).foregroundStyle(Theme.onSurfaceVariant).multilineTextAlignment(.center)
            .lineLimit(topicUnfolded ? nil : Self.topicLines)
            .background {
                if !topicUnfolded {
                    Text(topic).font(.bodyMedium).multilineTextAlignment(.center)
                        .fixedSize(horizontal: false, vertical: true)
                        .hidden()
                        .accessibilityHidden(true)
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { topicWhole = $0 }
                }
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { if !topicUnfolded { topicFolded = $0 } }
            .accessibilityIdentifier("room-topic")
        // (A point over: what is laid out whole may come out a fraction higher than the same lines folded.)
        if topicWhole > topicFolded + 1 {
            Button(topicUnfolded ? t("Show less") : t("Show more")) { topicUnfolded.toggle() }
                .buttonStyle(.borderless)
                .font(.labelLarge)
                .accessibilityIdentifier("topic-fold")
        }
    }

    /// Whether what is said here is end-to-end encrypted, and whether anyone may join.
    @ViewBuilder private var marks: some View {
        if room?.isEncrypted == true {
            mark(t("End-to-end encrypted"), "lock.fill", id: "mark-encrypted")
        } else if room != nil {
            mark(t("Not encrypted"), "lock.open", id: "mark-not-encrypted")
        }
        if room?.isPublic == true {
            mark(t("Public room"), "globe", id: "mark-public")
        }
    }

    /// One of them: its drawing close before its words (not a list's label, whose drawing has a
    /// column of its own), read as its words alone.
    private func mark(_ words: String, _ symbol: String, id: String) -> some View {
        HStack(spacing: Space.xs) {
            Image(systemName: symbol).accessibilityHidden(true)
            Text(words)
        }
        .font(.bodySmall)
        .foregroundStyle(Theme.onSurfaceVariant)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(id)
    }

    /// A row of what can be done here, or (with a chevron at its end) the way to a page.
    private func row(_ words: String, _ symbol: String, trailing: Trailing = .none, danger: Bool = false,
                     _ action: @escaping () -> Void) -> some View {
        ListRow(words, leading: .icon(symbol), trailing: trailing, density: .oneLine, highlight: .card, danger: danger, action: action)
    }

    var body: some View {
        // What went wrong is said near the top of the page: the page goes there, from
        // wherever on it the user was (reporting is a screen further down). What was done is
        // said for a moment in a toast over the page's foot, which moves nothing (Toast.swift).
        ScrollViewReader { reader in
            list.onChange(of: problem) { _, now in
                if now != nil { withAnimation { reader.scrollTo(Self.saidRow, anchor: .center) } }
            }
        }
        .toast(told, id: "said")
        .navigationTitle(t("Room info"))
        .navigationBarTitleDisplayMode(.inline)
        .task { info.open(session, roomId: roomId) }
        .task { asking.open(session, roomId: roomId) }
        .task {
            guard let start, !started else { return }
            started = true
            go(start == .people ? .people : .settings)
        }
        .task { await askTending() }
        // And again whenever sync brings the account's rules: a choice made on another device,
        // or one the core learnt of only after it had answered. As on the web.
        .task { await followHearing(client) { if choosing == 0 { rules += 1 } } }
        .task(id: rules) { if rules > 0 { await askAgain() } }
        .onChange(of: chosen) { takePicture() }
        // (What the list says once the server has it: the choice made here is that now.)
        .onChange(of: room?.isFavourite) { favouriteNow = nil }
        .sheet(isPresented: $inviting) { invitation }
        .sheet(isPresented: $editing) {
            if let details = info.details {
                EditRoom(details: details) { newName, newTopic in
                    attempt(nil) {
                        if let newName { try await client.setRoomName(roomId: roomId, name: newName) }
                        if let newTopic { try await client.setRoomTopic(roomId: roomId, topic: newTopic) }
                    }
                }
            }
        }
        .sheet(isPresented: $exporting) { ExportView(session: session, roomId: roomId, roomName: name) }
        .sheet(isPresented: $requestsOpen) { JoinRequestsList(session: session, roomId: roomId, asking: asking, keptWhenEmpty: true) }
        .navigationDestination(item: $page) { page in
            InfoPageView(session: session, page: page, from: from, push: nil) { self.page = nil }
        }
        .alert(t("Report this room?"), isPresented: $reporting) {
            TextField(t("Reason (optional)"), text: $why)
            Button(t("Report"), role: .destructive) {
                let reason = String(why.trimmed.prefix(300))
                attempt(t("Reported.")) { try await client.reportRoom(roomId: roomId, reason: reason) }
            }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("It is reported to those who run your server. Nobody in it is told."))
        }
        .alert(t("Leave {name}?", ["name": name]), isPresented: $leaving) {
            Button(t("Leave"), role: .destructive) { leave() }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            // (Not "a new invitation": a public room is joined again without one.)
            Text(t("You will stop receiving its messages."))
        }
    }

    /// Goes to a page behind the info: pushed over it where the info is a page of the stack's
    /// path (`push`), else presented by it.
    private func go(_ to: InfoPage) {
        if let push { push(.behindInfo(to, of: from)) } else { page = to }
    }

    /// What the pages behind the info take from it.
    private var from: FromInfo {
        FromInfo(roomId: roomId, info: info, stay: stay, showInConversation: showInConversation)
    }

    /// The ways to the pages behind the info: the room's people (how many are banned before
    /// the chevron, where any are), its files, its threads, and how it is run.
    private var pages: some View {
        let banned = info.details?.banned.count ?? 0
        return Section {
            // In a conversation of two, the other person first, as Element X's profile: who they
            // are, whether they are verified, and what can be done about them.
            if let other {
                let them = info.details?.members.first { $0.userId == other }
                row(t("About {name}", ["name": them?.displayName ?? localpart(other)]), "person",
                    trailing: .chevron(aside: them?.verified == true ? t("Verified") : nil)) { go(.person(other)) }
                    .accessibilityIdentifier("direct-person")
            }
            row(peopleWords, "person.2", trailing: .chevron(aside: banned > 0 ? t("{n} banned", ["n": banned]) : nil)) { go(.people) }
                .accessibilityIdentifier("people-row")
            // Who asks to join, where anyone may ask, for those who may let them in: how many at
            // the row's end, as Element X has it.
            if info.details?.joining == .asking && info.details?.canInvite == true && !ParentalControl.shared.locked && !suspended {
                let count = asking.requests.count
                row(t("Requests to join"), "person.badge.plus", trailing: .chevron(aside: count > 0 ? "\(count)" : nil)) { requestsOpen = true }
                    .accessibilityHint(t("Show who asks to join"))
                    .accessibilityIdentifier("join-requests-row")
            }
            // What the room keeps pinned, how many at the row's end, as in Element X: the list
            // the conversation's bar opens. Only where something is.
            if pinned > 0, let showPinned {
                row(t("Pinned messages"), "pin", trailing: .chevron(aside: "\(pinned)"), showPinned)
                    .accessibilityHint(t("Show the pinned messages"))
                    .accessibilityIdentifier("pinned-row")
            }
            // The polls asked here, ongoing and ended, as Element X lists them.
            row(t("Polls"), "chart.bar", trailing: .chevron()) { go(.polls) }
                .accessibilityHint(t("Show the polls"))
                .accessibilityIdentifier("polls-row")
            row(t("Files"), "folder", trailing: .chevron()) { go(.files) }
                .accessibilityIdentifier("files-row")
            row(t("Threads"), "bubble.left.and.bubble.right", trailing: .chevron()) { go(.threads) }
                .accessibilityIdentifier("threads-row")
            // How the room is run, for a room of more than two: on two pages, as Element X has them.
            if room?.isDirect != true && !ParentalControl.shared.locked {
                row(t("Security & privacy"), "lock", trailing: .chevron()) { go(.settings) }
                    .accessibilityHint(t("Show who may join and read"))
                    .accessibilityIdentifier("room-settings")
                row(t("Roles & permissions"), "shield", trailing: .chevron()) { go(.roles) }
                    .accessibilityHint(t("Show who may do what"))
                    .accessibilityIdentifier("room-roles")
            }
            // With developer mode on: what the room is made of, read-only (Sources.swift).
            if DeveloperMode.shared.on {
                row(t("Developer tools"), "chevron.left.forwardslash.chevron.right", trailing: .chevron()) { go(.developer) }
                    .accessibilityHint(t("Show the developer tools"))
                    .accessibilityIdentifier("developer-row")
            }
        }
    }

    private var peopleWords: String {
        guard let details = info.details else { return t("People") }
        return details.membersComplete ? t("People ({size})", ["size": details.members.count]) : t("People (loading…)")
    }

    /// Someone found, and invited at a touch; what came of it is said on the page under it.
    private var invitation: some View {
        NavigationStack {
            Form {
                PeoplePicker(session: session, label: t("Who do you want to invite?"),
                             exclude: Set((info.details?.members ?? []).map(\.userId)), atOnce: true) { person in
                    inviting = false
                    attempt(t("Invited {who}.", ["who": person.displayName ?? localpart(person.userId)])) {
                        try await client.invite(roomId: roomId, userId: person.userId)
                    }
                }
                .raised()
            }
            .surfaces()
            .navigationTitle(t("Invite to {name}", ["name": name]))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { inviting = false }.onGlass().accessibilityIdentifier("cancel")
                }
            }
        }
    }

    /// How the room is kept, asked until there is an answer (Android found one lost now and
    /// then on its way to the screen). How much is heard of it is told to the list as well,
    /// whose menu on the room ticks it.
    private func askTending() async {
        for _ in 0..<5 where tending == nil && !Task.isCancelled {
            let now = try? await client.tending(roomId: roomId)
            // (An answer to a question asked since, or a choice made meanwhile, goes before it.)
            if tending == nil { tending = now }
            if tending == nil { try? await Task.sleep(for: .milliseconds(1500)) }
        }
        if let tending { session.listState.heard[roomId] = tending.notifying }
    }

    /// How the room is kept, asked again as sync brought the account's rules; the room's menu
    /// in the list is told too. The same answer as before changes nothing.
    private func askAgain() async {
        asked += 1
        let question = asked
        guard let now = try? await client.tending(roomId: roomId), !Task.isCancelled,
              question == asked, choosing == 0 else { return }
        if tending != now { tending = now }
        if session.listState.heard[roomId] != now.notifying { session.listState.heard[roomId] = now.notifying }
    }

    /// Says how much to hear of the room, and shows how it stands after that: here, and in
    /// the room's menu in the list.
    private func hear(_ how: Notifying) {
        guard tending?.notifying != how else { return }
        asked += 1
        choosing += 1
        attempt(nil) {
            defer { choosing -= 1 }
            try await client.setNotifying(roomId: roomId, how: how)
            let now = try await client.tending(roomId: roomId)
            tending = now
            session.listState.heard[roomId] = now.notifying
        }
    }

    /// The picture chosen in the library becomes the room's, brought down to a size that
    /// suits one.
    private func takePicture() {
        guard let item = chosen else { return }
        chosen = nil
        Task {
            guard let data = try? await item.loadTransferable(type: Data.self), let picture = ownPicture(data) else {
                problem = t("That picture could not be read.")
                return
            }
            attempt(nil) { try await client.setRoomPicture(roomId: roomId, mime: "image/jpeg", bytes: picture) }
        }
    }

    /// Puts the room among the favourites or takes it out, shown at once; what could not be
    /// done is said, and the switch is as the list has it again.
    private func chooseFavourite(_ on: Bool) {
        favouriteNow = on
        problem = nil
        Task {
            do {
                try await client.setFavourite(roomId: roomId, favourite: on)
            } catch {
                favouriteNow = nil
                problem = said(error)
            }
        }
    }

    /// Whether something waits in the room, or the user marked it so: then it is marked read
    /// from here, else unread. As in the room's menu in the list (RoomList.swift).
    private var unread: Bool {
        guard let room else { return false }
        return room.markedUnread || room.unreadMessages > 0 || room.unreadNotifications > 0
    }

    /// Marks the room as read where something waits in it; else as unread, and then the
    /// conversation is left for the list, where it stays so.
    private func markUnread() {
        let marking = !unread
        problem = nil
        Task {
            do {
                try await client.markRoomUnread(roomId: roomId, unread: marking)
                if marking { left() }
            } catch {
                problem = said(error)
            }
        }
    }

    private func copyLink() {
        attempt(t("Link copied.")) {
            UIPasteboard.general.string = try await client.roomLink(roomId: roomId)
        }
    }

    private func leave() {
        Task {
            do {
                try await client.leaveRoom(roomId: roomId)
                // (What lay ready to be sent there is no longer kept: LaidReady.swift.)
                LaidReady.left(roomId, for: session.userId)
                left()
            } catch {
                problem = said(error)
            }
        }
    }

    /// Does `work`, and says `done` (if anything) when it went well, or what went wrong.
    private func attempt(_ done: String?, _ work: @escaping () async throws -> Void) {
        problem = nil
        Task {
            do {
                try await work()
                if let done { tell(done) }
            } catch {
                problem = said(error)
            }
        }
    }

    /// Says what was done, for four seconds (as the conversation's toast does).
    private func tell(_ words: String) {
        told = words
        tellings += 1
        let mine = tellings
        Task {
            try? await Task.sleep(for: .seconds(4))
            if tellings == mine { told = nil }
        }
    }
}

/// The room's name and topic, to change. What has not changed is not sent.
private struct EditRoom: View {
    let details: RoomDetails
    /// Called with the new name and the new topic, each only if it changed.
    let save: (String?, String?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var name: String
    @State private var topic: String
    @FocusState private var naming: Bool

    init(details: RoomDetails, save: @escaping (String?, String?) -> Void) {
        self.details = details
        self.save = save
        _name = State(initialValue: details.name ?? "")
        _topic = State(initialValue: details.topic ?? "")
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("Room name"), text: $name)
                        .disabled(!details.canRename)
                        .focused($naming)
                        .focusedAtOnce($naming, details.canRename)
                        .accessibilityIdentifier("edit-name")
                } header: {
                    SectionHeader(t("Room name"), tone: .primary, inCards: true)
                }
                .raised()
                Section {
                    TextField(t("Topic"), text: $topic, axis: .vertical)
                        .lineLimit(1...4)
                        .disabled(!details.canChangeTopic)
                        .accessibilityIdentifier("edit-topic")
                } header: {
                    SectionHeader(t("Topic"), tone: .primary, inCards: true)
                }
                .raised()
            }
            .surfaces()
            .navigationTitle(t("Name and topic"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }.onGlass().accessibilityIdentifier("cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Save")) {
                        let (newName, newTopic) = (name.trimmed, topic.trimmed)
                        save(details.canRename && newName != (details.name ?? "") ? newName : nil,
                             details.canChangeTopic && newTopic != (details.topic ?? "") ? newTopic : nil)
                        dismiss()
                    }
                    .onGlass()
                    .accessibilityIdentifier("edit-save")
                }
            }
        }
    }
}

/// What heads a page of cards (a room's or a person's picture, name and what is known of
/// them), as high as it is rounded up to a whole point, at its top. Lines of type are a
/// fraction of a point high, which put every card under such a head on a fraction too; and
/// iOS's list then drew a row of them, at the foot of the screen, a pixel below the one above
/// it, so that a line of the page's ground showed between the two (until design step 10).
/// So too a row of words in a card that has a row under it (the account's email addresses,
/// where there are none yet).
struct WholePoints: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let size = subviews.first?.sizeThatFits(proposal) ?? .zero
        return CGSize(width: size.width, height: size.height.rounded(.up))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: CGPoint(x: bounds.minX, y: bounds.minY), anchor: .topLeading,
                              proposal: ProposedViewSize(width: bounds.width, height: nil))
    }
}
