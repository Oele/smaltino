import Observation
import SwiftUI

// A conversation's own furniture, around its messages: the day of what is at the top while
// the reader moves through days gone by, the way from a day's line to another day, the
// button that leads up to the line above what is new, where the reader left the
// conversation (told to the core, which puts that line there), the button in the corner that
// leads back down to the latest, the effects played over the messages, the bar that says
// one's place is shared here, and the forms for a poll and a place from the "+" beside the
// box. As on Android (ui/Room.kt, `Messages`) and the web.
//
// RoomView hands its conversation to `ConversationFurniture` and knows no more of it.

/// The room whose conversation is shown, for what is drawn deep inside one of its
/// messages: a link's card asks the homeserver about it, a place's map depends on it.
struct ConversationRoom: Equatable {
    var id = ""
    /// Whether it is encrypted (as one is taken to be until known otherwise).
    var sealed = true
}

private struct ConversationRoomKey: EnvironmentKey {
    static let defaultValue = ConversationRoom()
}

extension EnvironmentValues {
    var conversationRoom: ConversationRoom {
        get { self[ConversationRoomKey.self] }
        set { self[ConversationRoomKey.self] = newValue }
    }
}

/// What the "+" beside the box makes besides files: a poll, or a place.
enum Making: String, CaseIterable, Identifiable {
    case poll, location

    var id: String { rawValue }

    var title: String {
        switch self {
        case .poll: t("Poll")
        case .location: t("Location")
        }
    }

    var symbol: String {
        switch self {
        case .poll: "chart.bar"
        case .location: "mappin.and.ellipse"
        }
    }
}

/// The moment it is, as the days of a conversation are told by.
enum Days {
    #if DEBUG
    /// For the tests, which cannot wait for midnight: started with `--a-day-later`, the app
    /// takes it to be a day later than it is, and what was said today was said yesterday.
    private static let later = ProcessInfo.processInfo.arguments.contains("--a-day-later")
    #endif

    static var now: Date {
        #if DEBUG
        if later { return Date().addingTimeInterval(24 * 60 * 60) }
        #endif
        return Date()
    }

    /// The words for the day of `timestamp` (milliseconds), over the conversation.
    static func label(_ timestamp: UInt64) -> String {
        #if DEBUG
        // ("Yesterday" is told from the device's own clock otherwise.)
        if later {
            let calendar = Calendar.current
            let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: date(timestamp)), to: calendar.startOfDay(for: now)).day
            if days == 1 { return t("Yesterday") }
        }
        #endif
        return dayLabel(timestamp, now: now)
    }

    /// The start of the day `daysBack` days before today, and `monthsBack` months, here: in
    /// milliseconds.
    static func start(daysBack: Int = 0, monthsBack: Int = 0) -> UInt64 {
        let calendar = Calendar.current
        var day = calendar.startOfDay(for: now)
        day = calendar.date(byAdding: .day, value: -daysBack, to: day) ?? day
        day = calendar.date(byAdding: .month, value: -monthsBack, to: day) ?? day
        return UInt64(max(0, day.timeIntervalSince1970 * 1000))
    }
}

extension Conversation {
    /// Asks something of the open room for one of its messages (a vote, the end of a
    /// poll); what goes wrong is said above the conversation.
    func ask(_ work: (Timeline) async throws -> Void) async {
        guard let timeline else { return }
        do {
            try await work(timeline)
        } catch {
            tell(said(error))
        }
    }

    /// The last of its messages that the server has, by event ID: up to where it was read
    /// when it is left.
    var lastWithServer: String? {
        items.last { $0.message?.eventId != nil }?.message?.eventId
    }
}

/// One stay in a room, over the parts of it that are opened in turn (`FoundRoom`): the room
/// as it goes on, and a part of it around an older message.
final class RoomStay {
    /// Whether the reader is going to an older part of the room, or is in one: that is not
    /// leaving the conversation, and what they had read up to stays as it was noted.
    var inOlderPart = false
    /// Which of the pinned messages the bar over the conversation shows.
    let pinWalk: PinWalk

    init(pinWalk: PinWalk) { self.pinWalk = pinWalk }
}

private struct RoomStayKey: EnvironmentKey {
    static let defaultValue: RoomStay? = nil
}

extension EnvironmentValues {
    var roomStay: RoomStay? {
        get { self[RoomStayKey.self] }
        set { self[RoomStayKey.self] = newValue }
    }
}

/// What the furniture of one conversation knows, for the parts of it that stand among the
/// messages (a day's line, the line above what is new).
@Observable @MainActor
final class Furniture {
    /// Whether the line above what is new has been on screen: what is under it was seen then.
    private(set) var seenLine = false
    /// Whether the line above what is new is on screen now, half of it at least.
    private(set) var lineInSight = false
    /// Whether the conversation has been laid out, at its latest message: before that, what
    /// is said to be in sight may be what stood there for a moment as it was laid out.
    private(set) var settled = false
    /// The message under the line above what is new now, and the one under it when that line was
    /// seen, by their event IDs.
    @ObservationIgnored var underLine: (() -> String?)?
    @ObservationIgnored private var seenUnder: String?
    /// Goes to the room's first message from a moment on (milliseconds), for a day's line;
    /// with none, has a day chosen first.
    @ObservationIgnored var toDate: ((UInt64?) -> Void)?
    /// The items in sight, by their IDs (told from iOS 18 on).
    var inSight: [String] = []
    /// Whether the reader is moving the conversation with a finger, or it still moves from that.
    var moving = false
    /// Whether the conversation moves at all: so, or on its way to a message it is taken to
    /// (told from iOS 18 on; only looked at, by `AsksForOlder`).
    @ObservationIgnored var goes = false
    /// Whether the reader has moved up from the end by more than a little (`awayFromEnd`):
    /// then a button in the corner leads back down (`ToLatest`).
    var away = false

    func sight(ofLine inSight: Bool) {
        if lineInSight != inSight { lineInSight = inSight }
        if inSight { saw() }
    }

    func settle() {
        settled = true
        if lineInSight { saw() }
    }

