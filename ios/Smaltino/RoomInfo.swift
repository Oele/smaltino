import PhotosUI
import SwiftUI

/// The room chosen in the list or on its info page. Its membership is followed even
/// when a filter brought it into view from outside the first page of the list.
struct RoomReport {
    let watch: RoomWatch
    let name: String
}

struct ReportingRoom: ViewModifier {
    let session: Session
    @Binding var report: RoomReport?
    @Binding var problem: String?
    let reported: () -> Void
    @Environment(Account.self) private var account
    @State private var why = ""

    private func allowed(_ target: RoomReport) -> Bool {
        guard case let .signedIn(current) = account.stage, current === session,
              !AppLock.shared.locked, !ParentalControl.shared.locked else { return false }
        if case .locked = session.account { return false }
        return target.watch.room?.membership == .joined
    }

    func body(content: Content) -> some View {
        let asking = Binding(get: { report != nil }, set: { if !$0 { report = nil } })
        content.alert(t("Report this room?"), isPresented: asking, presenting: report) { target in
            TextField(t("Reason (optional)"), text: $why)
            Button(t("Report"), role: .destructive) {
                let reason = String(why.trimmed.prefix(300))
                why = ""
                problem = nil
                Task {
                    guard allowed(target) else { return }
                    do {
                        try await session.client.reportRoom(roomId: target.watch.id, reason: reason)
                        reported()
                    } catch {
                        problem = said(error)
                    }
                }
            }
            Button(t("Cancel"), role: .cancel) { why = "" }
        } message: { target in
            Text(target.name + "\n\n" + t("It is reported to those who run your server. Nobody in it is told."))
        }
        .onChange(of: report.map(allowed)) { before, now in
            // A room outside the first page may still be coming when the question opens.
            if before == true && now == false { report = nil }
            if now != true { why = "" }
        }
    }
}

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
/// Verified left out where a mark says that (`trust`).
func marks(_ member: Member, trust: Bool = true) -> String? {
    let all = [
        member.isOwn ? t("You") : nil,
        { switch member.role {
        case .creator: t("Creator")
        case .admin: t("Admin")
        case .moderator: t("Moderator")
        case .member: nil
        } }(),
        member.membership == .invited ? t("Invited") : nil,
        trust && member.verified == true ? t("Verified") : nil,
    ].compactMap { $0 }
    return all.isEmpty ? nil : all.joined(separator: " · ")
}

/// One of the marks under a room's or a person's name: its drawing close before its words (not a
/// list's label, whose drawing has a column of its own), read as its words alone.
struct RoomMark: View {
    let words: String
    let symbol: String
    let id: String
    /// Whether it says that something is wrong now: in the error colour.
    var wrong = false

