import SwiftUI

/// The account's rooms, most recently active first; a room opens in a conversation.
///
/// Where the screen is wide (an iPad, in any of its sizes but the narrow ones of Split View
/// and Slide Over; a large iPhone on its side, as iOS's own Messages and Mail have it there),
/// the list and the open conversation stand side by side, as on the web: the list at the
/// start, the conversation filling the rest, and in its place, while none is open, what to
/// do. The open room is lit in the list. What the conversation leads to (its info, the search
/// in it, its people, a thread) comes in over it, in its own column; the list's search takes
/// that column too, until it is closed. The media viewer and the call take the whole screen,
/// as on the web. Where the screen is narrow (an iPhone, an iPad's narrow window), the two
/// are one stack, the conversation over the list, as it always was. From one to the other (a
/// large iPhone turned, an iPad's window made narrower) the open room stays open, and what
/// lies over the screen (a sheet, the call) stays there. Side by side, the list can be made
/// compact, a rail of the rooms' pictures, or hidden, the conversation alone, from its "List
/// view" menu (ListFold.swift); kept on the device. (Not SwiftUI's split view, below: its
/// column visibility has no compact rail.)
struct RoomsView: View {
    @Environment(Account.self) private var account
    @Environment(\.scenePhase) private var scenePhase
    /// Wide (regular) or narrow (compact): whether the list and the conversation are side by side.
    @Environment(\.horizontalSizeClass) private var width
    let session: Session

    /// Whether the one search is open: conversations by name, and messages (SearchView.swift).
    /// (Where the screen is narrow, it is a page of the one stack, `Opened.search`, and this
    /// follows that: so that it stays open where the screen turns wide.)
    @State private var searching = false
    /// The conversation that is open, if one is.
    @State private var open: String?
    /// The same, as the one stack's own path where the screen is narrow: none, or that one room
    /// with the pages over its conversation (`RoomPage`); or instead the search, with what it
    /// led to over it. Set with `open` (`path`), and `open` follows it back (the way back). A
    /// path of its own, not one made from `open`: SwiftUI cannot tell such a binding from a new
    /// one at each update, and a room opened while the list moved (an invitation accepted, its
    /// row going to the rooms) was now and then not shown at all, the list left as it was
    /// ("Update NavigationAuthority bound path tried to update multiple times per frame", one
    /// accepted invitation in about twenty-five in the UI tests, 2 December 2026).
    @State private var stack: [Opened] = []
    @State private var securing = false
    /// Whether that was opened to answer who asks to verify: it goes with the verification.
    @State private var answering = false
    /// Whether the settings are open (AccountView.swift).
    @State private var accounting = false
    /// Whether it opened at the choice of when pictures show (MediaOffer.swift).
    @State private var accountAtPictures = false
    /// The page it opens at: that of conversations for the choice of pictures, the devices where the
    /// account's new identity is not the user's (ReplacedView.swift); nil for its list.
    @State private var accountAt: SettingsPage?
    /// What is being started from the "+", while its form is open.
    @State private var starting: Starting?
    /// A room that a link from outside leads to and the user is not in, while joining it is
    /// asked about; a person such a link names; and whether one that leads nowhere is being
    /// said so (OutsideLinks.swift).
    @State private var linkJoining: LinkedRoom?
    @State private var linkedPerson: LinkedUser?
    @State private var nowhere = false
    /// How the list stands beside the conversation where the screen is wide, as chosen from
    /// its "List view" menu; and how it stood before it was hidden, which "Show the list"
    /// brings back (ListFold.swift). Kept on the device.
    @AppStorage(ListFold.key) private var listFold = ListFold.full
    @AppStorage(ListFold.shownKey) private var listShown = ListFold.full

    /// Whether the call has the whole screen: from when it is started or answered until the
    /// way back to its conversation is taken (Calls.swift).
    private var callScreen: Binding<Bool> {
        Binding(get: { Calls.shared.screen && Calls.shared.state?.account == session.userId },
                set: { Calls.shared.showScreen($0) })
    }

    /// Whether the list and the conversation stand side by side.
    private var wide: Bool { width == .regular }

    /// How the list stands: as chosen where it stands beside the conversation; where the screen
    /// is narrow, the one stack's list, whole.
    private var fold: ListFold { wide ? listFold : .full }

    /// The choice of the "List view" menu: hidden, how the list stood before is kept, for
    /// "Show the list".
    private var folding: Binding<ListFold> {
        Binding(get: { listFold }, set: { chosen in
            if chosen == .hidden && listFold != .hidden { listShown = listFold }
            listFold = chosen
        })
    }

    /// Shows the hidden list again, as it stood before it was hidden.
    private func showList() {
        listFold = listShown == .hidden ? .full : listShown
    }

    /// The open conversation, as a path: none, or that one room. What opens a room sets it
    /// (the list, a notification, a link, the "+"), and the one stack's own path with it
    /// (`stack`); emptied, the conversation goes. Side by side, a room opened puts the list's
    /// search away.
    private var path: Binding<[String]> {
        Binding(get: { open.map { [$0] } ?? [] }, set: { rooms in
            open = rooms.last
            // (The room that is open already keeps what lies over it.)
            if stack.first != open.map(Opened.room) { stack = open.map { [.room($0)] } ?? [] }
            if wide && !rooms.isEmpty { searching = false }
        })
    }