    private func saw() {
        guard settled else { return }
        seenUnder = underLine?()
        if !seenLine { seenLine = true }
    }

    /// The line stands over another message than it did, `message`. The reader left the
    /// conversation without closing it (the app was put away with it open): the line they come
    /// back to is a new one, not yet seen.
    func line(over message: String?) {
        guard let message, message != seenUnder, seenLine else { return }
        seenLine = false
        // (In sight where it stands now too, it is seen: nothing else tells that.)
        Task {
            try? await Task.sleep(for: .milliseconds(700))
            if lineInSight { saw() }
        }
    }

    /// The reader left the conversation without closing it, and the server has that now. On a
    /// slow connection that is long after they came back: by then they may have seen the line
    /// where it is, and it may have gone up out of sight. So which line was seen goes by the
    /// message under it (`line`), and by this only where there is no line.
    func leftAgain() {
        if underLine?() == nil { seenLine = false }
    }
}

/// Around the messages of a conversation: see the top of this file.
struct ConversationFurniture: ViewModifier {
    let session: Session
    let roomId: String
    let conversation: Conversation
    /// Whether this is a part of the room around an older message, not the room as it goes on.
    let around: Bool
    /// Whether a message is being looked for: that is said where the buttons here stand.
    let looking: Bool
    let scroller: ScrollViewProxy
    /// What is being made from the "+" beside the box.
    @Binding var making: Making?
    let replyTo: String?
    /// Called when a poll or a place was sent: the reader is brought to the latest.
    let sent: (String?) -> Void
    /// The room's pinned messages and the conversation's toast.
    let work: MessageWork
    /// Opens the room at a message that is not among those at hand.
    let onAt: (String?) -> Void

    @State private var furniture = Furniture()
    @Environment(\.scenePhase) private var phase
    @Environment(\.roomStay) private var stay
    /// (Where the conversation is not part of a stay in the room.)
    @State private var pinWalk = PinWalk()
    @Environment(\.dynamicTypeSize) private var size
    /// Whether the system is asked for less motion: the ways to the line above what is new and
    /// to a day then lead there at once.
    @Environment(\.accessibilityReduceMotion) private var reduced
    /// Where the reader left the room the last time, by event ID; it need not be loaded.
    @State private var leftAt: String?
    /// Up to where the room was told to be read, when it was last left from here.
    @State private var noted: String?
    /// The day of what is at the top, and whether it shows.
    @State private var topDay: UInt64?
    @State private var dayShown = false
    @State private var hiding: Task<Void, Never>?
    /// Whether a day is being chosen to go to.
    @State private var choosingDay = false
    @State private var day = Days.now
    /// The effect that plays over the messages.
    @State private var playing: Playing?

    private var room: RoomSummary? { session.watch(roomId).room }

    func body(content: Content) -> some View {
        messages(content)
            // Keep the day and unread button below the pin bar, even when it arrives
            // after the conversation opens or grows with the size of the text.
            .safeAreaInset(edge: .top, spacing: 0) {
                let walk = stay?.pinWalk ?? pinWalk
                BarOf(.top, work.pins.flatMap { walk.next(in: $0) == nil ? nil : $0 }) { pins in
                    PinnedBar(pins: pins, walk: walk, go: { work.go(to: $0) }, viewAll: { work.showingPinned = true })
                }
            }
            .safeAreaInset(edge: .top, spacing: 0) { SharingHereBar(session: session, roomId: roomId) }
            .task(id: conversation.isEmpty) {
                guard !conversation.isEmpty else { return }
                // (What it holds can be told a moment before the room itself is at hand.)
                for _ in 0..<50 where conversation.timeline == nil { try? await Task.sleep(for: .milliseconds(100)) }
                leftAt = conversation.timeline?.leftAt()
                // (Once it is laid out, at its latest message.)
                try? await Task.sleep(for: .milliseconds(700))
                if !Task.isCancelled { furniture.settle() }
            }
            .task { await LiveSharing.shared.follow(session) }
            .onChange(of: conversation.underLine) { furniture.line(over: conversation.underLine) }
            .onAppear {
                furniture.underLine = { [weak conversation] in conversation?.underLine }
                furniture.toDate = { from in
                    if let from {
                        go(from: from)
                    } else {
                        day = Days.now
                        choosingDay = true
                    }
                }
            }
            .onChange(of: furniture.inSight) { if furniture.moving { showDay() } }
            .onChange(of: furniture.moving) { _, moving in
                if moving { showDay() } else { hideDaySoon() }
            }
            .onChange(of: conversation.newest) { before, _ in play(after: before) }
            // Where the reading stopped is noted as the conversation is left, and when the
            // app is put away, which is leaving it too as far as reading goes.
            .onDisappear { left() }
            .onChange(of: phase) { was, now in
                if was == .active { left() }
                if now == .active { Task { await LiveSharing.shared.cameBack() } }
            }
            .sheet(isPresented: $choosingDay) {
                DayToGoTo(day: $day) { go(from: UInt64(max(0, Calendar.current.startOfDay(for: day).timeIntervalSince1970 * 1000))) }
            }
            .sheet(item: $making) { kind in
                switch kind {
                case .poll: PollSheet(conversation: conversation, replyTo: replyTo) { sent(replyTo) }
                case .location: PlaceSheet(session: session, roomId: roomId, conversation: conversation, replyTo: replyTo) { sent(replyTo) }
                }
            }
    }

    /// The way up can stay in sight after the day fades. Keep the messages
    /// clear of it even at ordinary sizes, where it floats on the conversation's
    /// own ground. Keep the same scroll view as the button comes and goes.
    private func messages(_ content: Content) -> some View {
        VStack(spacing: 0) {
            if !looking {
                UnreadAbove(conversation: conversation, furniture: furniture, leftAt: $leftAt, around: around,
                            fullWidth: size.isAccessibilitySize, go: toUnread)
                    .zIndex(1)
            }
            content
                .modifier(ScrollWatched(furniture: furniture, conversation: conversation))
                .modifier(SeesWhatComes(furniture: furniture, conversation: conversation, around: around))
                .environment(furniture)
                .environment(conversation)
                .environment(\.conversationRoom, ConversationRoom(id: roomId, sealed: room?.isEncrypted ?? true))
                .overlay { EffectLayer(playing: playing) { playing = nil } }
                .overlay(alignment: .top) { over }
        }
        .background(InChat.surface, ignoresSafeAreaEdges: [])
    }