    var body: some View {
        HStack(spacing: Space.xs) {
            Image(systemName: symbol).accessibilityHidden(true)
            Text(words)
        }
        .font(.bodySmall)
        .foregroundStyle(wrong ? Theme.error : Theme.onSurfaceVariant)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(id)
    }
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

/// A room can follow the account or have its own rule, even one that agrees with the account.
/// Offer the same choices in the info and in the room's menu in the list.
func hearingChoices(_ tending: Tending?) -> [(how: Notifying?, name: String, words: String)] {
    let standard = tending?.defaultNotifying.map { t("Default ({mode})", ["mode": $0.words]) } ?? t("Default")
    return [(nil, "default", standard), (.all, "all", Notifying.all.words),
            (.mentions, "mentions", Notifying.mentions.words), (.mute, "mute", Notifying.mute.words)]
}

extension Tending {
    /// Nothing is ticked until sync has brought the rules. Then nil means the account's default.
    func hasChosen(_ how: Notifying?) -> Bool { notifying != nil && roomNotifying == how }
}

extension Client {
    func chooseHearing(roomId: String, how: Notifying?) async throws -> Tending {
        if let how {
            try await setNotifying(roomId: roomId, how: how)
        } else {
            _ = try await resetNotifying(roomId: roomId)
        }
        return try await tending(roomId: roomId)
    }
}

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
    /// The room's own emoji and stickers (RoomPacks.swift).
    case packs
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
            case .packs: RoomPacksPage(session: session, roomId: from.roomId)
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
    @State private var report: RoomReport?
    @State private var exporting = false
    /// A picture chosen from the library to be the room's.
    @State private var chosen: PhotosPickerItem?
    /// How the user keeps the room: how much they hear of it, once the core has said.
    @State private var tending: Tending?
    /// Ask again when sync brings the account's rules, or after a failed choice that could
    /// have hidden such a change.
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
    /// Whether the room is being heard of again ("Unmute"): its button waits meanwhile.
    @State private var unmuting = false
    /// A call to one person being got ready: ended where this is left meanwhile.
    @State private var pendingCall: Task<Void, Never>?
    /// The link to the room, made as the info opens, for its "Share".
    @State private var link: URL?
    /// How many packs of pictures the room holds, for the row that leads to them: asked as
    /// the info opens, and again whenever it is back from a page.
    @State private var packs = 0
    /// Whether the user may make one: the row is there for that too.
    @State private var mayMakePacks = false
    /// Whether the other person of a conversation of two was asked to verify from here: the
    /// comparing of emoji is shown over the info for as long as it goes on.
    @State private var verifying = false
    /// Whose identity changed: said of the other person of a conversation of two.
    @State private var changes = IdentityChanges()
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
                        OwnPicture(session: session, id: room?.pictureId ?? roomId, name: name, mxc: room?.avatarUrl ?? info.details?.avatarUrl, size: 88)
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
                            FoldedTopic(topic: topic)
                        }
                        // What kind of room it is, as Element X's marks say it: encrypted or not,
                        // and whether anyone may join. Side by side; one under the other at the
                        // accessibility sizes of text (LargeText.swift). (Not by ViewThatFits:
                        // in this list's head, under WholePoints, it kept the page's layout
                        // going round, the app stuck as the info opened.)
                        let layout = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: Space.xs))
                            : AnyLayout(HStackLayout(spacing: Space.m))
                        layout { marks }
                        headActions.padding(.top, Space.s)
                        // (Said where the call would be, else it would only seem forgotten.)
                        if let room, room.membership == .joined, !room.isSpace, !room.mayCall, !suspended {
                            Text(t("You don’t have permission to start a call in this room."))
                                .font(.bodySmall)
                                .foregroundStyle(Theme.onSurfaceVariant)
                                .multilineTextAlignment(.center)
                                .accessibilityIdentifier("no-call")
                        }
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
            pages.raised()
            // How much is heard of the room, each a row with its choice where the
            // drawings are, marked once the core has said how it stands. As on Android, under a
            // header of the app's own, its words in line with the choices'.
            Section {
                ForEach(hearingChoices(tending), id: \.name) { how, name, words in
                    ChoiceRow(label: words, chosen: tending?.hasChosen(how) == true, id: "hear-\(name)") { hear(how) }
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
                    report = RoomReport(watch: session.watch(roomId), name: name)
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

    /// What Element X has at once under the room's name, in a row of round buttons with their
    /// names under them (the attach panel's), in its order: how much is heard of it, its call,
    /// inviting, and sharing it. As many to a row as there are; at an accessibility size of
    /// text as many as fit with their names whole (`Rounds`).
    @ViewBuilder private var headActions: some View {
        // (By voice or by video with one person: PersonCalls.swift.)
        let offer = room.flatMap { RoomCall.offer($0, in: session) }
        // (Suspended: what changes the room for others is not offered: Restricted.swift. Nor
        // while parental control holds: Parental.swift; nor the settings, exporting, reporting
        // and leaving, below.)
        let invitable = info.details?.canInvite == true && !ParentalControl.shared.locked && !suspended
        let count = 2 + (offer?.count ?? 0) + (invitable ? 1 : 0)
        // (Five have their names whole only where they fit beside each other: else in two rows.)
        Rounds(spacing: Space.xs, lineSpacing: Space.s, large: typeSize.isAccessibilitySize || offer?.count == 2, most: count) {
            if tending?.notifying == .mute {
                Button(action: unmute) { HeadRound(title: t("Unmute"), symbol: "bell.slash") }
                    .buttonStyle(.pressed)
                    .disabled(unmuting)
                    .accessibilityIdentifier("head-unmute")
            } else {
                Button { hear(.mute) } label: { HeadRound(title: t("Mute"), symbol: "bell") }
                    .buttonStyle(.pressed)
                    .accessibilityIdentifier("head-mute")
            }
            // A call: begun if there is none, joined if there is, as over the conversation
            // (PersonCalls.swift). Not offered while in it.
            if let room, let offer {
                RoomCallButtons(session: session, room: room, offer: offer, place: .head,
                                pending: $pendingCall, failed: { problem = $0 })
                    .buttonStyle(.pressed)
            }
            if invitable {
                Button { inviting = true } label: { HeadRound(title: t("Invite"), symbol: "person.badge.plus") }
                    .buttonStyle(.pressed)
                    .accessibilityIdentifier("invite")
            }
            // Handed to whatever iOS offers for it, which can copy it too, as Element X's "Share".
            if let link {
                ShareLink(item: link, subject: Text(name)) { HeadRound(title: t("Share"), symbol: "square.and.arrow.up") }
                    .buttonStyle(.pressed)
                    .accessibilityIdentifier("head-share")
            } else {
                HeadRound(title: t("Share"), symbol: "square.and.arrow.up").opacity(0.38)
                    .accessibilityIdentifier("head-share")
            }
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
        // Encrypted, and its members read all that was said in it: whoever invites someone
        // hands them the keys to it as well (MSC4268), as Element X says under the name.
        if room?.isEncrypted == true, let history = info.details?.history, history == .everything || history == .anyone {
            mark(t("New members see history"), "clock.arrow.circlepath", id: "mark-history")
        }
        // In a conversation of two, whether the other person is verified, as Element X's
        // profile has it under their name; or that they were, until an identity changed.
        if let other, info.details?.members.first(where: { $0.userId == other })?.verified == true {
            mark(t("Verified"), "checkmark.shield.fill", id: "mark-verified")
        } else if let lost = changes.lost(other) {
            LostMark(change: lost, id: "mark-lost")
        }
    }

    private func mark(_ words: String, _ symbol: String, id: String) -> some View {
        RoomMark(words: words, symbol: symbol, id: id)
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
        // Changing its name and topic, and copying a link to it, in the bar, as Element X has
        // editing over its room details: the round buttons under the room's name are for what
        // Element X has there. (Close together, as the conversation's own: RoomBarButtons.swift.)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                HStack(spacing: 0) {
                    // (Suspended: what changes the room for others is not offered: Restricted.swift.)
                    if (info.details?.canRename == true || info.details?.canChangeTopic == true) && !suspended {
                        Button { editing = true } label: { Image(systemName: "pencil") }
                            .accessibilityLabel(t("Edit"))
                            .accessibilityIdentifier("edit-room")
                    }
                    Button(action: copyLink) { Image(systemName: "link") }
                        .accessibilityLabel(t("Copy link"))
                        .accessibilityIdentifier("copy-link")
                }
                .buttonStyle(RoomBarButtonStyle())
            }
        }
        .onAppear { changes.open(session, roomId: roomId) }
        .onDisappear {
            changes.close()
            pendingCall?.cancel()
            pendingCall = nil
        }
        .task { info.open(session, roomId: roomId) }
        .task { asking.open(session, roomId: roomId) }
        .task {
            if let made = try? await client.roomLink(roomId: roomId) { link = URL(string: made) }
        }
        .task(id: page) {
            if page == nil, let held = try? await client.roomPacks(roomId: roomId) {
                packs = held.packs.count
                mayMakePacks = held.mayChange
            }
        }
        .task {
            guard let start, !started else { return }
            started = true
            go(start == .people ? .people : .settings)
        }
        // As in the list, read and change notification rules at normal priority alongside sync.
        .task(priority: .medium) { await askTending() }
        // And again whenever sync brings the account's rules: a choice made on another device,
        // or one the core learnt of only after it had answered. As on the web.
        .task { await followHearing(client) { if choosing == 0 { rules += 1 } } }
        .task(id: HearingAsked(roomId, rules, room), priority: .medium) {
            if rules > 0 || tending != nil { await askAgain() }
        }
        .onChange(of: chosen) { takePicture() }
        // (What the list says once the server has it: the choice made here is that now.)
        .onChange(of: room?.isFavourite) { favouriteNow = nil }
        .sheet(isPresented: $inviting) {
            InviteSheet(session: session, name: name, exclude: Set((info.details?.members ?? []).map(\.userId))) { person in
                attempt(t("Invited {who}.", ["who": person.displayName ?? localpart(person.userId)])) {
                    try await client.invite(roomId: roomId, userId: person.userId)
                }
            }
        }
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
        // The comparing of emoji with the other person of a conversation of two, as the
        // security screen has it, for as long as it goes on (as from their page).
        .sheet(isPresented: Binding(get: { verifying && session.verification != .idle }, set: { if !$0 { verifying = false } })) {
            SecurityView(session: session)
        }
        .onChange(of: session.verification) { before, now in
            if now == .idle && before != .idle { verifying = false }
        }
        .navigationDestination(item: $page) { page in
            InfoPageView(session: session, page: page, from: from, push: nil) { self.page = nil }
        }
        .modifier(ReportingRoom(session: session, report: $report, problem: $problem) { tell(t("Reported.")) })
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
                // And, where they are not verified yet (their keys known, and this device able to
                // vouch for them), the way to verify them, as Element X's profile has it: asked
                // here, compared over the info, as from their page (PersonPage.swift).
                if let them, them.verified == false, them.membership == .joined {
                    row(changes.lost(other) != nil ? t("Verify again") : t("Verify {name}", ["name": them.displayName ?? localpart(other)]), "checkmark.shield") {
                        attempt(nil) {
                            try await client.requestVerificationOfPerson(userId: other)
                            verifying = true
                        }
                    }
                    .accessibilityIdentifier("verify-direct")
                }
            }
            row(peopleWords, "person.2", trailing: .chevron(aside: banned > 0 ? t("{n} banned", ["n": banned]) : nil)) { go(.people) }
                .accessibilityIdentifier("people-row")
            // Who asks to join, where anyone may ask, for those who may let them in: how many at
            // the row's end, as Element X has it.
            if (info.details?.joining == .asking || info.details?.joining == .askingOrSpaceMembers) && info.details?.canInvite == true && !ParentalControl.shared.locked && !suspended {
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
            // The room's own emoji and stickers (MSC2545), how many packs at the row's end: where
            // it holds any, or for who may make one (RoomPacks.swift).
            if packs > 0 || (mayMakePacks && !ParentalControl.shared.locked) {
                row(t("Emoji and stickers"), "face.smiling", trailing: .chevron(aside: packs > 0 ? "\(packs)" : nil)) { go(.packs) }
                    .accessibilityHint(t("Show the emoji and stickers"))
                    .accessibilityIdentifier("packs-row")
            }
            // How the room is run, for a room of more than two (once it is known to be one: it is
            // not in the list yet in the moment after it was made).
            if room?.isDirect == false && !ParentalControl.shared.locked {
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
        if let tending { session.listState.heard[roomId] = tending }
    }

    /// How the room is kept, asked again as sync brought the account's rules; the room's menu
    /// in the list is told too. The same answer as before changes nothing.
    private func askAgain() async {
        asked += 1
        let question = asked
        guard let now = try? await client.tending(roomId: roomId), !Task.isCancelled,
              question == asked, choosing == 0 else { return }
        if tending != now { tending = now }
        if session.listState.heard[roomId] != now { session.listState.heard[roomId] = now }
    }

    /// Show what the server kept here and in the room's menu. A failed change has no
    /// answer of its own. Ask again through the room's task, keeping the error visible.
    private func changeHearing(_ change: @escaping () async throws -> Tending) {
        asked += 1
        choosing += 1
        attempt(nil, priority: .medium) {
            defer { choosing -= 1 }
            do {
                let now = try await change()
                tending = now
                session.listState.heard[roomId] = now
            } catch {
                if choosing == 1 { rules += 1 }
                throw error
            }
        }
    }

    private func hear(_ how: Notifying?) {
        guard tending?.hasChosen(how) != true else { return }
        changeHearing { try await client.chooseHearing(roomId: roomId, how: how) }
    }

    /// Hears of the muted room again, as the user's general settings have it (or every message):
    /// shown once the server's answer has come, here and in the room's menu in the list.
    private func unmute() {
        guard tending?.notifying == .mute, !unmuting else { return }
        unmuting = true
        changeHearing {
            defer { unmuting = false }
            _ = try await client.unmuteRoom(roomId: roomId)
            return try await client.tending(roomId: roomId)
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
    private func attempt(_ done: String?, priority: TaskPriority? = nil, _ work: @escaping () async throws -> Void) {
        problem = nil
        Task(priority: priority) {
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

/// The topic of a room or a space under its name: a long one folded to its first lines, with the
/// way to the rest and back under it, as Element X has it. One that fits shows whole, with no way.
/// Whether it is long is measured by laying it out whole beside the folded one, unseen (not
/// by ViewThatFits, which kept the info's head laying itself out again: see its marks).
struct FoldedTopic: View {
    let topic: String
    /// How many lines of a long topic show until "Show more" is touched.
    private static let topicLines = 3
    /// Whether it is unfolded; and how high it is folded and whole, as last laid out folded
    /// (unfolded, these stay as they were: the way back keeps its place).
    @State private var unfolded = false
    @State private var folded: CGFloat = 0
    @State private var whole: CGFloat = 0

    var body: some View {
        Text(linked(topic)).font(.bodyMedium).foregroundStyle(Theme.onSurfaceVariant).multilineTextAlignment(.center)
            .lineLimit(unfolded ? nil : Self.topicLines)
            .background {
                if !unfolded {
                    Text(linked(topic)).font(.bodyMedium).multilineTextAlignment(.center)
                        .fixedSize(horizontal: false, vertical: true)
                        .hidden()
                        .accessibilityHidden(true)
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { whole = $0 }
                }
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { if !unfolded { folded = $0 } }
            // (A link into Matrix is followed in the app, as one it was opened at: what lies over
            // the list of rooms closes first. OutsideLinks.swift.)
            .environment(\.openURL, OpenURLAction { OutsideLinks.shared.opened($0) ? .handled : .systemAction })
            .accessibilityIdentifier("room-topic")
        // (A point over: what is laid out whole may come out a fraction higher than the same lines folded.)
        if whole > folded + 1 {
            Button(unfolded ? t("Show less") : t("Show more")) { unfolded.toggle() }
                .buttonStyle(.borderless)
                .font(.labelLarge)
                .accessibilityIdentifier("topic-fold")
        }
    }
}

/// Someone found, and invited to a room or a space (`name`) at a touch; what came of it is said
/// on the page under it.
struct InviteSheet: View {
    let session: Session
    let name: String
    /// Those in it already.
    let exclude: Set<String>
    let invite: (Person) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                PeoplePicker(session: session, label: t("Who do you want to invite?"), exclude: exclude, atOnce: true) { person in
                    dismiss()
                    invite(person)
                }
                .raised()
            }
            .surfaces()
            .navigationTitle(t("Invite to {name}", ["name": name]))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }.onGlass().accessibilityIdentifier("cancel")
                }
            }
        }
    }
}