    var body: some View {
        Group {
            if wide {
                // Side by side: the list in a column of its own, about as wide as the web's (16
                // to 21 rem), and nothing hides it, as on the web; beside it the conversation,
                // the search or what to do, each in a stack of its own, so that what one led to
                // (its info, a thread) goes with it when another room is chosen. (Two stacks
                // side by side, not SwiftUI's split view: that one kept the room's info that was
                // open over the next room chosen, its stack made anew or not.) The list's column
                // is as wide as the list stands (`fold`): whole, a rail, or nothing; hidden, it
                // is still there, out of sight and reach, so that what it does as it comes (the
                // room that was open, opened again at a new start) and what it keeps stay. Its
                // width moves as other things in the screen move, at once with less motion.
                HStack(spacing: 0) {
                    NavigationStack { rooms }
                        .frame(width: fold.width)
                        // (For the tests: whether the column moves. MotionTold.swift.)
                        .background { if MotionTold.telling { FoldMotionProbe(width: fold.width) } }
                        .clipped()
                        .opacity(fold == .hidden ? 0 : 1)
                        .allowsHitTesting(fold != .hidden)
                        .accessibilityHidden(fold == .hidden)
                    // (The line between the two, as the web's list has at its edge.)
                    Rectangle().fill(Theme.outlineVariant).frame(width: fold == .hidden ? 0 : 1).ignoresSafeArea()
                    BesideStack(session: session) { beside(pages: $0) }
                        // (The conversation says the sync's state itself where the list is not
                        // whole: too narrow for it, or not there.)
                        .environment(\.listBeside, fold == .full)
                        .id(searching ? "search" : open ?? "")
                }
                .motion(Motion.standard(), value: fold)
            } else {
                // Narrow: one stack, as it always was. The conversation and the search are pages
                // over the list.
                NavigationStack(path: $stack) {
                    rooms
                        .navigationDestination(for: Opened.self) { opened in
                            switch opened {
                            case let .room(roomId):
                                conversation(roomId) { stack.append(.page($0)) }
                                    // (The list is out of sight; who asks to verify waits.)
                                    .modifier(FoldedNotices(session: session, shown: true, connection: false) {
                                        verificationNotice(.top)
                                    })
                            case .search:
                                SearchView(session: session, pages: { stack.append(.page($0)) })
                            case let .page(page):
                                RoomPageView(session: session, page: page, push: { stack.append(.page($0)) }) {
                                    if let at = stack.lastIndex(of: .page(page)) { stack.removeSubrange(at...) }
                                }
                            }
                        }
                }
            }
        }
        // Back from the conversation in the one stack: none is open any more. (And the search,
        // there, open or not: `searching`.)
        .onChange(of: stack) { _, now in
            if open != now.first?.roomId { open = now.first?.roomId }
            if !wide && searching != now.contains(.search) { searching = now.contains(.search) }
        }
        // The search that was open beside the list, still open where the screen turns narrow.
        .onChange(of: width) {
            if !wide && searching && !stack.contains(.search) { stack.append(.search) }
        }
        // "More choices" of the offer of when pictures show: the account's settings, at that
        // choice (MediaOffer.swift).
        .environment(\.pictureSetting) {
            accountAtPictures = true
            accountAt = .conversations
            accounting = true
        }
        // What lies over either: it stays where a large iPhone is turned, from one to the other.
        // The call with the whole screen, over whatever else is open (CallScreen.swift).
        .fullScreenCover(isPresented: callScreen) {
            if let state = Calls.shared.state { CallScreen(session: session, state: state) }
        }
        // (Behind parental control's code, while that holds: Parental.swift.)
        .sheet(isPresented: $securing, onDismiss: { answering = false }) {
            ParentalGate(session: session) { SecurityView(session: session) }
        }
        .onChange(of: session.verification) { before, now in
            if answering && now == .idle && before != .idle { securing = false }
        }
        .sheet(isPresented: $accounting, onDismiss: {
            accountAtPictures = false
            accountAt = nil
        }) {
            ParentalGate(session: session) {
                AccountView(session: session, at: accountAt, atPictures: accountAtPictures)
            }
        }
        .sheet(item: $starting) { kind in
            NewChatView(session: session, kind: kind) { roomId in path.wrappedValue = [roomId] }
        }
        // A space looked at closely, from the chips over the list (SpaceInfo.swift).
        .sheet(item: Bindable(session.listState).looking) { looked in
            SpaceInfoSheet(session: session, root: looked.room) { roomId in
                searching = false
                path.wrappedValue = [roomId]
            } left: { departure in
                if let now = path.wrappedValue.last, departure.left.contains(now) { path.wrappedValue = [] }
            }
        }
        // A notification that was touched opens its room, whatever was open.
        .onChange(of: Push.shared.opened, initial: true) { _, roomId in
            guard let roomId else { return }
            Push.shared.opened = nil
            securing = false
            accounting = false
            starting = nil
            session.listState.uncover()
            searching = false
            path.wrappedValue = [roomId]
        }
        // Something shared from another app waits for conversations: the list, whatever was
        // open, with those to send it to over it (ShareInbox.swift, SendTo.swift).
        .sharesToRooms(session) { roomId in path.wrappedValue = [roomId] }
        .onChange(of: ShareInbox.shared.arrivals) {
            securing = false
            accounting = false
            starting = nil
            session.listState.uncover()
            searching = false
            path.wrappedValue = []
        }
        .onAppear { ShareInbox.shared.look() }
        // A link the app was opened at from outside (OutsideLinks.swift): followed once the
        // list of rooms has come, as one in a message is.
        .task(id: OutsideLinks.shared.waiting) {
            guard OutsideLinks.shared.waiting != nil else { return }
            await roomsCame()
            // (Taken, the link no longer waits, which ends this task: it is followed in one of
            // its own, which a sheet's coming and a toast's going are waited for in.)
            guard !Task.isCancelled, let link = OutsideLinks.shared.take() else { return }
            Task { await followOutside(link) }
        }
        .sheet(item: $linkJoining) { asked in LinkJoining(session: session, asked: asked) }
        .sheet(item: $linkedPerson) { person in LinkedPerson(session: session, userId: person.userId) }
        // (Said until it is closed, as on Android and the web: the user came from another app,
        // and a toast could be gone before the app is in front.)
        .alert(t("Matrix links"), isPresented: $nowhere) {
            Button(t("Close"), role: .cancel) {}
        } message: {
            Text(t("This link does not lead to a room, a message or a person."))
        }
        // Parental control holds (again): back to the list of what it allows.
        .onChange(of: ParentalControl.shared.locked) { _, locked in
            if locked {
                session.listState.uncover()
                path.wrappedValue = []
            }
        }
        .modifier(UnreadOnIcon(session: session))
        .onChange(of: scenePhase) { _, phase in
            if phase == .active {
                Push.shared.cameBack()
                ShareInbox.shared.look()
            }
            #if DEBUG
            if phase == .background, let roomId = Push.announced { Push.shared.announce(roomId) }
            #endif
        }
        // A join that failed after what asked for it was closed (Joins.swift), clear of the
        // list's "+" and of a conversation's box.
        .toast(JoinsFailed.shared.told, id: "join-failed", above: 64)
        // Being called, over the list and the conversations alike (Ringing.swift).
        .overlay(alignment: .top) { RingingBar(session: session) }
    }