    /// The day fades in below the way to what is new, without moving the messages.
    @ViewBuilder private var over: some View {
        VStack(spacing: Space.s) {
            if dayShown, let topDay {
                // (In the role of a chip's words, as Android's day chip: as high as a chip, by
                // its height, the words in its middle.) It fades in and out as the web's does,
                // and comes and goes at once where the system is asked for less motion, as there
                // (on Android, as the system's animations go).
                Text(Days.label(topDay))
                    .font(.labelLarge)
                    .padding(.horizontal, Space.l)
                    .frame(minHeight: MessageMeasure.dayChip)
                    .background(.regularMaterial, in: Capsule())
                    .elevation(.raised)
                    .transition(.opacity, taking: Motion.medium)
                    .accessibilityIdentifier("day-chip")
            }
            #if DEBUG
            // For the tests, which cannot catch an effect while it moves: those played, in turn.
            if Effects.told {
                Color.clear.frame(width: 1, height: 1)
                    .accessibilityElement()
                    .accessibilityLabel(Effects.played.joined(separator: ","))
                    .accessibilityIdentifier("effects-played")
            }
            #endif
        }
        .padding(.top, Space.s)
    }

    // MARK: The line above what is new

    /// Leads up to the line above what is new; or, where the place the reader left at is
    /// further back than what is loaded, opens the room there.
    private func toUnread() {
        if let line = conversation.newLine {
            // A third of the way down from the top, with what is new under it.
            withAnimation(reduced ? nil : .default) { scroller.scrollTo(line, anchor: UnitPoint(x: 0.5, y: 0.33)) }
        } else if let leftAt {
            onAt(leftAt)
        }
    }

    /// Notes that the conversation was read up to its last message, and is being left: the
    /// line above what is new stands after that message when the reader comes back. A look
    /// at an older part of the room moves nothing, and going to one is not leaving: the
    /// line is to stand where it stood when the reader gets there.
    private func left() {
        guard !around, stay?.inOlderPart != true, let timeline = conversation.timeline,
              let last = conversation.lastWithServer, last != noted else { return }
        noted = last
        Task {
            // (Not told: then the server has the place they left before.)
            guard (try? await timeline.markLeftAt(eventId: last)) != nil else { return }
            // Put away with the conversation open, it is come back to: what is new begins
            // where it was left now, and the way to it leads there, as in a conversation
            // opened anew.
            let now = timeline.leftAt()
            if now != leftAt {
                leftAt = now
                furniture.leftAgain()
            }
        }
    }

    // MARK: Days

    /// The day of what is at the top of the view, today too, where the reader is not at the
    /// latest message; none where that day's own line is at the top.
    private func dayAtTop() -> UInt64? {
        let items = conversation.items
        let inSight = Set(furniture.inSight.map(RoomChanges.item))
        guard let last = items.last, !furniture.inSight.contains(conversation.changes.row(of: last.id, in: items)),
              let top = items.firstIndex(where: { inSight.contains($0.id) }) else { return nil }
        if case .dateDivider = items[top] { return nil }
        // (A line that is not a message belongs to the day of what comes under it.)
        for item in items[top...] {
            if let message = item.message { return message.timestamp }
            if case let .dateDivider(_, timestamp) = item { return timestamp }
        }
        return nil
    }

    /// Shows the day of what is at the top while the reader moves: "Today" as well, over what
    /// was said today, where nothing looked the same as its not working.
    private func showDay() {
        hiding?.cancel()
        let day = dayAtTop()
        if let day { topDay = day }
        dayShown = day != nil
    }

    /// It goes again a moment after the reader stops.
    private func hideDaySoon() {
        hiding?.cancel()
        hiding = Task {
            try? await Task.sleep(for: .milliseconds(1500))
            guard !Task.isCancelled else { return }
            dayShown = false
        }
    }

    /// Goes to the room's first message at or after `from` (milliseconds): among those at
    /// hand it is brought into view, else the room is opened at it.
    private func go(from: UInt64) {
        Task {
            do {
                guard let found = try await session.client.eventAt(roomId: roomId, timestamp: from) else {
                    work.tell(t("Nothing was said from then on."))
                    return
                }
                if let atHand = conversation.items.first(where: { $0.message?.eventId == found }) {
                    // (A change of the room among others in one line: open, and laid out.)
                    if conversation.changes.row(of: atHand.id, in: conversation.items) != atHand.id {
                        conversation.changes.reveal(atHand)
                        try await Task.sleep(for: .milliseconds(100))
                    }
                    withAnimation(reduced ? nil : .default) { scroller.scrollTo(atHand.id, anchor: UnitPoint(x: 0.5, y: 0.2)) }
                } else {
                    onAt(found)
                }
            } catch {
                work.tell(said(error))
            }
        }
    }

    // MARK: Effects

    /// A message that arrives while the conversation is open, or is sent from here, and
    /// asks for an effect plays it over the messages: once, and only if it is new, not one
    /// that was there when the conversation was opened or that is loaded from further back.
    private func play(after before: String?) {
        guard let before, !around else { return }
        let events = conversation.items.filter { $0.message != nil }
        guard let at = events.firstIndex(where: { $0.id == before }) else { return }
        let now = Date().timeIntervalSince1970 * 1000
        let asked = events[(at + 1)...].last { item in
            guard item.effect != nil, let message = item.message else { return false }
            return now - Double(message.timestamp) < Effects.fresh
        }?.effect
        if let asked, Effects.wanted { playing = Playing(effect: asked) }
    }
}

