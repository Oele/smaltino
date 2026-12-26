import SwiftUI

// Going to a message that a search found or a link names, however far back it lies. As on
// Android (ui/Room.kt, `Conversation` and `Messages`): the message is looked for among those
// at hand in the room as it goes on; one that is not there has the room
// opened at it instead, with what was said around it and no box to write in, until the
// reader is back at the latest. A message that was said in a thread is read there: the
// thread is opened with it marked, over the conversation, which goes to the message the
// thread hangs under.

/// How many times to look around a focused event, or wait for progress in a thread.
private let seekLoads = 40

/// How many loads of older messages are tried before a room is opened at the message instead.
private let seekLoadsAtHand = 2

/// A conversation that is opened for one of its messages: `RoomView`, told which message to
/// go to, and made anew when the room is to be opened at that message or as it goes on.
struct FoundRoom: View {
    let session: Session
    let roomId: String
    /// Called when the room is no longer there to show: it was left.
    let close: () -> Void
    /// How a page over the conversation is pushed, where its stack takes it as a value of its
    /// path (RoomsView.swift, `RoomPage`).
    let pages: ((RoomPage) -> Void)?

    /// The message the room is opened at; none for the room as it goes on.
    @State private var at: String?
    /// The room as it goes on, open for as long as this is: also while a part of it around an
    /// older message is looked at, so that the way back to the latest is there at once, with
    /// what was loaded and what came meanwhile. (It was closed for that part, and opened anew
    /// on the way back: seconds, every time.)
    @State private var live = Conversation()
    /// The message to go to, by its event ID: the one the room was opened for, or one the
    /// reader asked for from the conversation since (a day gone to, the line above what is
    /// new: ConversationFurniture.swift). None once they came back to the latest from it: it
    /// is not gone to once more.
    @State private var wanted: String?
    /// What holds for the whole of this stay in the room, whichever part of it is open.
    @State private var stay: RoomStay
    /// Whether it is known yet where the message the room was opened for was said: in the
    /// room's own conversation, or in a thread (asked first, as on Android).
    @State private var placed: Bool
    /// The thread the message was said in, shown over the conversation with it marked.
    @State private var thread: OpenThread?
    /// Whether what is gone to is a message asked for, which is marked; or a place (a day, the
    /// line above what is new), which is only brought into view.
    @State private var marking = true

    /// With `sought`, the room is opened for that message; without, as any room is, and
    /// the reader may ask for a message from there.
    ///
    /// Opened over the room's own conversation, it goes on from which pinned message that
    /// showed (`pinWalk`).
    init(session: Session, roomId: String, sought: String? = nil, pinWalk: PinWalk? = nil, close: @escaping () -> Void = {},
         pages: ((RoomPage) -> Void)? = nil) {
        self.session = session
        self.roomId = roomId
        self.close = close
        self.pages = pages
        _wanted = State(initialValue: sought)
        _placed = State(initialValue: sought == nil)
        _stay = State(initialValue: RoomStay(pinWalk: pinWalk ?? PinWalk()))
    }

    var body: some View {
        if placed {
            RoomView(session: session, roomId: roomId, sought: wanted, marking: marking, at: at,
                     conversation: at == nil ? live : nil, close: close, pages: pages,
                     onPlace: { place in
                         stay.inOlderPart = true
                         marking = false
                         wanted = place
                         at = place
                     }) { event in
                stay.inOlderPart = event != nil
                if event == nil { marking = true }
                wanted = event
                at = event
            }
            .environment(\.roomStay, stay)
            // (A conversation of its own for each: nothing of the one is left in the other.)
            .id(at)
            .navigationDestination(item: $thread) { ThreadView(session: session, roomId: roomId, thread: $0) }
        } else {
            // Which of the two it is, is asked first (as on Android): a moment, as a rule. A
            // message said in a thread is gone to in the thread, over the conversation, which
            // goes to the message the thread hangs under.
            Color.clear
                .overlay(alignment: .top) { LookingForMessage() }
                .task {
                    if let sought = wanted,
                       let under = try? await session.client.threadOf(roomId: roomId, eventId: sought),
                       under != sought {
                        thread = OpenThread(under: under, sought: sought)
                        wanted = under
                    }
                    placed = true
                }
        }
    }
}