    /// Returns once the list of rooms has come (and, while it is still empty, a few seconds
    /// more for the rooms of an account that was just signed in): a link is followed then, so
    /// that a room the user is in is known to be one.
    private func roomsCame() async {
        var since: ContinuousClock.Instant?
        while !Task.isCancelled {
            if session.listed {
                since = since ?? .now
                if !session.rooms.isEmpty || ContinuousClock.now - since! > .seconds(5) { return }
            }
            try? await Task.sleep(for: .milliseconds(200))
        }
    }

    /// Follows a link the app was opened at (OutsideLinks.swift). What lay over the list goes
    /// first: the settings, the security, a form for something new.
    private func followOutside(_ link: String) async {
        let target = try? await session.client.linkTarget(link: link)
        let covered = securing || accounting || starting != nil || session.listState.covered || linkJoining != nil || linkedPerson != nil || nowhere
        securing = false
        accounting = false
        starting = nil
        session.listState.uncover()
        linkJoining = nil
        linkedPerson = nil
        nowhere = false
        // (A sheet comes only once the one it takes the place of has gone.)
        if covered { try? await Task.sleep(for: .milliseconds(700)) }
        if let room = target?.roomId, target?.joined == true {
            searching = false
            if let event = target?.eventId {
                LinkedMessage.keep(event, in: room)
                // The room open already is opened anew, at the message.
                if open == room {
                    path.wrappedValue = []
                    try? await Task.sleep(for: .milliseconds(700))
                }
            }
            path.wrappedValue = [room]
        } else if let address = target?.address {
            linkJoining = LinkedRoom(address: address, eventId: target?.eventId)
        } else if let user = target?.userId {
            linkedPerson = LinkedUser(userId: user)
        } else {
            nowhere = true
        }
    }

    /// An open conversation, in either place; `pages` pushes a page over it (`RoomPage`).
    private func conversation(_ roomId: String, pages: @escaping (RoomPage) -> Void) -> some View {
        // (As asked for, while the user asked to join it: Knocking.swift.)
        AskedOrRoom(session: session, roomId: roomId, back: { path.wrappedValue = [] }) {
            FoundRoom(session: session, roomId: roomId, close: { path.wrappedValue = [] }, pages: pages)
        }
        .id(roomId)
    }

    /// What stands beside the list: the open conversation, the search (closed by a button of
    /// its own, as on the web), or while neither is, what to do (in the web's words). `pages`
    /// pushes a page over either (`RoomPage`).
    @ViewBuilder private func beside(pages: @escaping (RoomPage) -> Void) -> some View {
        Group { besideContent(pages: pages) }
            // Where the list is hidden, the way to show it again, at the start of the bar.
            .toolbar {
                if fold == .hidden {
                    ToolbarItem(placement: .topBarLeading) { ShowListButton(show: showList) }
                }
            }
    }