/// Above the messages, where what is new begins further up than what is on
/// screen: the way up to it. A view of its own, which reads the conversation's items: the
/// furniture around it is not evaluated again at every change to them.
private struct UnreadAbove: View {
    let conversation: Conversation
    let furniture: Furniture
    /// Where the reader left the room the last time, by event ID; it need not be loaded. It moves
    /// with what they see come in (`SeesWhatComes`), which the core does not say here: where it is
    /// not among the messages at hand, the core is asked for it once more.
    @Binding var leftAt: String?
    /// The place the core said once more then: it lies further back than what is loaded.
    @State private var far: String?
    /// Whether this is a part of the room around an older message.
    let around: Bool
    /// At accessibility sizes the button takes the full width of the conversation.
    let fullWidth: Bool
    /// Leads up to what is new.
    let go: () -> Void

    /// With much that is new, the place the reader left at is further back than what is
    /// loaded: the core puts no line then, and all the more reason for the button. (As on
    /// Android, which looks for it among the events that are not drawn too; those are
    /// gone from here, but where one of them is the place, the core's line stands after it.)
    private var notLoaded: Bool { lost != nil && lost == far }

    /// The place the reader left at, where it is not among the messages at hand.
    private var lost: String? {
        guard let leftAt, !around, !conversation.isEmpty, conversation.newLine == nil,
              !conversation.items.contains(where: { $0.message?.eventId == leftAt }) else { return nil }
        return leftAt
    }

    /// Whether the line above what is new lies further up than what is on screen (where
    /// iOS does not tell what is on screen, it is taken to: a conversation opens at its end).
    private var lineAbove: Bool {
        guard let line = conversation.newLine else { return false }
        let items = conversation.items
        let inSight = Set(furniture.inSight.map(RoomChanges.item))
        guard let top = items.firstIndex(where: { inSight.contains($0.id) }),
              let at = items.firstIndex(where: { $0.id == line }) else { return true }
        return at < top
    }

    /// Whether what is new begins further up than what is on screen. Once the line above
    /// it has been on screen, what is under it has been seen: the button is not offered
    /// again as the conversation moves on. Also where the place is no longer loaded then:
    /// at a sync answer that says "limited" the SDK lets go of all but the latest messages
    /// (full_rooms.rs in the core), and the button then led up to what had been read
    /// (2 December 2026).
    private var unreadAbove: Bool {
        furniture.settled && !furniture.seenLine && (notLoaded || lineAbove)
    }

    /// Whether the button was offered, and stays until the line has been seen.
    ///
    /// The button stands above the messages and takes their room, so the scroll view grows
    /// and shrinks as it comes and goes. It came and went by `lineAbove`, which reads the
    /// items iOS says are in sight by a twentieth of them; the line counts as seen by half
    /// of it. On the way up after a touch, a twentieth of the line in sight took the button
    /// away, the scroll view grew, held places and lazily laid out messages moved, the line
    /// fell out of sight, and the button came back, within one pass of layout: iOS stopped
    /// the app for the loop (UnreadAwayTests, 18 December 2026). Offered, the button now
    /// goes only when the line has been seen (half of it in sight, `seenLine`, kept), when
    /// half of it is in sight, or when there is no line or place to lead to: none of which a
    /// change of the scroll view's size undoes. So it comes and goes once each at most,
    /// between two looks at the line.
    @State private var offered = false

    /// Whether there is something to lead up to, wherever it is.
    private var somewhere: Bool { notLoaded || conversation.newLine != nil }

    var body: some View {
        // (A stack, which stands while it is empty: the changes below are heard while the
        // button is away too, which modifiers on an empty Group would not be.)
        VStack(spacing: 0) {
            if offered && somewhere && furniture.settled && !furniture.seenLine && !furniture.lineInSight {
                button
            }
        }
        .task(id: lost) {
            guard let lost, let timeline = conversation.timeline else { return }
            let now = timeline.leftAt()
            if now != lost {
                leftAt = now
            } else if !conversation.holds(eventId: lost) {
                far = lost
            }
        }
        .onChange(of: unreadAbove, initial: true) { _, wanted in
            if wanted { offered = true }
        }
        .onChange(of: furniture.seenLine) { _, seen in
            if seen { offered = false }
        }
        // (A line of its own somewhere else, as when the conversation was left again: asked anew.)
        .onChange(of: conversation.newLine) { offered = unreadAbove }
    }

    @ViewBuilder private var button: some View {
        // (A drawing of an arrow before the words, as on Android and the web: no glyph.)
        let words = t("Jump to first unread")
        let label = Label(words, systemImage: "arrow.up")
        Button(action: go) {
            // Wrap the words where they fit, with the whole name for VoiceOver and a
            // long press. One view at every size, not a ViewThatFits: that can keep
            // choosing again by its own size, and the audit finds swapped words cut off
            // (LargeText.swift).
            label
                .lineLimit(nil)
                .fixedSize(horizontal: false, vertical: true)
                .font(.labelLarge)
                .foregroundStyle(Theme.primary)
                .padding(.horizontal, Space.l)
                .padding(.vertical, fullWidth ? 0 : Space.s)
                .frame(maxWidth: fullWidth ? .infinity : nil, minHeight: fullWidth ? Touch.least : nil)
                .touchArea()
        }
        .buttonStyle(.pressed)
        .background {
            if fullWidth {
                InChat.surface.overlay(alignment: .bottom) { Divider() }
            } else {
                Capsule().fill(.regularMaterial).elevation(.raised)
            }
        }
        .accessibilityLabel(words)
        .accessibilityShowsLargeContentViewer { label }
        .accessibilityIdentifier("jump-unread")
        // Leave room on both sides for the touch beyond the chip's drawing.
        .padding(.vertical, fullWidth ? 0 : Space.s)
        .transition(.identity)
    }
}