/// One of the round buttons at the head of a room's info, as Element X has them, as it looks: its
/// drawing in a tonal circle 56 across, its name under it, the whole column what is touched (the
/// attach panel's, AttachPanel.swift). Its name on one line, made smaller where it must be, down
/// to 0.8, rather than cut short.
struct HeadRound: View {
    let title: String
    let symbol: String

    var body: some View {
        VStack(spacing: Space.s) {
            Image(systemName: symbol)
                .resizable()
                .scaledToFit()
                .frame(width: 24, height: 24)
                .foregroundStyle(Theme.onSecondaryContainer)
                .frame(width: 56, height: 56)
                .background(Circle().fill(Theme.secondaryContainer))
                .accessibilityHidden(true)
            Text(title)
                .font(.labelMedium)
                .foregroundStyle(Theme.onSurface)
                .multilineTextAlignment(.center)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, Space.xs)
        .contentShape(Rectangle())
    }
}

/// The room's name and topic, to change. What has not changed is not sent.
struct EditRoom: View {
    let details: RoomDetails
    /// Whether it is a space, whose name is called so.
    let space: Bool
    /// Called with the new name and the new topic, each only if it changed.
    let save: (String?, String?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var name: String
    @State private var topic: String
    @FocusState private var naming: Bool

    /// What they were when this opened: a field the user leaves alone is not sent, also where
    /// someone else changes it meanwhile.
    @State private var nameWas: String
    @State private var topicWas: String

    init(details: RoomDetails, space: Bool = false, save: @escaping (String?, String?) -> Void) {
        self.details = details
        self.space = space
        self.save = save
        _name = State(initialValue: details.name ?? "")
        _topic = State(initialValue: details.topic ?? "")
        _nameWas = State(initialValue: details.name ?? "")
        _topicWas = State(initialValue: details.topic ?? "")
    }

    private var nameWords: String { space ? t("Space name") : t("Room name") }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(nameWords, text: $name, prompt: .quiet(nameWords))
                        .accessibilityLabel(nameWords)
                        .disabled(!details.canRename)
                        .focused($naming)
                        .focusedAtOnce($naming, details.canRename)
                        .accessibilityIdentifier("edit-name")
                } header: {
                    SectionHeader(nameWords, tone: .primary, inCards: true)
                }
                .raised()
                Section {
                    TextField(t("Topic"), text: $topic, prompt: .quiet(t("Topic")), axis: .vertical)
                        .lineLimit(1...4)
                        .accessibilityLabel(t("Topic"))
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
                        save(details.canRename && newName != nameWas.trimmed ? newName : nil,
                             details.canChangeTopic && newTopic != topicWas.trimmed ? newTopic : nil)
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