    /// What stands beside the list, as said above. While the list is compact or hidden, what
    /// it says over itself stands over this instead, under the bar (`foldedNotices`): over the
    /// conversation, the search and what to do. As the web's and Android's.
    @ViewBuilder private func besideContent(pages: @escaping (RoomPage) -> Void) -> some View {
        if searching {
            SearchView(session: session, pages: pages)
                .toolbar {
                    ToolbarItem(placement: .topBarLeading) {
                        Button { searching = false } label: { Image(systemName: "xmark") }
                            .accessibilityLabel(t("Close"))
                            .accessibilityIdentifier("search-close")
                    }
                }
                .modifier(foldedNotices(connection: true))
        } else if let open {
            conversation(open, pages: pages)
                .modifier(foldedNotices(connection: false))
        } else {
            EmptyState(text: t("Pick a conversation, or start a new one."), size: .page,
                       symbol: "bubble.left.and.bubble.right", id: "pick-conversation")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .surfaces()
                .modifier(foldedNotices(connection: true))
        }
    }

    /// What the list says over itself, over what stands beside it while it is compact or hidden
    /// (`FoldedNotices`); nothing beside the list whole, which says it itself.
    private func foldedNotices(connection: Bool) -> FoldedNotices<some View> {
        FoldedNotices(session: session, shown: fold != .full, connection: connection) { notices(.top) }
    }

    /// The list, with what stands over it and what it opens. Made compact (or hidden) beside
    /// the conversation: the rooms' pictures in a rail, under the bar's buttons one under the
    /// other (`railTop`), without the bar, the banners and the bars over the list, which have
    /// no room there (the conversation says the sync's state and the suspension itself).
    private var rooms: some View {
        let compact = fold != .full
        // The list itself, in its sections: RoomList.swift. (Nothing is sought in it
        // here: finding a room by name is the search's, SearchView.swift.) Side by side,
        // the open room lit.
        return RoomListView(session: session, sought: "", path: path, chosen: wide && !searching ? open : nil, fold: fold) { notices(.card) }
        .navigationTitle(t("Rooms"))
        // Placed as on Android: the account at the start of the bar, the search at its
        // end, and what can be started from a "+" in the lower corner (where iOS's Mail
        // and Notes have theirs). The bar's title ("Rooms") is the account's name there,
        // as on Android: not shown, but still the bar's name to VoiceOver.
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            // (Compact, none: the rail has them at its top, `railTop`.)
            if !compact {
                ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1).accessibilityHidden(true) }
                ToolbarItem(placement: .topBarLeading) {
                    // The settings: who is signed in, and a page a subject (notifications
                    // among them), security, the devices, and signing out. (The user's own
                    // picture and name, as on Android: AccountPicture.swift.)
                    AccountPicture(session: session, again: accounting) { accounting = true }
                }
                // Side by side: the list whole, compact or hidden (ListFold.swift).
                if wide {
                    ToolbarItem(placement: .topBarTrailing) { ListViewMenu(fold: folding) }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    // (In the words' colour, as Android's: RoomBarButtons.swift.)
                    Button { if wide { searching = true } else { stack.append(.search) } } label: {
                        Image(systemName: "magnifyingglass")
                    }
                    .tint(Theme.onSurface)
                    .accessibilityLabel(t("Search"))
                    .accessibilityIdentifier("search-open")
                }
                // (Not while parental control holds, and then no bar for it either: Parental.swift;
                // nor while the account is suspended: nothing new can be started then.)
                if canStart {
                    ToolbarItemGroup(placement: .bottomBar) {
                        Spacer()
                        startMenu()
                    }
                }
            }
        }
        // Compact: no bar over the rail; its buttons at its top instead.
        .toolbar(compact ? .hidden : .automatic, for: .navigationBar)
        .safeAreaInset(edge: .top, spacing: 0) { if fold == .compact { railTop } }
        // (Each of the bars over the list comes and goes as a bar does: `View.bar`.)
        .syncLine(session, placement: .card, shown: !compact)
        // Suspended by the server's admin: said over the list for as long as it lasts.
        .suspendedLine(session, shown: !compact)
        // A call that is going on, in whichever conversation: a touch leads there (Calls.swift).
        // (Side by side, not the open conversation's: that one says it itself. In the rail, by
        // the mark on its room's picture.)
        .bar(.top, compact ? nil : CallElsewhere.call(session, outside: wide ? open : nil)) {
            CallBar(state: $0, people: [], ownId: session.userId, elsewhere: true)
        }
    }

    /// Whether something new can be started from the "+": not while parental control holds, nor
    /// while the account is suspended.
    private var canStart: Bool { !ParentalControl.shared.locked && session.account != .suspended }

    /// What can be started, from the "+". (iOS's own menu, as the design inventory's 6.4 keeps it.)
    /// `touch`: touched over 44 points, where it stands outside a bar (the rail's top).
    private func startMenu(touch: Bool = false) -> some View {
        Menu {
            ForEach(Starting.allCases) { kind in
                Button { starting = kind } label: { Label(kind.title, systemImage: kind.symbol) }
                    .accessibilityIdentifier("start-\(kind.rawValue)")
            }
            ShareLink(item: ProjectSite.home, preview: SharePreview(Text(verbatim: "Smaltino"))) {
                Label(t("Invite people to Smaltino"), systemImage: "square.and.arrow.up")
            }
            .accessibilityIdentifier("start-invite")
        } label: {
            Image(systemName: "plus")
                .touchFrame(touch)
                .accessibilityLabel(t("New chat, room or space"))
        }
        // (From the top down as on Android and the web, also where it opens upwards.)
        .menuOrder(.fixed)
        .accessibilityIdentifier("start")
    }

    /// The top of the list made compact: what its bar holds whole, one under the other in the
    /// rail's width, each touched over 44 points: the account (its picture), the list's view,
    /// the search and the "+". As Material's navigation rail has its menu and its button at
    /// its top.
    private var railTop: some View {
        VStack(spacing: Space.xs) {
            AccountPicture(session: session, again: accounting, pictureOnly: true) { accounting = true }
            ListViewMenu(fold: folding, touch: true)
            Button { searching = true } label: {
                Image(systemName: "magnifyingglass").touchFrame(true)
            }
            .tint(Theme.onSurface)
            .accessibilityLabel(t("Search"))
            .accessibilityIdentifier("search-open")
            if canStart { startMenu(touch: true) }
        }
        .padding(.vertical, Space.s)
        .frame(maxWidth: .infinity)
        .background(Palette.page)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.outlineVariant).frame(height: 1) }
    }

    /// What the user should know or do before anything else: someone who wants to compare
    /// emoji, what the safety of the account asks for, and the offer of notifications. As on
    /// Android (ui/Rooms.kt, ListNotices). Each a banner (Banner.swift): its actions in words,
    /// "Not now" first and the main one last; over the list as cards, rows of it (`.card`), or
    /// under the bar beside a list that is compact or hidden (`.top`), never in both.
    @ViewBuilder private func notices(_ placement: BannerPlacement) -> some View {
        verificationNotice(placement)
        // What the safety of the account asks for: something to act on, in amber.
        // (The account's identity replaced on another device: first whether that was the user.)
        if let replaced = session.security?.replaced {
            let banner = ReplacedBanner(replaced: replaced, placement: placement, yes: { securing = true }, no: {
                accountAt = .devices
                accounting = true
            })
            if placement == .card { banner.bannerRow() } else { banner }
        } else if let security = session.security, let (text, action, symbol) = advice(security) {
            notice(.warning, text, symbol: symbol, action: action, placement: placement) { securing = true }
        }
        // Asked once, and not of iOS before the user says so here.
        if Push.shared.asks {
            notice(.info, t("Hear of new messages while Smaltino is in the background?"), symbol: "bell", action: t("Turn on"),
                   placement: placement, dismiss: { Push.shared.turnOff() }) { Push.shared.turnOn() }
        }
    }

    /// That someone wants to compare emoji: over the list with the rest of `notices`, and by itself
    /// over a conversation where the screen is narrow, and the list out of sight.
    @ViewBuilder private func verificationNotice(_ placement: BannerPlacement) -> some View {
        if case let .requested(userId, userName, isSelf, _, _) = session.verification {
            notice(.info, !isSelf ? t("{name} asks to verify with you.", ["name": userName ?? localpart(userId)])
                   : session.security?.device == .verified ? t("Another device asks to be verified.")
                   : t("Another device offers to verify this one."),
                   symbol: "checkmark.shield", action: t("Respond"), placement: placement) {
                answering = true
                securing = true
            }
        }
    }

    /// A notice: a banner as `placement` puts it (a card is a row of the list); what it offers
    /// is known to the tests as "notice ACTION", saying no to it as "dismiss ACTION".
    @ViewBuilder private func notice(_ tone: BannerTone, _ text: String, symbol: String, action: String,
                                     placement: BannerPlacement, dismiss: (() -> Void)? = nil,
                                     act: @escaping () -> Void) -> some View {
        let banner = Banner(tone: tone, text: text, symbol: symbol, placement: placement,
                            dismiss: dismiss.map { BannerAction(title: t("Not now"), id: "dismiss \(action)", act: $0) },
                            actions: [BannerAction(title: action, id: "notice \(action)", main: true, act: act)])
        if placement == .card { banner.bannerRow() } else { banner }
    }
}