/// Goes to the message `wanted` of an open conversation: older messages are loaded until it
/// is among them, then it is brought into view and, `marking`, marked: until the reader moves
/// away from it (`View.found`), as on Android and the web. While that takes, `looking` says
/// so: in a long conversation it is a few seconds, which should not look like nothing
/// happening. A message that is not found is `missing`. `fits` is whether all of the
/// conversation is in sight (`AllInSight`). Not `marking`, it is a place (a day) that is gone to.
@MainActor
func goTo(_ wanted: String, in conversation: Conversation, around: Bool, inThread: Bool = false, _ scroller: ScrollViewProxy, fits: Binding<Bool>,
          looking: Binding<Bool>, marked: Binding<String?>, marking: Bool = true, furniture: Furniture? = nil, missing: () -> Void) async {
    // (Older messages do not wait for a finger that moves the conversation meanwhile.)
    conversation.seeking = true
    defer { conversation.seeking = false }
    func item() -> String? { conversation.items.first { $0.message?.eventId == wanted }?.id }
    func pause() async { try? await Task.sleep(for: .milliseconds(100)) }
    // The room could not be opened: that is said, and there is nothing to look through.
    guard conversation.failed == nil else {
        looking.wrappedValue = false
        return
    }
    // What a load brought shows a moment later, as does what the room was opened with.
    for _ in 0..<3 where item() == nil { await pause() }
    let neededOlder = item() == nil
    var remaining = around || inThread ? seekLoads : seekLoadsAtHand
    while item() == nil && !conversation.atStart && remaining > 0 && !Task.isCancelled {
        let count = conversation.items.count
        await conversation.older()
        await pause()
        if inThread && conversation.olderFailed { break }
        // A known member of this thread can be many pages back. Continue while pages arrive.
        remaining = inThread && conversation.items.count > count ? seekLoads : remaining - 1
    }
    // The start of a room can be told a moment before the messages up to it are there.
    var waited = 0
    while item() == nil && waited < (conversation.atStart ? 15 : 3) && !Task.isCancelled {
        await pause()
        waited += 1
    }
    guard !Task.isCancelled else { return }
    guard let found = item() else {
        looking.wrappedValue = false
        missing()
        return
    }
    // (Once it is laid out.) A third of the way up from the foot, with what follows it below;
    // where all of the conversation is in sight, it is in sight already, and stays where it
    // is. (SwiftUI holds a conversation shorter than the screen at the foot with an inset
    // above it, and a scroll to a message there counted that inset twice: the conversation
    // went down out of sight, a thread's three messages below the box: `AllInSight`.)
    if let change = conversation.items.first(where: { $0.id == found }) { conversation.changes.reveal(change) }
    await pause()
    // Drop the previous reading position once we explicitly jump to a new one. The
    // correction for a prepended page must not move this destination off screen.
    conversation.grewAbove = nil
    let anchor = UnitPoint(x: 0.5, y: 0.67)
    if !fits.wrappedValue { scroller.scrollTo(found, anchor: anchor) }
    // Found only once it is in view, as on Android: until then, in a part of the room, its
    // foot is in sight, and newer messages fetched there (`NewerMessages`) would keep the
    // reader at the foot, away from the message. (A moment for iOS to tell that the foot is
    // out of sight now.)
    try? await Task.sleep(for: .milliseconds(300))
    looking.wrappedValue = false
    if #available(iOS 18.0, *), inThread, neededOlder, let furniture {
        // A lazy stack adjusts its estimates as it lays out the newly loaded rows.
        // Correct the first scroll if it landed beside the original, then mark the settled row.
        var settled = 0
        for check in 1...20 {
            guard !Task.isCancelled else { return }
            await pause()
            let visible = furniture.inSight.contains(found)
            settled = visible && !furniture.goes ? settled + 1 : 0
            if settled == 3 { break }
            if !visible && !furniture.goes && check.isMultiple(of: 5) { scroller.scrollTo(found, anchor: anchor) }
        }
    }
    guard !Task.isCancelled else { return }
    guard marking else { return }
    marked.wrappedValue = wanted
    // (Said, as the web's and Android's say it: the message itself says so too, MessageView.)
    UIAccessibility.post(notification: .announcement, argument: t("Linked message"))
}

/// Whether all of a conversation is in sight: it is no taller than what its scroll view
/// shows (told from iOS 18 on; before that it is taken not to be, and a message gone to is
/// scrolled to as ever).
struct AllInSight: ViewModifier {
    @Binding var fits: Bool

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content.onScrollGeometryChange(for: Bool.self) { geometry in
                geometry.contentSize.height <= geometry.containerSize.height
            } action: { _, now in fits = now }
        } else {
            content
        }
    }
}

/// Said over a conversation while a message is looked for in it.
struct LookingForMessage: View {
    var body: some View {
        HStack(spacing: Space.s) {
            ProgressView()
            Text(t("Looking for the message…")).font(.labelLarge)
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
        .background(.regularMaterial, in: Capsule())
        .elevation(.raised)
        .padding(.top, Space.s)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("looking")
    }
}

/// In place of the box, in a part of the room around an older message: nothing is written
/// from there, and the way back to the latest is here.
struct OlderPart: View {
    let toLatest: () -> Void

    var body: some View {
        // (A banner in the box's place, its way back filled: Banner.swift.)
        Banner(tone: .info, text: t("You are looking at older messages."), symbol: "clock.arrow.circlepath", placement: .foot,
               id: "older-part", actions: [BannerAction(title: t("Back to the latest"), id: "to-latest", main: true, act: toLatest)])
            .transition(.bar(.bottom), taking: Motion.medium)
    }
}

/// At the foot of a part of the room around an older message: while it is in sight, newer
/// messages are fetched, once the message that was asked for has been shown (`ready`). They
/// come in below what the reader sees, who stays where they were. At the latest, the room
/// as it goes on takes over (`latest`).
struct NewerMessages: View {
    let conversation: Conversation
    let ready: Bool
    let scroller: ScrollViewProxy
    let latest: () -> Void
    @State private var inSight = false
    /// Whether newer messages are being fetched: what comes in below then is theirs.
    @State private var fetching = false