/// Tells the core while the reader has the end of the conversation before them with the app in
/// front: what comes in then is seen as it comes, and no line is drawn above it as new. One that
/// was there when they came stays. (From iOS 18 on, which says how far up they are: `away`.) As
/// on Android and the web.
private struct SeesWhatComes: ViewModifier {
    let furniture: Furniture
    let conversation: Conversation
    let around: Bool
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            let sees = !around && !furniture.away && phase == .active
            content
                .onChange(of: sees ? conversation.timeline.map(ObjectIdentifier.init) : nil) { tell(sees) }
                .onAppear { tell(sees) }
                .onDisappear { tell(false) }
        } else {
            content
        }
    }

    private func tell(_ sees: Bool) { conversation.timeline?.watching(watching: sees) }
}

/// How far from the end, in points, the reader is taken to have moved away from it (as on
/// the web, in its pixels).
private let awayFromEnd: CGFloat = 240

/// The height of the stack of messages kept true. The stack lays a change out twice: first
/// with its rows' heights guessed, then as they turned out to be. Where a second change came
/// just as the first was being laid out (a conversation's first page, and right after it the
/// older one, 50 ms apart), the second pass could be lost: the stack kept the height it had
/// guessed while its rows stood where they turned out to be, lower, the scroll view took
/// that height for its content, and the latest stood under the box (by 71 points, a card's
/// buttons there taking no touch, which went to the plus) or off the screen (by 213),
/// until something else had the conversation laid out again (MediaOfferTests, 3 times in
/// 31, 21 December 2026). So the stack ends in a mark of no height (`MessagesEnd`): where
/// the mark stands below the stack's end, the stack is laid out again, by a new identity
/// for the mark. A moment later only, for in an ordinary change the second pass follows the
/// first at once; and three times at most, until the two agree again.
///
/// Laid out again too where the stack's end is in sight and the mark was not put anywhere
/// since that end last moved. (Put somewhere else, it is on its way: the stack is still
/// being laid out, as a conversation opens, and laying it out anew then could only get in
/// the way.) As a conversation opened, SwiftUI could cut its layout short ("Geometry action
/// is cycling between duplicate values", in the log): the mark was not placed, and the rows
/// above what is in sight kept their guessed heights (content 1676 points high instead of
/// 1798). The rest of the layout then waited for whatever came next, which, on a screen
/// standing still, was the accessibility tree being read (VoiceOver, or a test), 1.6
/// seconds later: the conversation was moved past its end by 76 points and back, the rows
/// at the top of what was laid out went and came back in that one pass, and they were
/// missing from the tree from then on, drawn as they were, for as long as the conversation
/// stood (cy's joining and Bo's messages, LookAlikeTests, one opening in six, 23 December
/// 2026).
@MainActor @Observable
final class StackEnd {
    /// The identity of the mark at the stack's end, new for each time it is laid out again.
    private(set) var turn = 0
    @ObservationIgnored private var said: CGFloat = 0
    @ObservationIgnored private var inSight = false
    @ObservationIgnored private var placed: CGFloat = 0
    /// Whether the mark was put somewhere since the stack's end last moved.
    @ObservationIgnored private var followed = true
    @ObservationIgnored private var times = 0
    @ObservationIgnored private var looking = false

    /// Where the stack says it ends, as `Told`.
    struct Told: Equatable {
        /// Its frame's foot, in the scroll view's content.
        var end: CGFloat
        /// Whether that foot is in sight.
        var inSight: Bool
    }

    /// Where the stack says it ends.
    func stack(_ told: Told) {
        said = told.end
        inSight = told.inSight
        // (The mark may be told first, in the same pass.)
        if abs(placed - said) > 1 { followed = false }
        check()
    }

    /// Where the stack put the mark after its rows, in the same space.
    func mark(_ end: CGFloat) {
        placed = end
        followed = true
        check()
    }

    /// Whether the mark is not where the stack ends: below it, or, where that is in sight,
    /// not put anywhere since it moved.
    private var short: Bool { placed > said + 1 || (inSight && !followed) }

    private func check() {
        guard short else {
            times = 0
            return
        }
        guard !looking, times < 3 else { return }
        looking = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [self] in
            looking = false
            guard short else {
                times = 0
                return
            }
            times += 1
            turn += 1
        }
    }
}

/// The last of the stack of messages: a mark of no height where the stack put its end
/// (`StackEnd`). The stack's spacing before it is taken off the space under the stack.
struct MessagesEnd: View {
    let end: StackEnd

    var body: some View {
        Color.clear
            .frame(height: 0)
            .onGeometryChange(for: CGFloat.self) { $0.frame(in: .scrollView).minY } action: { end.mark($0) }
            .accessibilityHidden(true)
    }
}

/// On the stack of messages: iOS is to tell which of them are in sight (from iOS 18 on,
/// which is where `ScrollWatched` hears it). Before that, the foot of the stack tells how
/// far it is from the foot of what is on screen (`EndWatched`).
struct MessagesInSight: ViewModifier {
    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content.scrollTargetLayout()
        } else {
            content.overlay(alignment: .bottom) { EndWatched() }
        }
    }
}

/// Behind the stack of messages: finds the scroll view that iOS has around them, for the
/// conversation to ask it whether a finger rests on it (`Conversation.scroll`).
struct ScrollFound: UIViewRepresentable {
    let conversation: Conversation

    func makeUIView(context: Context) -> Finder {
        let finder = Finder()
        finder.isUserInteractionEnabled = false
        return finder
    }

    func updateUIView(_ finder: Finder, context: Context) {
        finder.conversation = conversation
        finder.find()
    }

    final class Finder: UIView {
        weak var conversation: Conversation?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            find()
        }

        func find() {
            guard window != nil else { return }
            var above = superview
            while let view = above, !(view is UIScrollView) { above = view.superview }
            conversation?.scroll = above as? UIScrollView
        }
    }
}

/// Where the messages of a conversation stand in the stack iOS lays them out in, as far as it
/// has laid them out: only those in sight and a few around them. Of the others it guesses how
/// high they are, and guesses again as it goes, so the height of all of it says where a message
/// stands only roughly. (Not observed: nothing is drawn by it.)
@MainActor
final class StackPlaces {
    /// The name of the stack's own space.
    static let stack = "messages"