/// What the list says over itself, over what stands beside it on a wide screen while it is
/// compact or hidden (`shown`): the account's notices (`notices`, RoomsView's), as bands under
/// the bar; and with `connection`, over what does not say them itself (the search, what to do),
/// the sync's state and a call going on elsewhere over those, as a conversation says them
/// (RoomView.swift). From the top: the sync, the call, the notices, as on Android and the web.
/// (Until 2026-12-22 nothing of the account's was said beside the rail or the hidden list, and
/// over the search and what to do nothing at all.)
struct FoldedNotices<Notices: View>: ViewModifier {
    let session: Session
    let shown: Bool
    let connection: Bool
    @ViewBuilder let notices: () -> Notices

    func body(content: Content) -> some View {
        content
            .safeAreaInset(edge: .top, spacing: 0) {
                if shown { VStack(spacing: 0) { notices() } }
            }
            .bar(.top, shown && connection ? CallElsewhere.call(session) : nil) {
                CallBar(state: $0, people: [], ownId: session.userId, elsewhere: true)
            }
            .syncLine(session, shown: shown && connection)
    }
}

/// How many conversations have something new: the number on the app's icon. A modifier of its
/// own, which hears every change of the list: read in `RoomsView`'s body, each change had that
/// evaluated again, and with it the open conversation, made anew there.
private struct UnreadOnIcon: ViewModifier {
    let session: Session