    var body: some View {
        ProgressView()
            .padding()
            // (Not beside the spinner of a conversation that is opening: one loader.)
            .opacity(conversation.opening && conversation.isEmpty ? 0 : 1)
            // In sight: within what the scroll view shows, not only laid out ahead of it by the
            // lazy stack, which a message a few rows above the foot would have it be.
            .onGeometryChange(for: Bool.self) { proxy in
                // (The scroll view's bounds, in the spinner's own space.)
                proxy.bounds(of: .scrollView)?.intersects(CGRect(origin: .zero, size: proxy.size)) ?? false
            } action: { inSight = $0 }
            .onDisappear { inSight = false }
            .task(id: inSight && ready) {
                guard inSight, ready else { return }
                while !Task.isCancelled {
                    fetching = true
                    let reached = await conversation.newer()
                    // (What was fetched shows a moment later.)
                    try? await Task.sleep(for: .milliseconds(300))
                    fetching = false
                    if reached == true {
                        latest()
                        return
                    }
                    // Not for ever at once, where the server cannot be asked.
                    if reached == nil { try? await Task.sleep(for: .seconds(3)) }
                }
            }
            .onChange(of: conversation.lastId) { was, _ in
                // The message that was the last stays where it was, at the foot of what is
                // in sight: the list would keep to its end, and run on to the latest. (Not
                // when the reader is elsewhere by now, gone to the message asked for: that
                // would take them from it, to the foot again.)
                if fetching, inSight, let was {
                    scroller.scrollTo(conversation.changes.row(of: was, in: conversation.items), anchor: .bottom)
                }
            }
    }
}

extension View {
    /// Marks a message that a link, a search or what is pinned has led to, on the colour
    /// Android has for it, as its ground itself (MessageView), as Android has a message of the
    /// conversation. `away` is called once the reader has scrolled it out of sight
    /// (`LeavesSight`), which takes the mark off (as does writing: RoomView).
    func found(_ marked: Bool, away: @escaping () -> Void = {}) -> some View {
        environment(\.foundHere, marked)
            .modifier(LeavesSight(marked: marked, away: away))
    }
}

/// Tells when a marked message, once in sight, is in sight no more: within what the scroll
/// view shows, as `NewerMessages` tells it, or gone from the lazy stack altogether. Only once
/// the reader has moved the conversation since it was marked, where iOS tells that (from
/// iOS 18 on: `Furniture.moving`). Older messages put above it can push it out of sight for
/// a moment, until the place read is held again (`HoldsThePlaceRead`). The spinner over the
/// messages asks for them as soon as a message is reached. That took the mark off a message
/// just gone to, and it was back in sight unmarked a moment later (MessageActionTests' links,
/// on a busy Mac, against either lab server, 8 December 2026).
private struct LeavesSight: ViewModifier {
    let marked: Bool
    let away: () -> Void
    @Environment(Furniture.self) private var furniture: Furniture?
    /// Whether it is in sight now; and whether it has been since it was marked (it is marked
    /// once it is).
    @State private var inSight = false
    @State private var seen = false
    /// Whether the reader has moved the conversation since it was marked.
    @State private var moved = false

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: Bool.self) { proxy in
                proxy.bounds(of: .scrollView)?.intersects(CGRect(origin: .zero, size: proxy.size)) ?? true
            } action: { now in
                inSight = now
                if now {
                    if marked { seen = true }
                } else if marked && seen {
                    left()
                }
            }
            .onChange(of: marked) { _, now in
                seen = now && inSight
                moved = false
            }
            // (From the start too: a row the lazy stack lays out anew, as the reader's finger
            // brings it back, is moved from the first.)
            .onChange(of: furniture?.moving == true, initial: true) { _, now in
                if now && marked { moved = true }
            }
            .onDisappear { if marked && seen { left() } }
    }

    /// It is out of sight: the mark goes if the reader took it there.
    private func left() {
        if #available(iOS 18.0, *), furniture != nil, !moved {
            NSLog("smaltino: a marked message went out of sight while the reader did not move the conversation; it stays marked")
            return
        }
        away()
    }
}

/// What a message gone to says of itself first, to VoiceOver, among what the message says
/// (MessageView): "Linked message", as on the web and Android. Nothing is seen of it.
struct FoundSaid: View {
    var body: some View {
        Color.clear
            .frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(t("Linked message"))
            .accessibilityIdentifier("linked")
    }
}

private struct FoundHereKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// Whether the message shown here is the one a link, a search or what is pinned led to, and the reader is still there.
    var foundHere: Bool {
        get { self[FoundHereKey.self] }
        set { self[FoundHereKey.self] = newValue }
    }
}