    /// Where each was last told to stand, and after how many pages of older messages.
    private var told: [String: (top: CGFloat, page: Int)] = [:]
    /// Those that are laid out now.
    private var laid: Set<String> = []
    /// How often older messages came above.
    private var page = 0
    /// Where those that were laid out stood as older messages last came.
    private(set) var before: [String: CGFloat] = [:]
    /// Told of each that stands elsewhere than it did.
    var moved: ((String) -> Void)?

    func stands(_ id: String, at top: CGFloat) {
        told[id] = (top, page)
        moved?(id)
    }

    func laid(_ id: String, _ out: Bool) {
        if out { laid.insert(id) } else { laid.remove(id) }
    }

    /// Older messages are about to come above: keeps where all stand, those of `but` aside.
    func older(but: [String]) {
        before = told.filter { laid.contains($0.key) && !but.contains($0.key) }.mapValues(\.top)
        page += 1
    }

    /// Where the message stands since older ones last came, once iOS has laid it out again.
    func now(_ id: String) -> CGFloat? {
        told[id].flatMap { $0.page == page ? $0.top : nil }
    }
}

/// On a message in the stack: says where it stands there (`StackPlaces`). (In the stack's own
/// space, where nothing changes as the reader moves the conversation.)
struct StandsAt: ViewModifier {
    let id: String
    let standing: StackPlaces

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGFloat.self) { $0.frame(in: .named(StackPlaces.stack)).minY } action: { standing.stands(id, at: $0) }
            .onAppear { standing.laid(id, true) }
            .onDisappear { standing.laid(id, false) }
    }
}

/// On the scroll view of the messages: what the reader reads stays where it is as older
/// messages load above it. With `defaultScrollAnchor(.bottom)` alone the conversation follows
/// the latest at its end, and further up stands still for what comes below; but there it kept
/// its distance from the top, so each page of older messages moved what was read down by the
/// page's height. The spinner over them was then near again, and page after page took the
/// reader on toward the room's beginning in a moment (ConversationTests, 4 December 2026).
/// So where the content grew by what came above, and the reader is not at the end, the
/// conversation is moved down by as much (from iOS 18 on, which tells the scroll view's
/// measures and takes a place to go to; before it, as before).
///
/// (`scrollPosition(id:)` changed nothing: it keeps a message in sight, not in its place. And
/// a position that knows the messages' ids keeps the one it last knew in sight: after a way
/// down that went by `ScrollViewReader`, the next change of size took the reader back up to
/// it. So the position here knows no ids, only the place it is told to go to; and that place
/// is let go of once it has been gone to, for iOS went to it again too, at each later change
/// of size, as `PlaceHeld.letGo` says.)
struct HoldsThePlaceRead: ViewModifier {
    let conversation: Conversation

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content.modifier(PlaceHeld(conversation: conversation))
        } else {
            content
        }
    }
}

@available(iOS 18.0, *)
private struct PlaceHeld: ViewModifier {
    let conversation: Conversation
    @State private var position = ScrollPosition()
    @State private var place = Place()

    /// The place held. (Not observed: nothing is drawn by it.)
    private final class Place {
        /// How far the end of the messages lies below the top of what is in sight, while the
        /// place is held (`letGo`). What comes above changes nothing about that, however much
        /// of it there is, and in how many passes its height is known.
        var fromEnd: CGFloat?
        /// The topmost message wholly in sight, and how far below the top of that it stands:
        /// what the place is held by once iOS has laid it out where it stands now. (By the end
        /// alone, what is read stood 10 points off, one time in ten: what lies between, out of
        /// sight, is only guessed. ConversationTests, 25 December 2026.)
        var row: (id: String, below: CGFloat)?
        var since = Date.distantPast
        /// How many times a place was held or let go of: only the last one is gone to again.
        var times = 0
        /// How high the content is.
        var high: CGFloat = 0
        /// The measures last told of.
        var told: Measures?
    }

    /// What is measured of the scroll view: how high its content is, how far down it is
    /// scrolled (as `scrollTo(y:)` counts it), and how far its end lies below what is in sight.
    struct Measures: Equatable {
        var high: CGFloat
        var down: CGFloat
        var toEnd: CGFloat
    }

    func body(content: Content) -> some View {
        content
            .scrollPosition($position)
            .onScrollGeometryChange(for: Measures.self) { geometry in
                Measures(high: geometry.contentSize.height, down: geometry.contentOffset.y + geometry.contentInsets.top,
                         toEnd: geometry.contentSize.height + geometry.contentInsets.bottom - geometry.visibleRect.maxY)
            } action: { before, now in
                // (What was told last, not what was measured last: iOS tells of a change once
                // in a frame, so where the height changed twice in one, the second was told as
                // no change, and what was read stood 45 points off until the place was gone to
                // again, 0.15 seconds later. ConversationTests, 25 December 2026.)
                let was = place.told ?? before
                place.told = now
                place.high = now.high
                // At the end, where a message sent or the button in the corner took the reader
                // (RoomView's `toLatest`), a place held before is let go of at once: gone to
                // again after that, it took her back up from what she had sent. And once
                // something came below, which moves nothing by itself.
                // (Not where the height changed as well: older messages turned out 147 points
                // less high than guessed, and the place gone to lay past the end for a moment.)
                if place.fromEnd != nil, (now.toEnd <= 1 && was.toEnd > 1 && now.high == was.high) || (conversation.grewBelow ?? .distantPast) > place.since {
                    letGo()
                }
                // Only for what came above just now (older messages), and not at the end,
                // which iOS keeps to: nor where iOS kept to it in the pass in which they came,
                // as a conversation opens, not yet at its end in the pass before. (There the
                // place was held all the same, and gone to again half a second later, after
                // the pages before had come in above it: a conversation open at a new start
                // then stood a page and more above its latest, and its latest went out of
                // the accessibility tree, ConversationTests, 23 December 2026.)
                if let grew = conversation.grewAbove, Date().timeIntervalSince(grew) < 1, now.high > was.high, was.toEnd > 1, now.toEnd > 1 {
                    conversation.grewAbove = nil
                    hold(was)
                } else if now.high != was.high {
                    // The height known better, a pass later: what was the first message may
                    // stand without its day or its sender now that others stand above it, 14
                    // points less. (ConversationTests, 25 December 2026.)
                    goThere()
                }
            }
            .onAppear {
                conversation.standing.moved = { id in
                    if id == place.row?.id { goThere() }
                }
            }
    }