    /// With whose it is: another account on screen may have as many.
    private struct News: Equatable {
        let of: String
        let count: Int
    }

    private var news: News {
        News(of: session.userId,
             count: session.rooms.filter { $0.membership == .invited || $0.unreadNotifications > 0 || $0.markedUnread }.count)
    }

    func body(content: Content) -> some View {
        content.onChange(of: news, initial: true) { _, news in Push.shared.count(news.count, of: news.of) }
    }
}

/// One room in a list of rooms (the room list, the search's conversations): its picture, its
/// name, in weight 600 while something waits in it, and what was said last under it; at its
/// end the time, and under it, side by side, a bell struck through where the user muted it,
/// a call going on, and what is unread, a dot or a count (red, and "@" before any count,
/// where the user was named: it reads apart from a plain count, as Element X has it). A row
/// of two lines (`ListRow`), also while nothing is said in it yet. A touch does `open`. As on
/// Android (ui/Rooms.kt, `RoomRow`) and the web (RoomRow.tsx). `chosen`: the one that is open
/// beside the list, lit as chosen (in the secondary container, as on the web).
struct RoomRow: View {
    let session: Session
    let room: RoomSummary
    var chosen = false
    let open: () -> Void

    var body: some View {
        let name = room.name.isEmpty ? t("Unnamed room") : room.name
        // (Two lines high whether anything was said in it yet or not: a row keeps its height
        // as its first message comes.)
        ListRow(name, supporting: latestLine, leading: .picture(session, id: room.pictureId, name: name, mxc: room.avatarUrl),
                trailing: trailing, density: .twoLine, emphasized: waiting, selected: chosen, preview: true, action: open)
    }

    /// How much waits to be read: what would be announced, else every message.
    private var unread: UInt64 { room.unreadNotifications > 0 ? room.unreadNotifications : room.unreadMessages }

    /// Whether something in it waits to be read.
    private var waiting: Bool { unread > 0 || room.markedUnread }

    private var calling: Bool { !room.inCall.isEmpty }

    /// The time, and the marks under it, where there is any of them.
    private var trailing: Trailing {
        let time = room.latest.map { recency($0.timestamp) }
        let marked = calling || waiting || room.isMuted
        guard time != nil || marked else { return .none }
        return .meta(time, badge: marked ? AnyView(marks) : nil)
    }

    /// Muted, a call going on, and what waits to be read, side by side: the row stays two
    /// lines high with all of them.
    private var marks: some View {
        HStack(spacing: Space.xs) {
            if room.isMuted {
                // (A drawing, not words, as small as the badge beside it, in the colour of the
                // time over it: nothing of the room is heard, as the user chose.)
                Image(systemName: "bell.slash")
                    .font(.bodySmall)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .accessibilityLabel(t("Muted"))
                    .accessibilityIdentifier("muted")
            }
            InCallMark(room: room)
            if waiting {
                UnreadBadge(count: unread, named: room.unreadMentions > 0)
            }
        }
    }

    private var latestLine: String? {
        if room.membership == .knocked { return t("Asked to join") }
        guard let latest = room.latest else { return nil }
        let words = oneLine(latest.text)
        if latest.isFailed { return "\(t("Not sent")): \(words)" }
        if latest.isOwn { return "\(t("You")): \(words)" }
        // In a conversation of two the row's name says whose words they are. (Who called is
        // still said: "Call" has no words of theirs.)
        if room.directWith != nil, room.memberCount <= 2, latest.text != "Call" { return words }
        return "\(latest.sender): \(words)"
    }
}

/// Unread in a conversation or a folded section. A room marked by hand with
/// nothing new keeps its dot. A mention keeps the @ even without a number.
struct UnreadBadge: View {
    let count: UInt64
    var named = false

    var body: some View {
        let show = Look.shared.unreadCounts
        if count == 0 || (!show && !named) {
            Circle().fill(Theme.primary).frame(width: 10, height: 10)
                .accessibilityLabel(t("{unread} unread", ["unread": max(count, 1)]))
        } else {
            let number = show ? (count > 99 ? "99+" : "\(count)") : ""
            Badge(text: named ? "@\(number)" : number, named: named)
                .accessibilityLabel(named ? t("{unread} unread, with a mention of you", ["unread": count])
                                          : t("{unread} unread", ["unread": count]))
        }
    }
}

/// A count in a small round badge: in the theme's colour, red where someone was named (as on
/// Android; a room's row then puts "@" before the count).
struct Badge: View {
    let text: String
    var named = false
    var body: some View {
        Text(text)
            .font(.labelSmall.monospacedDigit())
            .foregroundStyle(named ? Theme.onError : Theme.onPrimary)
            .padding(.horizontal, Space.s)
            .padding(.vertical, Space.xxs)
            .frame(minWidth: 18)
            .background(Capsule().fill(named ? Theme.error : Theme.primary))
    }
}