    /// Holds the place the reader is at in `was`, the measures before anything came above it;
    /// or the one that is held already, where a page comes right behind another.
    private func hold(_ was: Measures) {
        if place.fromEnd == nil || position.isPositionedByUser {
            place.fromEnd = was.high - was.down
            place.row = conversation.standing.before.filter { $0.value >= was.down }.min { $0.value < $1.value }
                .map { (id: $0.key, below: $0.value - was.down) }
        }
        place.since = Date()
        place.times += 1
        let this = place.times
        if let top { position.scrollTo(y: top) }
        // Again after this pass, and twice more. In the pass in which the content grew,
        // iOS went to it by the top's inset further, and 12 points to the side (the
        // messages' inset), and only a later pass put that right. (Not once the reader
        // has moved it, nor for a place held since.)
        for after in [0, 0.15, 0.5] {
            DispatchQueue.main.asyncAfter(deadline: .now() + after) {
                if place.times == this { goThere() }
            }
        }
        // And then let go of.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.65) {
            if place.times == this { letGo() }
        }
    }

    /// Goes to the place held, if there is one and the reader has not moved it since.
    private func goThere() {
        guard let top, !position.isPositionedByUser else { return }
        position.scrollTo(y: top)
    }

    /// How far down the place held is now, if there is one: by the message it is held by, or
    /// by the end until iOS has laid that out.
    private var top: CGFloat? {
        if let row = place.row, let stands = conversation.standing.now(row.id) { return stands - row.below }
        return place.fromEnd.map { place.high - $0 }
    }

    /// Lets go of the place held, so that iOS does not go to it again. It did, at each later
    /// change of size (the keyboard coming up or going, a message coming in below, the line
    /// of who is typing), and wrongly then: by the top's inset further and 12 points to the
    /// side, which was found as what was read 116 points up and 12 to the left
    /// (ConversationTests, 12-09 and 12-11); and back up there from the latest that a message
    /// sent had taken the reader to (ChatTests on the phone, where the keyboard goes away
    /// while the test types and comes back as it sends, 12-11). Without a place, it is as
    /// before any was held: iOS keeps to the end, and further up stands still.
    private func letGo() {
        place.times += 1
        place.fromEnd = nil
        place.row = nil
        position = ScrollPosition()
    }
}

/// On the spinner over the messages: older messages are asked for, page after page, for as
/// long as it is there, until the start; one that could not be had again after a while,
/// longer after each failure in a row. Each page once the conversation stands still: iOS
/// takes no place to go to from the app while the reader's finger moves it, or it still moves
/// from that, so a page that came then moved what was read by its height after all
/// (`HoldsThePlaceRead`; one that was asked for before that waits, `Conversation.handMoves`);
/// and one that came on the way up to the line above what is new, as
/// the spinner passed, had the conversation put back by its height from a place on the way,
/// short of the line (UnreadAwayTests).
struct AsksForOlder: ViewModifier {
    let conversation: Conversation
    /// A thread can return the replies it has cached in many small pages, so it asks sooner.
    let inThread: Bool
    let looking: Bool
    @Environment(Furniture.self) private var furniture: Furniture?

    func body(content: Content) -> some View {
        content.task(id: looking) {
            guard !looking else { return }
            var againAfter = 0.0
            while !Task.isCancelled && !conversation.atStart {
                if furniture?.goes == true {
                    try? await Task.sleep(for: .milliseconds(100))
                    continue
                }
                await conversation.older()
                if conversation.olderFailed {
                    againAfter = inThread ? 3 : min(max(againAfter * 2, 1), 15)
                    try? await Task.sleep(for: .seconds(againAfter))
                } else {
                    againAfter = 0
                    try? await Task.sleep(for: .milliseconds(inThread ? 100 : 500))
                }
            }
        }
    }
}

/// Hears which messages are in sight, whether the reader moves them, and whether they have
/// moved away from the end, where iOS tells (from iOS 18 on; before that, no day shows over
/// the conversation, and `EndWatched` tells the last).
private struct ScrollWatched: ViewModifier {
    let furniture: Furniture
    let conversation: Conversation

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content
                .onScrollTargetVisibilityChange(idType: String.self, threshold: 0.05) { ids in
                    if ids != furniture.inSight { furniture.inSight = ids }
                }
                .onScrollPhaseChange { _, phase in
                    let moving = phase == .interacting || phase == .decelerating
                    if moving != furniture.moving { furniture.moving = moving }
                    furniture.goes = phase != .idle
                    conversation.handMoves = moving
                }
                // (Left while it still moves, as a page opens over it: iOS tells no end of that.)
                .onDisappear { conversation.handMoves = false }
                // How much of the conversation lies below what is on screen: at the end, none.
                // (What is on screen reaches under the box, as far as its inset: the end of the
                // messages stands that far above its foot. Not the container's size, which is
                // what lies between the insets.)
                .onScrollGeometryChange(for: Bool.self) { geometry in
                    let below = geometry.contentSize.height + geometry.contentInsets.bottom - geometry.visibleRect.maxY
                    return below > awayFromEnd
                } action: { _, away in
                    if away != furniture.away { furniture.away = away }
                }
        } else {
            content
        }
    }
}

/// At the foot of the stack of messages, before iOS 18: whether it lies further below the
/// foot of what is on screen than `awayFromEnd`. (Measured from the scroll view's own foot,
/// which lies under the box: the reader is away a box's height later than from iOS 18 on.)
private struct EndWatched: View {
    @Environment(Furniture.self) private var furniture: Furniture?

    var body: some View {
        Color.clear
            .frame(height: 0)
            .onGeometryChange(for: Bool.self) { proxy in
                // (The scroll view's bounds, in this foot's own space: above it while away.)
                -(proxy.bounds(of: .scrollView)?.maxY ?? 0) > awayFromEnd
            } action: { away in
                if let furniture, away != furniture.away { furniture.away = away }
            }
            .accessibilityHidden(true)
    }
}

/// In the bottom corner of the conversation while the reader has moved up from the end by
/// more than a little: a round button that leads back down to the latest message, as
/// sending one does, with how many messages others have said since they left the end
/// counted on it (up to 99, then "99+"). Over the messages, so that it takes no room among
/// them and nothing moves for it; above the box and what stands on it. Not in a part of the
/// room around an older message, which has its own way back under it (`OlderPart`), unless
/// the box stands there instead (an answer written there): then all along. As on
/// Android (ui/Room.kt, "jump-latest") and the web (RoomView.tsx, `.jump-latest`).
struct ToLatest: View {
    /// Whether this is a part of the room around an older message.
    let around: Bool
    /// Whether the box stands under such a part, in the place of the banner that leads back:
    /// then this button does, all along.
    var downInstead = false
    /// Brings the reader to the latest message.
    let go: () -> Void

    @Environment(Furniture.self) private var furniture: Furniture?
    @Environment(Conversation.self) private var conversation: Conversation?
    /// The last message that was there while the reader was at the end: what others have
    /// said after it has come in below, and is counted on the button.
    @State private var lastAtEnd: String?

    /// The newest message, by its ID in the conversation.
    private var newest: String? { conversation?.newest }

    /// How many messages others have said since the reader left the end. (None where the
    /// last that was there is no longer among those at hand.)
    private var newBelow: Int {
        guard let items = conversation?.items, let lastAtEnd,
              let at = items.firstIndex(where: { $0.id == lastAtEnd }) else { return 0 }
        return items[(at + 1)...].filter { $0.message?.isOwn == false }.count
    }

    var body: some View {
        let away = furniture?.away == true
        ZStack {
            if (away && !around) || downInstead {
                button.transition(.grow, taking: Motion.medium)
            }
        }
        .padding(.trailing, Space.m)
        .padding(.bottom, Space.m)
        // While the reader is at the end, what comes is followed, and is not new below.
        .onChange(of: newest, initial: true) { if !away { lastAtEnd = newest } }
        .onChange(of: away) { if !away { lastAtEnd = newest } }
    }

    private var button: some View {
        let count = newBelow
        let name = t("Jump to the latest message")
        return Button {
            lastAtEnd = newest
            go()
        } label: {
            // (A drawing, not words: kept outside the type roles.)
            Image(systemName: "chevron.down")
                .font(.body.weight(.semibold))
                .foregroundStyle(Theme.onSurface)
                .frame(width: Touch.least, height: Touch.least)
                .background(.regularMaterial, in: Circle())
                .elevation(.raised)
                .overlay(alignment: .topTrailing) {
                    if count > 0 {
                        // (Over the button's corner, a little out from it.)
                        Badge(text: count > 99 ? "99+" : "\(count)")
                            .offset(x: Space.xs, y: -Space.xs)
                    }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        // (The count is said as a word of its own after the button's name, as on the web.)
        .accessibilityLabel(count > 0 ? "\(name), \(t("{unread} unread", ["unread": count]))" : name)
        .accessibilityIdentifier("jump-latest")
    }
}

/// A day's line among the messages leads to other days, where the conversation has its
/// furniture (as on the web, and in Element): yesterday, a week or a month back, the
/// beginning, or a day chosen.
struct DayLineLeads: ViewModifier {
    @Environment(Furniture.self) private var furniture: Furniture?
    /// Whether it is being asked where to go from this line.
    @State private var asking = false

    func body(content: Content) -> some View {
        if let furniture {
            // (Touched over 44 points: into the gap above it, not the message over that.)
            Button { asking = true } label: { content.touchArea(rising: Space.xxs) }
                .buttonStyle(.pressed)
                .accessibilityHint(t("Go to a date"))
                .accessibilityIdentifier("day-line")
                .confirmationDialog(t("Go to a date"), isPresented: $asking, titleVisibility: .visible) {
                    Button(t("Yesterday")) { furniture.toDate?(Days.start(daysBack: 1)) }
                    Button(t("A week ago")) { furniture.toDate?(Days.start(daysBack: 7)) }
                    Button(t("A month ago")) { furniture.toDate?(Days.start(monthsBack: 1)) }
                    Button(t("The beginning")) { furniture.toDate?(0) }
                    Button(t("Choose a date…")) { furniture.toDate?(nil) }
                    Button(t("Cancel"), role: .cancel) {}
                }
        } else {
            content
        }
    }
}

/// The line above what is new, among the messages: it tells the furniture when it is on
/// screen.
struct NewLineWatched: ViewModifier {
    @Environment(Furniture.self) private var furniture: Furniture?

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("new-line")
                .onScrollVisibilityChange(threshold: 0.5) { furniture?.sight(ofLine: $0) }
        } else {
            content
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("new-line")
                .onAppear { furniture?.sight(ofLine: true) }
                .onDisappear { furniture?.sight(ofLine: false) }
        }
    }
}

/// Choosing a day to go to, up to today.
private struct DayToGoTo: View {
    @Binding var day: Date
    let go: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            DatePicker(t("Go to a date"), selection: $day, in: ...Days.now, displayedComponents: .date)
                .datePickerStyle(.graphical)
                // (Today readable while it is the day chosen: Palette.swift.)
                .calendarAccent(holding: day)
                .environment(\.locale, Locale(identifier: Language.current))
                .padding(.horizontal)
                .frame(maxHeight: .infinity, alignment: .top)
                // (A sheet that is no list: its ground, out to the sheet's edges.)
                .surfaces()
                .navigationTitle(t("Go to a date"))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(t("Cancel")) { dismiss() }.onGlass()
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("Go")) {
                            dismiss()
                            go()
                        }
                        .onGlass()
                        .accessibilityIdentifier("date-go")
                    }
                }
        }
        .presentationDetents([.height(520), .large])
    }
}