/// A room the user is invited to: a row (`ListRow`), its name in weight 600 and who the
/// invitation is from under it, as Android's and the web's list has it; under that, their
/// Matrix ID, which a look-alike name cannot borrow, cut short in its middle where it is long;
/// and under its words the choice to join or not as two buttons, as Element X has it (each
/// answer named with the room's name to VoiceOver), and at the start of their line three dots,
/// with a menu of what else there is: declining with who sent it ignored, or with the room
/// reported, each asked once more. A touch on the row does `open`: the invitation, with what
/// the room is and who invited (`InvitationView`), as on Android and the web.
struct InvitationRow: View {
    let session: Session
    let room: RoomSummary
    /// Opens the invitation (none where it is already open).
    var open: (() -> Void)?
    let joined: () -> Void
    @State private var busy = false
    @State private var problem: String?
    /// Whether declining and ignoring was chosen, and is asked once more.
    @State private var ignoring = false
    /// Whether declining and reporting was chosen, and is asked (`DeclineAndReport`).
    @State private var reporting = false

    var body: some View {
        let name = room.name.isEmpty ? t("Unnamed room") : room.name
        VStack(alignment: .leading, spacing: 0) {
            // (Its picture only where the account lets invitations show one: PictureRules.swift.
            // A button that opens the invitation, so its words are not chosen as text: who
            // invited is copied from its menu, after a long press, as a room's row has one.)
            ListRow(name, supporting: from, thirdLine: room.inviter?.userId, thirdLineCut: .middle,
                    leading: .picture(session, id: room.pictureId, name: name, mxc: Shown.shared.invitationPicture(room.avatarUrl)),
                    density: .twoLine, emphasized: true, selectable: open == nil, action: open)
                .accessibilityIdentifier("invitation \(room.name)")
                .contentShape(.contextMenuPreview, InsetRow())
                .contextMenu {
                    if let inviter = room.inviter {
                        Section(inviter.userId) {
                            Button { UIPasteboard.general.string = inviter.userId } label: {
                                Label(t("Copy"), systemImage: "doc.on.doc")
                            }
                            .accessibilityIdentifier("copy-inviter")
                        }
                    }
                }
            VStack(alignment: .leading, spacing: Space.s) {
                answers
                DeclineAndReport(session: session, room: room, asked: $reporting)
                    .id([room.id, room.inviter?.userId ?? ""])
                // Suspended: accepting is joining, which is refused; declining still works. (In
                // place of the refusal itself, which says the same.)
                if session.account == .suspended {
                    ErrorText(suspendedWords(), id: "invitation-suspended")
                } else if let problem {
                    ErrorText(problem, id: "invitation-problem")
                }
            }
            .padding(.leading, Space.l + RowDensity.twoLine.words)
            .padding(.trailing, Space.l)
            .padding(.bottom, Space.s)
        }
        .listRowInsets(EdgeInsets())
        .listRowSeparator(.hidden)
        .alert(t("Decline and ignore {name}?", ["name": inviterName ?? ""]), isPresented: $ignoring) {
            Button(t("Decline and ignore"), role: .destructive) {
                answer { try await session.client.declineAndIgnore(roomId: room.id) }
            }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("Nothing they write is shown to you any more, in any room, and they cannot invite you again. They are not told."))
        }
    }

    /// Declining and accepting at the end, as the answers of the rooms left are (and as a
    /// dialog's are); the lesser answers in a menu at the start, its dots in line with the words.
    private var answers: some View {
        HStack(spacing: Space.s) {
            let reportable = DeclineAndReport.offered(room, in: session)
            if room.inviter != nil || reportable {
                Menu {
                    // As Element's "decline and block", and as on the web and Android: declined,
                    // and who sent it ignored from then on; asked once more.
                    if room.inviter != nil {
                        Button(role: .destructive) { ignoring = true } label: { Label(t("Decline and ignore"), systemImage: "person.slash") }
                            .accessibilityIdentifier("decline-ignore \(room.name)")
                    }
                    if reportable {
                        Button(role: .destructive) { reporting = true } label: { Label(t("Decline and report"), systemImage: "exclamationmark.bubble") }
                            .accessibilityIdentifier("decline-report \(room.name)")
                    }
                } label: {
                    Image(systemName: "ellipsis").font(.titleMedium).foregroundStyle(Theme.onSurfaceVariant).touchArea()
                }
                .accessibilityLabel(t("More about {name}", ["name": named]))
                .accessibilityIdentifier("invitation-more \(room.name)")
            }
            // (One under the other where they do not fit side by side, in large text.)
            WrappingAnswers {
                // (Not danger: the room can invite again. The way out before the answer.)
                Button(t("Decline")) { answer(join: false) }
                    .buttonStyle(.borderedPrimary)
                    .accessibilityLabel(t("Decline: {name}", ["name": named]))
                    .accessibilityIdentifier("decline \(room.name)")
                Button(t("Accept")) { answer(join: true) }
                    .buttonStyle(.filledPrimary)
                    .disabled(session.account == .suspended)
                    .accessibilityLabel(t("Accept: {name}", ["name": named]))
                    .accessibilityIdentifier("accept \(room.name)")
            }
        }
        .disabled(busy || session.watch(room.id).decliningWithReport)
    }

    /// The room's name, as the row shows it: what each answer is about, to VoiceOver.
    private var named: String { room.name.isEmpty ? t("Unnamed room") : room.name }

    private var inviterName: String? { room.inviter.map { $0.displayName ?? localpart($0.userId) } }

    /// Who the invitation is from, as the list says it on Android and the web.
    private var from: String {
        inviterName.map { t("Invitation from {name}", ["name": $0]) } ?? t("Invitation")
    }

    private func answer(join: Bool) {
        answer {
            if join {
                try await session.client.joinRoom(roomId: room.id)
                joined()
            } else {
                try await session.client.leaveRoom(roomId: room.id)
            }
        }
    }

    private func answer(_ how: @escaping () async throws -> Void) {
        busy = true
        problem = nil
        Task {
            do {
                try await how()
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}

/// A page of the one stack where the screen is narrow: the open conversation, or the search of
/// all conversations; or a page over either (`RoomPage`).
private enum Opened: Hashable {
    case room(String)
    case search
    case page(RoomPage)

    /// The room of the conversation, for its page.
    var roomId: String? {
        if case let .room(roomId) = self { return roomId }
        return nil
    }
}

/// The stack beside the list where the screen is wide: what stands there, and the pages over
/// it (`RoomPage`), as values of a path of its own; made anew with the room chosen or the
/// search opened (`id`), and its path with it.
private struct BesideStack<Content: View>: View {
    let session: Session
    /// What stands there, given the way to push a page over it.
    @ViewBuilder let content: (@escaping (RoomPage) -> Void) -> Content
    @State private var pages: [RoomPage] = []

    var body: some View {
        NavigationStack(path: $pages) {
            content { pages.append($0) }
                .navigationDestination(for: RoomPage.self) { page in
                    RoomPageView(session: session, page: page, push: { pages.append($0) }) {
                        if let at = pages.lastIndex(of: page) { pages.removeSubrange(at...) }
                    }
                }
        }
    }
}

/// A page over the conversation the list opened, or over the search, which its stack takes as
/// a value of its path (`RoomsView`): the room's info, from its name in the bar or the lock's
/// popover, and the pages behind it; the search of its messages; and a conversation a search
/// led to. Not a view the page under it presents (`navigationDestination(isPresented:)` or
/// `(item:)`, as a thread still is): a page presented so, pushed while the app was busy (just
/// started, messages coming in), now and then set SwiftUI's navigation laying the stack out
/// again and again within one pass, the app frozen from a fraction of a second to minutes,
/// until UIKit's layout loop debugger (`AppTest`) stopped it ("Layout feedback loop
/// detected"). The info did so as it opened: in RoomInfoTests at every run, and in a loop of
/// infos opened with messages coming in about once in thirty, most often the first in a run;
/// as well with a page of one line of text, or with the conversation a page presented by the
/// list too. As a value of the path, as the conversation itself always was, it did not, in 105
/// (2026-12-11). The search the list presented so did it too, in SearchTests, once the info no
/// longer did; and someone presented by the people behind the info laid the stack out for half
/// a minute.
enum RoomPage: Hashable {
    /// The room's info; or, from the lock's popover, a page behind it at once (RoomLock.swift).
    case info(roomId: String, start: InfoStart?, over: FromConversation)
    /// The search of the room's messages (SearchView.swift).
    case search(roomId: String)
    /// A conversation a search led to: one found by its name, or the one a message found was
    /// said in, at that message (`sought`).
    case found(roomId: String, sought: String?)
    /// A page behind the room's info: its people, someone among them, its files, threads,
    /// settings (RoomInfo.swift).
    case behindInfo(InfoPage, of: FromInfo)
}

/// The conversation a page over it was pushed from, for what the page does there: the same
/// conversation, the same page.
struct FromConversation: Hashable {
    let work: MessageWork
    /// What holds for the whole of the stay in the room (Found.swift).
    let stay: RoomStay?
    /// Closes the conversation: its room was left. (Back to the list, or to the search that
    /// led to it.)
    let close: () -> Void

    static func == (one: FromConversation, other: FromConversation) -> Bool { one.work === other.work }
    func hash(into hasher: inout Hasher) { hasher.combine(ObjectIdentifier(work)) }
}

/// A page over a conversation or the search (`RoomPage`), as its stack shows it: `push` puts
/// another over it, `back` takes it away, back to what it was over.
struct RoomPageView: View {
    let session: Session
    let page: RoomPage
    let push: (RoomPage) -> Void
    let back: () -> Void

    var body: some View {
        switch page {
        case let .info(roomId, start, over):
            RoomInfoView(session: session, roomId: roomId, left: over.close, start: start, pinned: over.work.pins?.messages.count ?? 0,
                         showPinned: {
                             // What is pinned, from its row in the info: over the conversation, once it is back.
                             back()
                             over.work.showPinnedWhenBack()
                         }, push: push)
                // (A file's message, gone to from the room's files: RoomFilesPage.swift.)
                .environment(\.showInConversation) { eventId in
                    back()
                    over.work.goWhenBack(to: eventId)
                }
                .environment(\.roomStay, over.stay)
        case let .search(roomId):
            SearchView(session: session, roomId: roomId, pages: push)
        case let .found(roomId, sought):
            // (Closed, back to the search: its room was left. As it stands for the user, as
            // from the list: an invitation opened from the search shows what the room is.)
            AskedOrRoom(session: session, roomId: roomId, back: back) {
                FoundRoom(session: session, roomId: roomId, sought: sought, close: back, pages: push)
            }
        case let .behindInfo(page, from):
            InfoPageView(session: session, page: page, from: from, push: { push(.behindInfo($0, of: from)) }, back: back)
        }
    }
}
