import PhotosUI
import QuickLook
import SwiftUI

/// What an event of the timeline holds, by name: the core's `TimelineItem.event`.
struct Message {
    let id: String
    let eventId: String?
    let sender: String
    let senderName: String?
    /// Whether someone else in the room goes by the same name.
    let senderNameAmbiguous: Bool
    let senderAvatar: String?
    let timestamp: UInt64
    let isOwn: Bool
    let body: EventBody
    let edited: Bool
    let sendState: SendState?
    let reactions: [Reaction]
    let replyTo: ReplyPreview?
    /// Where it was first written, if it was forwarded from there (MSC2723).
    let forwardedFrom: ForwardedFrom?
    /// Whether its words may be corrected: the user's own, and not a stand-in.
    let editable: Bool
    /// Whether it is with the server, to be answered, reacted to or deleted.
    let actionable: Bool
    /// Whether it names the user, or says what their rules for notifications look for.
    let highlighted: Bool
    /// Whether it is for everyone in the room: "@room" in it is a mention then (Formatted.swift).
    var namesRoom = false
    /// Whether it is nothing but emoji, one or many: shown larger than words are.
    let emojiOnly: Bool
    /// The preview of a link its sender sent along, or what they said of previews
    /// (MSC4095): the card under its words (LinkCard.swift).
    var linkPreview: BundledPreview = .absent
    /// What it says as one line of plain words, where the text it was sent with is not that
    /// (Markdown, or a spoiler's words): to be shown through `oneLine`.
    var words: String?
    /// Its links, each with what hides it, where it hides a part of itself (a spoiler); nil
    /// where it hides nothing. As it is offered for what can be done with it, only those in
    /// sight (`MessageView.asSeen`).
    var links: [MessageLink]?
    /// What goes into the box to correct it, where its text does not say all that was typed:
    /// with the marks for what is underlined.
    var typed: String?

    /// Who sent it, by their name; with their Matrix ID after it where someone else in the
    /// room goes by the same name, so that one cannot pass for the other. As on Android and
    /// the web.
    var who: String {
        guard let senderName else { return localpart(sender) }
        return senderNameAmbiguous ? "\(senderName) (\(sender))" : senderName
    }
}

extension Message: Identifiable {}

// (For `ItemView`: a row is drawn again only where the message above it changed.)
extension Message: Equatable {}

extension TimelineItem: Identifiable {
    public var id: String {
        switch self {
        case let .event(id, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _): id
        case let .dateDivider(id, _): id
        case let .readMarker(id): id
        case let .timelineStart(id): id
        }
    }

    var message: Message? {
        guard case let .event(id, eventId, sender, senderName, senderNameAmbiguous, senderAvatar, timestamp, isOwn, body, edited,
                              sendState, reactions, replyTo, forwardedFrom, _, editable, actionable, _, highlighted, namesRoom, _, emojiOnly,
                              _, _, linkPreview, words, links, typed, _) = self else { return nil }
        return Message(id: id, eventId: eventId, sender: sender, senderName: senderName,
                       senderNameAmbiguous: senderNameAmbiguous, senderAvatar: senderAvatar,
                       timestamp: timestamp, isOwn: isOwn, body: body, edited: edited, sendState: sendState,
                       reactions: reactions, replyTo: replyTo, forwardedFrom: forwardedFrom, editable: editable,
                       actionable: actionable, highlighted: highlighted, namesRoom: namesRoom, emojiOnly: emojiOnly, linkPreview: linkPreview,
                       words: words, links: links, typed: typed)
    }
}

/// Why a conversation could not be opened, in the app's words, as on Android and the web:
/// the core's explanation can carry technical details and identifiers (the ID of the message
/// it was opened at), which ErrorView would show and read out. `around`: opened at a message
/// or in a thread, rather than where it goes on.
func openingFailure(_ reason: String, around: Bool) -> String {
    // (The core's words, in the language the app speaks: see crates/smaltino-core/src/words.rs.)
    switch reason {
    case t("your account is locked"): t("Your account is locked")
    case t("your account is suspended: you can read, but not send"): suspendedWords()
    case t("parental control does not allow that"): t("Parental control on")
    case t("not signed in"): t("This account is not signed in here.")
    case t("you are not in this room"): t("Not in this room.")
    default: around ? t("That message cannot be shown.") : t("Something went wrong")
    }
}

/// An open room: its timeline, live for as long as this is kept.
@Observable @MainActor
final class Conversation {
    /// What is shown, in order. Read by the rows alone (`ConversationRows`): what the page
    /// around them needs of it is kept apart, below, and changes only when that does.
    private(set) var items: [TimelineItem] = []
    /// Which changes of the room, told in one line where there are several in a row, are open.
    let changes = RoomChanges()
    /// Whether nothing is shown; how many items are; the last of them, by ID; the newest
    /// message, by its ID in the conversation; and the line above what is new, by its ID
    /// (there only with something under it: `shown` in Words.swift). Each set only when it
    /// changes: the page around the rows reads these, not `items`, and is not evaluated again
    /// for a change that leaves them as they were (a receipt that moved, a reaction). Every
    /// change to the items evaluated all of it, its bars, box, banners and overlays: 12 ms of
    /// SwiftUI's at 780 items in a debug build (3 December 2026).
    private(set) var isEmpty = true
    private(set) var count = 0
    private(set) var lastId: String?
    private(set) var newest: String?
    private(set) var newLine: String?
    /// The first message under that line, by its event ID.
    private(set) var underLine: String?
    private(set) var atStart = false
    /// The messages deleted while the conversation was open, by event ID: they leave what the
    /// room keeps pinned at once (`PinsAsked`), which the room itself goes on naming.
    private(set) var deleted: Set<String> = []
    /// When items last came above those that were shown (older messages loaded), until the
    /// place read is kept for them (`HoldsThePlaceRead`, ConversationFurniture.swift).
    @ObservationIgnored var grewAbove: Date?
    /// When something else last came to stand at the end: the place read is kept no longer then.
    @ObservationIgnored var grewBelow: Date?
    /// Where the messages stand in their stack, as iOS lays them out (`StandsAt`), and where
    /// they stood as older ones last came (`HoldsThePlaceRead`).
    @ObservationIgnored let standing = StackPlaces()
    /// Why the conversation could not be opened, if it could not: said in its place, with the
    /// way to try again (`again`).
    private(set) var failed: String?
    /// Whether it is being opened (the server asked, for a part of it or a thread), and how
    /// often it was tried again: a spinner in its place meanwhile, at once after "Try again".
    private(set) var opening = false
    private(set) var attempts = 0
    /// What could not be done last (a message not sent, a reaction not given), and how many
    /// such there were: each said for a moment in the conversation's toast.
    private(set) var refused: String?
    private(set) var refusals = 0
    /// Whether the user keeps order in the room, and may delete what others said.
    private(set) var mayDeleteOthers = false
    /// The room's people: asked for only once they are wanted (`want`), to name someone or
    /// to show who a message names.
    private(set) var members: [Member] = []
    /// The people typing in the room now, the user aside.
    private(set) var typists: [Person] = []
    /// What the user may add to the room, by its power levels, said again as they change:
    /// where they may not write, a line stands in the box's place, and answering and
    /// correcting are not offered; where they may not react, reacting is not. Anything until
    /// the core says otherwise.
    private(set) var posting = Posting(mayPost: true, mayReact: true, heldBack: false)
    private(set) var timeline: Timeline?
    /// All that the core told of the timeline, in its order, what is not shown too: `whole`
    /// is made from it (`shown`). The core tells what changed (TimelineChanges.swift); what it
    /// does not name stays as it was, the very same values.
    @ObservationIgnored private var told: [TimelineItem] = []
    /// What there is to show, all of it: `items`, but for older messages that wait for the
    /// reader's hand (`handMoves`).
    @ObservationIgnored private var whole: [TimelineItem] = []
    /// Whether the reader moves the conversation with a finger, or it still moves from that
    /// (`ScrollWatched`). Older messages that come in just then wait until it stands still:
    /// iOS puts the conversation back where the finger has it, so what was read went down by
    /// the height of what came above it, and the reader up by as much
    /// (`HoldsThePlaceRead`). All else is shown as it comes.
    @ObservationIgnored var handMoves = false {
        didSet { if handMoves != oldValue { letIn() } }
    }
    /// The scroll view iOS has for the conversation (`ScrollFound`), to be asked whether a
    /// finger rests on it: SwiftUI tells of one only once it moves. By then it is late: iOS
    /// goes on from where the conversation was as the finger touched it, so older messages
    /// that came between the two took the reader up by their height all the same.
    @ObservationIgnored weak var scroll: UIScrollView?
    /// Whether the reader's hand is on the conversation, or moved it a moment ago.
    private var underHand: Bool { handMoves || scroll?.isTracking == true }
    /// Looks whether a finger that rests on the conversation has gone, while something waits
    /// for it: nothing tells of that where it never moved.
    @ObservationIgnored private var fingerWatched: Task<Void, Never>?
    /// Whether a message is looked for (`goTo`): what comes is then shown as it comes.
    @ObservationIgnored var seeking = false {
        didSet { if seeking != oldValue { letIn() } }
    }
    /// Whether older messages wait so.
    @ObservationIgnored private var olderWaits = false
    /// Whether the start of the room was reached while older messages wait: said with them, for
    /// the spinner over the messages goes then, which moves what is under it too.
    @ObservationIgnored private var startWaits = false
    /// Whether the start of the timeline is among `told`.
    @ObservationIgnored private var hasStart = false
    /// Whether the changes stopped fitting `told` (which should never be): the whole list is
    /// asked for again, and nothing that comes before it is made.
    @ObservationIgnored private var lost = false
    /// How many timelines the conversation opened: only the latest is heard. One opened anew
    /// (tried again after it could not be opened, or back on screen before it was) may come
    /// while the one before still tells something, of a list `told` no longer is.
    @ObservationIgnored private var timelines = 0
    @ObservationIgnored private var details: Subscription?
    @ObservationIgnored private var typingHeard: Subscription?
    @ObservationIgnored private var postingHeard: Subscription?
    @ObservationIgnored private var notice: TypingNotice?
    @ObservationIgnored private var session: Session?
    @ObservationIgnored private(set) var roomId = ""
    @ObservationIgnored private(set) var loading = false
    /// How often the conversation lost its start to a gap in what the sync brought.
    private(set) var resets = 0
    @ObservationIgnored private let cuts = CutWatch()

    #if DEBUG
    /// For the tests: started with `--timeline-late`, a room's timeline is at hand only a
    /// while after its first items are shown, as on a busy server (`ReadAlong`); with
    /// `SMALTINO_TIMELINE_LATE` in its environment, after that many seconds; and with
    /// `SMALTINO_TIMELINE_FAILS`, the first of them opened in a run is not to be had at all.
    private static let late: Duration? = {
        if let seconds = ProcessInfo.processInfo.environment["SMALTINO_TIMELINE_LATE"].flatMap(Double.init) { return .seconds(seconds) }
        return ProcessInfo.processInfo.arguments.contains("--timeline-late") ? .milliseconds(600) : nil
    }()
    private static var fails = ProcessInfo.processInfo.environment["SMALTINO_TIMELINE_FAILS"] != nil
    /// And with `SMALTINO_OLDER_LATE`, each page of older messages comes that many seconds late.
    private static let olderLate: Duration? =
        ProcessInfo.processInfo.environment["SMALTINO_OLDER_LATE"].flatMap(Double.init).map { .seconds($0) }
    /// And with `SMALTINO_OLDER_TWICE`, two pages for each one asked, 0.3 seconds apart: as where
    /// one that this device has already is followed by the next from the server.
    private static let olderTwice = ProcessInfo.processInfo.environment["SMALTINO_OLDER_TWICE"] != nil
    #endif

    /// Whether it is the open conversation of the room `roomId`: a picture that is looked at can
    /// outlast a change of rooms.
    func isOpen(_ session: Session, in roomId: String) -> Bool {
        self.session === session && self.roomId == roomId && timeline != nil
    }

    /// Opens the room as it goes on; or, with `at`, a part of it around that message
    /// (Found.swift), which comes with what was said before and after it; or, with `thread`,
    /// the thread under that message (ThreadView.swift): what is sent then goes into it.
    ///
    /// Open already, it stays as it is: the conversation comes back on screen after a page
    /// that was over it (a thread, the room's info, its search), and its timeline was kept
    /// open meanwhile, with all it had paged back to. It was opened anew each time: it began
    /// again with the latest messages, what had been paged back to was gone, and the
    /// timeline before it still told of changes until the new one was at hand. Only who may
    /// delete what is asked again, which the room's info may have changed.
    func open(_ session: Session, roomId: String, at: String? = nil, thread: String? = nil) async {
        if timeline != nil, self.session === session, self.roomId == roomId, opened.at == at, opened.thread == thread {
            mayDeleteOthers = (try? await session.client.mayDeleteOthers(roomId: roomId)) ?? false
            return
        }
        // The room hears of typing from the first letter on: it was heard of only once the
        // conversation was open and its older messages were asked for.
        if notice == nil || self.session !== session || self.roomId != roomId {
            notice = TypingNotice { typing in
                Task { try? await session.client.setTyping(roomId: roomId, typing: typing) }
            }
        }
        self.session = session
        self.roomId = roomId
        opened = (at, thread)
        await openTimeline(session, at: at, thread: thread)
        // Who is typing, heard from a task of normal priority: the SDK registers the listener
        // under a lock that sync holds while it hands out events, which the screen's thread
        // is not to wait for.
        let client = session.client
        let heard = TypingHeard { [weak self] people in onMain { self?.typists = people } }
        let listening = await Task.detached(priority: .medium) { try? client.subscribeTyping(roomId: roomId, listener: heard) }.value
        // (Another room opened here meanwhile: that one's are heard.)
        guard self.session === session, self.roomId == roomId else {
            listening?.cancel()
            return
        }
        typingHeard = listening
        // What the user may add here, heard the same way.
        let mayAdd = PostingHeard { [weak self] now in onMain { if self?.posting != now { self?.posting = now } } }
        let adding = await Task.detached(priority: .medium) { try? client.subscribePosting(roomId: roomId, listener: mayAdd) }.value
        guard self.session === session, self.roomId == roomId else {
            adding?.cancel()
            return
        }
        postingHeard = adding
        mayDeleteOthers = (try? await session.client.mayDeleteOthers(roomId: roomId)) ?? false
    }

    /// Where the conversation was opened (`open`): for trying again.
    @ObservationIgnored private var opened: (at: String?, thread: String?) = (nil, nil)
    var threadRoot: String? { opened.thread }

    #if DEBUG
    // Only for the older quoted answer in ThreadTests. After both pictures have been
    // taken, compare the changes we applied with a fresh whole list from the core.
    // Report counts and positions alone, never event IDs or the words of a message.
    static let orderEvents = ProcessInfo.processInfo.environment["SMALTINO_THREAD_ORDER"]?.components(separatedBy: "\n") ?? []
    private(set) var orderReading = "idle"
    @ObservationIgnored private var batchesWhileWaiting: Int?

    private func positions(_ list: [TimelineItem]) -> String {
        let ids = list.compactMap { $0.message?.eventId }
        let places = Self.orderEvents.map { String(ids.firstIndex(of: $0) ?? -1) }
        return ([String(ids.count), String(Set(ids).count)] + places).joined(separator: ",")
    }

    func askForOrder() {
        guard let timeline, !lost, orderReading == "idle", Self.orderEvents.count == 4,
              threadRoot == Self.orderEvents.first else { return }
        orderReading = "before \(positions(told)) shown \(positions(items))"
        batchesWhileWaiting = 0
        timeline.resend()
    }

    private func recordOrder(_ changes: [TimelineChange]) {
        guard let batches = batchesWhileWaiting, changes.count == 1, case let .reset(all) = changes[0] else { return }
        batchesWhileWaiting = nil
        orderReading = "whole \(positions(all)) applied \(positions(told)) shown \(positions(items)) "
            + "intervening \(batches - 1) \(orderReading)"
    }
    #endif

    /// Tries again to open a conversation that could not be opened.
    func again() async {
        guard let session, failed != nil else { return }
        attempts += 1
        failed = nil
        await openTimeline(session, at: opened.at, thread: opened.thread)
    }

    private func openTimeline(_ session: Session, at: String?, thread: String?) async {
        let roomId = roomId
        opening = true
        defer { opening = false }
        do {
            let live = at == nil && thread == nil
            lost = false
            startWaits = false
            timelines += 1
            let mine = timelines
            let heard = TimelineChangesHeard { [weak self] changes in
                onMain {
                    guard let self, self.timelines == mine else { return }
                    #if DEBUG
                    // Count every batch, including any that could not be applied.
                    if let n = self.batchesWhileWaiting { self.batchesWhileWaiting = n + 1 }
                    #endif
                    let before = self.whole
                    let after: [TimelineItem]
                    if !self.lost, let set = setInPlace(changes, to: &self.told, shown: before) {
                        // Only items set in their places, each shown as the one before it
                        // was: nothing came or went, nothing is new (TimelineChanges.swift).
                        after = set
                        #if DEBUG
                        self.checkShown(after)
                        #endif
                        self.show(after, lineMoved: changes.contains { $0.setsReadMarker })
                    } else {
                        guard let items = self.made(changes) else { return }
                        after = shown(items)
                        self.hasStart = items.contains { if case .timelineStart = $0 { return true }; return false }
                        // (Not in a part of the room around an older message: what comes at its
                        // foot there is fetched as the reader moves down to it.)
                        if at == nil { self.arrived(before, after) }
                        self.show(after)
                    }
                    let gone = changes.compactMap(\.deletes)
                    if !self.deleted.isSuperset(of: gone) { self.deleted.formUnion(gone) }
                    // (Its start cut off by a gap in what the sync brought: CatchingUp.swift.)
                    self.cuts.heard(before, after) { [weak self] in self?.resets += 1 }
                    #if DEBUG
                    self.recordOrder(changes)
                    #endif
                    // At the start while the core shows where the room begins, as on Android:
                    // a timeline begun anew after a gap (a sync that started over, as after
                    // the extension for notifications fetched a key) loads older ones again.
                    // (Only the room as it goes on shows its start so: not a part of it, nor
                    // a thread, which was taken to be at its start no more at each change,
                    // and showed its spinner and asked again every time.)
                    if live, self.atStart, !self.hasStart { self.atStart = false }
                }
            }
            if let thread {
                timeline = try await session.client.openThreadChanges(roomId: roomId, rootEventId: thread, listener: heard)
            } else if let at {
                timeline = try await session.client.openTimelineAtChanges(roomId: roomId, eventId: at, listener: heard)
            } else {
                let opened = try await session.client.openTimelineChanges(roomId: roomId, listener: heard)
                #if DEBUG
                // (Late, for the tests: as the core hands it over when the server is busy.)
                if let late = Self.late { try? await Task.sleep(for: late) }
                if Self.fails {
                    Self.fails = false
                    throw CocoaError(.coderInvalidValue)
                }
                #endif
                timeline = opened
            }
            // (Changes that did not fit before the timeline was at hand to ask for it whole.)
            if lost { timeline?.resend() }
            opening = false
            await older()
        } catch {
            failed = openingFailure(said(error), around: at != nil || thread != nil)
        }
    }

    /// The timeline's items, all of them, with `changes` made: nil where they do not fit
    /// (`lost`). From the last whole list among them on: what came before that is gone.
    private func made(_ changes: [TimelineChange]) -> [TimelineItem]? {
        let whole = changes.lastIndex { $0.isReset }
        if lost && whole == nil { return nil }
        guard apply(changes[(whole ?? 0)...], to: &told) else {
            NSLog("smaltino: %d changes of the timeline did not fit its %d items; it is sent again whole", changes.count, told.count)
            lost = true
            timeline?.resend()
            return nil
        }
        lost = false
        return told
    }

    /// Shows `items`, and keeps what the page reads of them (above) up with them. (The line
    /// above what is new is looked for only where it may have moved: not where only other
    /// items were set in their places.)
    private func show(_ all: [TimelineItem], lineMoved: Bool = true) {
        whole = all
        let below = underHand && !seeking ? withoutOlder(all) : nil
        olderWaits = below != nil
        if olderWaits { watchFinger() }
        let items = below ?? all
        // (More items over the first message that was shown: older ones, loaded above it.)
        if items.count > self.items.count, let first = self.items.firstIndex(where: { $0.message != nil }),
           let moved = items.firstIndex(where: { $0.id == self.items[first].id }), moved > first {
            grewAbove = Date()
            // (Not the first message itself: it may lose its day and its sender to what comes.)
            // (Nor a line of changes that is open: what comes may stand under it, `RoomChanges`.)
            let lines = self.changes.rows(self.items).filter { $0.line?.open == true }
            standing.older(but: self.items[...first].map(\.id) + lines.map(\.id))
        }
        self.items = items
        if isEmpty != items.isEmpty { isEmpty = items.isEmpty }
        if count != items.count { count = items.count }
        let last = items.last?.id
        if lastId != last {
            lastId = last
            grewBelow = Date()
        }
        let message = items.last { $0.message != nil }?.id
        if newest != message { newest = message }
        guard lineMoved else { return }
        let at = items.firstIndex { if case .readMarker = $0 { true } else { false } }
        let line = at.map { items[$0].id }
        if newLine != line { newLine = line }
        let under = at.flatMap { items[$0...].lazy.compactMap(\.message).first }.map { $0.eventId ?? $0.id }
        if underLine != under { underLine = under }
    }

    /// Whether an event is among those at hand, also one that is not shown.
    func holds(eventId: String) -> Bool { told.contains { $0.message?.eventId == eventId } }

    /// `all`, without what came above the first message that is shown now, which stands under
    /// what it stood under: older messages, loaded while the reader's hand moves the
    /// conversation (`handMoves`). Nil where nothing came above it.
    private func withoutOlder(_ all: [TimelineItem]) -> [TimelineItem]? {
        guard let first = items.firstIndex(where: { $0.message != nil }),
              let now = all.firstIndex(where: { $0.id == items[first].id }), now > first else { return nil }
        let under = all[now...]
        // (A line above it that stands elsewhere now is not shown twice.)
        return items[..<first].filter { line in !under.contains { $0.id == line.id } } + under
    }

    /// Shows what waited for the reader's hand, once nothing keeps it waiting.
    private func letIn() {
        guard !underHand || seeking else { return watchFinger() }
        if olderWaits { show(whole) }
        if startWaits {
            startWaits = false
            // (Not where the timeline began anew meanwhile, after a gap.)
            if hasStart || opened.at != nil || opened.thread != nil { atStart = true }
        }
    }

    /// Lets in what waits once the finger that rests on the conversation has gone. (Once it
    /// moves the conversation, `handMoves` tells when that is over.)
    private func watchFinger() {
        guard !handMoves, fingerWatched == nil else { return }
        fingerWatched = Task { [weak self] in
            while self?.scroll?.isTracking == true, self?.handMoves == false {
                try? await Task.sleep(for: .milliseconds(100))
            }
            self?.fingerWatched = nil
            if self?.handMoves == false { self?.letIn() }
        }
    }

    #if DEBUG
    /// Fails where what was shown by setting items in their places is not what all of them
    /// would show (`shown`): the conversation would show a wrong list without anyone knowing.
    /// As the core checks the changes it sends; only in debug builds, which every test runs.
    private func checkShown(_ after: [TimelineItem]) {
        let whole = shown(told)
        guard after != whole else { return }
        NSLog("smaltino: SHOWN WRONG: %d items set in their places, %d shown from all of them", after.count, whole.count)
        assertionFailure("SHOWN WRONG: the items set in their places are not what all of them show")
    }
    #endif

    /// When what came in while the conversation was open came, by item ID: it rises into its
    /// place as it comes (`Arrives`). Not what the conversation opened with, nor older
    /// messages paged back to: only what comes after the latest message it showed.
    @ObservationIgnored private var cameAt: [String: Date] = [:]

    private func arrived(_ before: [TimelineItem], _ after: [TimelineItem]) {
        guard let latest = before.last(where: { $0.message != nil })?.id,
              let place = after.lastIndex(where: { $0.id == latest }), place < after.count - 1 else { return }
        let had = Set(before.map(\.id))
        let now = Date()
        cameAt = cameAt.filter { now.timeIntervalSince($0.value) < 5 }
        for item in after[(place + 1)...] where !had.contains(item.id) { cameAt[item.id] = now }
    }

    /// Whether the item came in just now, and is to rise into its place as it is first shown.
    func justCame(_ id: String) -> Bool {
        cameAt[id].map { Date().timeIntervalSince($0) < 1 } ?? false
    }

    /// The words in the box, as the user's hand left them: the room hears that the user is
    /// typing while there are any, and that they stopped when there are none.
    func typed(_ words: String) {
        notice?.tell(!words.trimmed.isEmpty)
    }

    /// The conversation is left: whoever saw the user typing is told they stopped.
    func leave() {
        notice?.stop()
    }

    /// Whether the last load of older messages failed: said where they would be, at the
    /// conversation's top, until one succeeds, with the way to try again at once; and tried
    /// again a while later by itself (as on Android and the web).
    private(set) var olderFailed = false

    /// Loads older messages, until the start of the room.
    func older() async {
        while let timeline, !loading, !atStart {
            loading = true
            #if DEBUG
            if let late = Self.olderLate { try? await Task.sleep(for: late) }
            if Self.olderTwice {
                _ = try? await timeline.paginateBackwards(count: 30)
                try? await Task.sleep(for: .milliseconds(300))
            }
            #endif
            let start = try? await timeline.paginateBackwards(count: 30)
            loading = false
            // (Opened anew meanwhile: the timeline asked is gone, and what it said is not of
            // the new one, which begins with the latest messages only. That one is asked in
            // turn. The spinner at the top asks as soon as those are shown, before the new
            // timeline is at hand; left at what the old one said, the conversation kept to the
            // latest and went down to them, away from the message a thread hangs under, once
            // the thread was left. That was each time it came back on screen; it is kept open
            // now (`open`), and opened anew only where it came back before it was open.)
            guard timeline === self.timeline else { continue }
            olderFailed = start == nil
            if start == true, underHand, !seeking {
                startWaits = true
                watchFinger()
            } else if let start {
                atStart = start
            }
            return
        }
    }

    /// Loads newer messages, in a part of the room around an older one: true at the latest,
    /// nil when that could not be asked.
    func newer() async -> Bool? {
        guard let timeline else { return nil }
        guard !loading else { return false }
        loading = true
        defer { loading = false }
        return try? await timeline.paginateForwards(count: 30)
    }

    /// Asks for the room's people, once.
    func want() {
        guard details == nil, let session else { return }
        details = try? session.client.subscribeRoomDetails(roomId: roomId, listener: RoomDetailsHeard { [weak self] details in
            onMain { self?.members = details.members }
        })
    }

    /// The room's people as mentions show them.
    var people: [String: Named] {
        Dictionary(members.map { member in
            let name = member.displayName?.trimmed ?? ""
            return (member.userId, Named(name: name.isEmpty ? member.userId : name, avatarUrl: member.avatarUrl))
        }, uniquingKeysWith: { first, _ in first })
    }

    /// The open timeline: at once where it is at hand, else as soon as it is. The core shows
    /// what the room holds before it hands the timeline over, up to seconds before on a slow
    /// connection, and what was sent meanwhile was lost without a word (December 2026). Nil
    /// where the conversation could not be opened, which is said in its place (`failed`).
    func atHand() async -> Timeline? {
        // (In the first moment of a conversation it is not being opened yet: a while for that.)
        var looks = 0
        while timeline == nil, failed == nil, opening || looks < 100, !Task.isCancelled {
            looks += 1
            try? await Task.sleep(for: .milliseconds(50))
        }
        return timeline
    }

    /// Sends what was written: a new message, an answer, or the new words of one; pointing at
    /// the people it names; with the preview of its link that was chosen (BoxPreview.swift).
    /// False where it did not go.
    @discardableResult
    func send(_ text: String, as draft: Draft, naming mentions: [Mention] = [], preview: OutgoingPreview? = nil) async -> Bool {
        let named = mentions.filter { text.contains($0.text) }
        return await doing {
            switch draft {
            case .new:
                if named.isEmpty && preview == nil {
                    try await $0.sendText(text: text)
                } else {
                    try await $0.sendMessage(text: text, mentions: named, preview: preview)
                }
            case let .reply(to): try await $0.sendReply(to: to.id, text: text, mentions: named, preview: preview)
            case let .edit(message): try await $0.edit(id: message.id, text: text, preview: preview)
            }
        }
    }

    /// Adds the user's reaction to a message, or takes it back. One given is felt (not one
    /// taken back), as on Android.
    func react(_ message: Message, _ key: String, shortcode: String? = nil) async {
        if !message.reactions.contains(where: { $0.key == key && $0.own }) { Haptics.done() }
        await doing { timeline in
            if let shortcode {
                try await timeline.toggleCustomReaction(id: message.id, key: key, shortcode: shortcode)
            } else {
                try await timeline.toggleReaction(id: message.id, key: key)
            }
        }
    }

    /// Sends a file, with words under it if it has a caption.
    @discardableResult
    func send(_ file: Attachment, replyingTo target: String? = nil) async -> Bool {
        await asking { try await $0.sendFile(file: file, replyTo: target) } != nil
    }

    /// Sends a sticker, as the sticker it is.
    @discardableResult
    func send(_ sticker: PackImage) async -> Bool {
        await doing { try await $0.sendSticker(image: sticker) }
    }

    /// Something that could not be done, said for a moment in the conversation's toast
    /// (`RoomView` hands it on), as what was done is: the conversation stands still for it.
    func tell(_ problem: String) {
        refused = problem
        refusals += 1
    }

    /// Deletes a message for everyone, with why if the user says: the room can read that.
    func delete(_ message: Message, reason: String) async {
        await doing { try await $0.deleteMessageWithReason(id: message.id, reason: reason) }
    }

    /// Does something with the open timeline (`atHand`): false where it could not be done.
    @discardableResult
    private func doing(_ work: (Timeline) async throws -> Void) async -> Bool {
        await asking(work) != nil
    }

    /// Asks something of the open timeline and gives its answer; nil where it could not be
    /// had, and why is said in the toast (`tell`). For what is done with a message from
    /// elsewhere (MessageWork.swift).
    func asking<Answer>(_ work: (Timeline) async throws -> Answer) async -> Answer? {
        guard let timeline = await atHand() else { return nil }
        do {
            return try await work(timeline)
        } catch {
            tell(said(error))
            return nil
        }
    }
}

/// A conversation: its messages, newest at the bottom, and a box to write in.
struct RoomView: View {
    let session: Session
    let roomId: String
    /// Whether the account is suspended: no box to write in then (Restricted.swift).
    private var suspended: Bool { session.account == .suspended }
    /// At an accessibility size of text the room's name and the line under it stand under
    /// the bar, where they wrap (LargeText.swift): the bar keeps its height.
    @Environment(\.dynamicTypeSize) private var typeSize
    /// Whether the bar has no room for three buttons beside the name (RoomBarButtons.swift).
    @State private var narrowBar = false
    /// Calling back somebody (`callingBack`), while it is got ready: ended where the conversation is left meanwhile.
    @State private var pendingCall: Task<Void, Never>?

    /// The open room: of this view's own, or the room as it goes on that the conversation around
    /// it keeps open (Found.swift, `live`).
    @State private var conversation: Conversation
    /// What marks this view among the conversations on screen (`Push.showing`).
    @State private var onScreen = UUID()
    /// The words in the box.
    @State private var words = ""
    /// What the box is for: a new message, an answer, or a correction.
    @State private var draft = Draft.new
    /// The words of a new message, put aside while one is corrected.
    @State private var aside = ""
    /// How many times the reader was brought to the latest message: for each message sent
    /// from the box (a poll and a place too), and each touch on the button in the corner
    /// that leads down to it (`ToLatest`).
    @State private var latestAsked = 0
    /// The message whose actions are offered, after a long press on it.
    @State private var acting: Message?
    /// What is done once the actions are gone from the screen.
    @State private var then: (() -> Void)?
    /// What else is under way with the messages: chosen ones, pinned ones, readers, links
    /// (MessageWork.swift).
    @State private var work = MessageWork()
    /// The people named in the box, and the words that stand for each. Kept with the draft,
    /// as its words are: a name chosen is still a pill, and still a mention when it goes,
    /// after the conversation was left and opened again, or the app started anew.
    @State private var mentions: [Mention] = []
    /// The preview of the link in the box, to go along with the message (BoxPreview.swift).
    @State private var boxPreview = BoxPreview()
    /// The files to go with the next message.
    @State private var picked: [Picked] = []
    /// How many chosen files are being read.
    @State private var preparing = 0
    /// What came back into the box because it could not be sent (GivenBack.swift): the words,
    /// at its start, and how many of the files and stickers laid ready. What comes back after
    /// it goes behind it, in the order in which it was sent.
    @State private var cameBack = (words: "", files: 0, stickers: 0)
    @State private var queuingReplyFiles = false
    @State private var choosingPhotos = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var choosingFiles = false
    /// The stickers to go with the next message, laid ready as the files are.
    @State private var pickedStickers: [PickedSticker] = []
    /// The photo just taken with the device's camera, offered above the box (JustTaken.swift).
    @State private var justTaken = JustTaken()
    /// A hold on the box: where the cursor stands in it, and the ways to write into it.
    @State private var hand = ComposerHand()
    /// Whether the picker (emoji, GIFs, stickers) stands under the box, in the keyboard's
    /// place; and the conversation it measures its height against (PickerSize.swift).
    @State private var picking = false
    @State private var pickerRoom = PickerRoom()
    /// Whether the formatting bar stands by the box (FormattingBar.swift).
    @State private var formatting = false
    /// Every command there is, while it is shown after "/help".
    @State private var commands: [CommandHelp]?
    /// What the camera is taking, while its screen is up.
    @State private var taking: CameraTake?
    /// What is being made from the "+" besides files: a poll, or a place (ConversationFurniture.swift).
    @State private var making: Making?
    /// Whether the panel behind the "+" is up (AttachPanel.swift); and what follows once it is
    /// gone, from a button touched in it.
    @State private var attaching = false
    @State private var afterAttaching: (() -> Void)?

    /// Whether the room's info is shown, over the conversation: from its name in the bar.
    @State private var showingInfo = false
    /// The page behind the info that the lock's popover leads to, if it was that (RoomLock.swift).
    @State private var infoAt: InfoStart?
    /// Whether the search of this conversation's messages is shown, over it (SearchView.swift).
    @State private var searching = false
    /// Someone looked at closely, after a touch on who sent a message.
    @State private var person: Looked?
    /// What someone's menu on their name or picture knows of the room's people (PersonMenu.swift).
    @State private var personFacts = PersonMenuFacts()
    /// A voice message being recorded, and for how long.
    @State private var recording: Recording?
    /// A recording asked for that is still beginning: its audio session is being set up.
    @State private var recordingBegins: UUID?
    @State private var recordedFor: TimeInterval = 0
    /// Called when the room is no longer there to show: it was left.
    private let close: () -> Void
    /// How the room's info and the search in it are pushed over the conversation where its
    /// stack takes them as values of its path: the conversation the list opened
    /// (RoomsView.swift, `RoomPage`). Without it (a room opened from the search, a part of the
    /// room opened at a message), this page presents them itself.
    private let pages: ((RoomPage) -> Void)?
    /// What holds for the whole of this stay in the room (Found.swift): for what the info
    /// leads to, as it does for what the conversation does.
    @Environment(\.roomStay) private var stay
    /// The message the room is opened for, by its event ID: one that a search found or a link
    /// names (Found.swift); or, not `marking`, a place in it (a day), only brought into view.
    private let sought: String?
    private let marking: Bool
    /// The message the room is opened at, when it is not among those at hand: then this is a
    /// part of the room around it, not the room as it goes on.
    private let at: String?
    /// Called with a message to open the room at, or with none to go back to the latest.
    private let onAt: (String?) -> Void
    /// Called with a place to open the room at (a day, the line above what is new), which is
    /// not marked as a message asked for is; without it, as `onAt`.
    private let onPlace: ((String) -> Void)?
    /// For a thread: the event ID of the message it hangs under. Without it, the room.
    private let thread: String?
    /// Whether the message asked for is still looked for; and that message, while it is
    /// marked: until the reader scrolls away from it or writes (Found.swift).
    @State private var looking: Bool
    @State private var marked: String?
    /// Whether all of the conversation is in sight, for going to a message (Found.swift).
    @State private var allInSight = false
    /// Whether the message the room was opened for has been gone to (or found not there).
    @State private var wentToSought = false
    /// How high the line of who is typing is (one line of its words, as the text size has
    /// it): the place the messages keep for it under the latest.
    @State private var typingHigh: CGFloat = 16
    /// Where the stack of messages says it ends, and where it put its end (ConversationFurniture.swift).
    @State private var stackEnd = StackEnd()
    /// The space the message stack and the tall picker both keep below the receipts.
    private var messagePadding: CGFloat { thread == nil ? max(Space.s, typingHigh) : Space.s }

    init(session: Session, roomId: String, sought: String? = nil, marking: Bool = true, at: String? = nil, thread: String? = nil,
         conversation: Conversation? = nil,
         close: @escaping () -> Void = {}, pages: ((RoomPage) -> Void)? = nil, onPlace: ((String) -> Void)? = nil,
         onAt: @escaping (String?) -> Void = { _ in }) {
        self.session = session
        _conversation = State(initialValue: conversation ?? Conversation())
        self.roomId = roomId
        self.close = close
        self.pages = pages
        self.sought = sought
        self.marking = marking
        self.at = at
        self.onPlace = onPlace
        self.onAt = onAt
        self.thread = thread
        _looking = State(initialValue: sought != nil)
        let draftWords = Drafts.of(draftPlace(roomId, thread: thread), for: session.userId)
        _words = State(initialValue: draftWords)
        // And the people named in them, as they were chosen (Drafts.mentions).
        _mentions = State(initialValue: Drafts.mentions(of: draftPlace(roomId, thread: thread), for: session.userId)
            .filter { draftWords.contains($0.text) })
        // (What lies ready above the box waits with its conversation, a thread's apart.)
        let ready = LaidReady.of(draftPlace(roomId, thread: thread), for: session.userId)
        _picked = State(initialValue: ready.files)
        _pickedStickers = State(initialValue: ready.stickers.map(PickedSticker.init))
    }

    /// The room, as the conversation shows it: only its own changes are heard here, not every
    /// change of the list (`RoomWatch`).
    private var room: RoomSummary? { session.watch(roomId).room }

    /// Over the conversation: the room's name, its picture and the line under it, a button to
    /// its info (RoomTitle.swift); or over a thread, that it is one and of which room. On one
    /// line, the line under it left out (`oneLine`), at an accessibility size of text.
    @ViewBuilder private func title(_ room: RoomSummary?, oneLine: Bool = false) -> some View {
        if thread != nil {
            let heading = ThreadTitle(room: room?.name ?? "", oneLine: oneLine)
            #if DEBUG
            if Conversation.orderEvents.count == 4, thread == Conversation.orderEvents.first {
                heading
                    .contentShape(Rectangle())
                    .onTapGesture { conversation.askForOrder() }
                    .accessibilityValue(Text(verbatim: conversation.orderReading))
            } else {
                heading
            }
            #else
            heading
            #endif
        } else {
            RoomTitle(session: session, roomId: roomId, oneLine: oneLine) { openInfo($0) }
        }
    }

    /// Shows the room's info; or a page behind it, where the lock's popover leads.
    private func openInfo(_ page: InfoStart?) {
        if let pages {
            pages(.info(roomId: roomId, start: page, over: FromConversation(work: work, stay: stay, close: close)))
        } else {
            infoAt = page
            showingInfo = true
        }
    }

    /// The way into the room's call, where it is offered (`joinCall`).
    private var callJoining: (() -> Void)? {
        guard let room, thread == nil, RoomCall.offer(room, in: session) != nil else { return nil }
        return { [session] in Task { await Calls.shared.join(session, room: room) } }
    }

    /// Calling back from the word of a call nobody answered, where a call is offered (`callBack`):
    /// the one person this is a conversation with by voice, else the room.
    private var callingBack: (() -> Void)? {
        guard let room, thread == nil, let offer = RoomCall.offer(room, in: session), offer != .join else { return nil }
        guard case .person(let person) = offer else { return callJoining }
        return { [session, roomId, work] in
            guard pendingCall == nil else { return }
            pendingCall = Task {
                do {
                    try await Calls.shared.dial(session, roomId: roomId, person: person, video: false)
                } catch {
                    if !Task.isCancelled { work.tell(said(error)) }
                }
                pendingCall = nil
            }
        }
    }

    var body: some View {
        // What moves the conversation is at hand in all of it: sending a message leads to
        // its latest.
        ScrollViewReader { scroller in page(scroller) }
            .onGeometryChange(for: Bool.self) { RoomBarButtons.narrow($0.size.width) } action: { narrowBar = $0 }
            // (For a picker of emoji opened anywhere in the room: EmojiPicker.swift.)
            .environment(\.emojiHome, EmojiHome(session: session, roomId: roomId))
    }

    /// The conversation and all that goes with it on the screen; `scroller` moves it.
    private func page(_ scroller: ScrollViewProxy) -> some View {
        ScrollView {
            LazyVStack(spacing: Space.xxs) {
                if thread != nil && conversation.atStart {
                    // (A thread begins with the message it hangs under: nothing is said over
                    // that, as on Android.)
                } else if conversation.atStart {
                    Text(t("This is the beginning of the conversation."))
                        .font(.bodySmall)
                        .foregroundStyle(InChat.onSurfaceVariant)
                        .padding(.vertical, Space.m)
                } else {
                    // Page after page for as long as it is in sight, until the start: a page that
                    // does not fill the screen and does not reach the start either is followed by
                    // the next (a server may say where a room begins only when asked once more, as
                    // asaroton does). A page that failed is said, and asked for again a while
                    // later, later after every failure in a row.
                    if conversation.olderFailed {
                        // Where older messages would be: that they did not come, and the way to
                        // ask again at once rather than in a while (as on Android and the web).
                        HStack(spacing: Space.s) {
                            Text(t("Older messages could not be loaded."))
                                .font(.bodySmall)
                                .foregroundStyle(Theme.error)
                            Button { Task { await conversation.older() } } label: {
                                Text(t("Try again"))
                                    .font(.labelLarge)
                                    .frame(minWidth: Touch.least, minHeight: Touch.least)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.borderless)
                            .accessibilityIdentifier("older-try-again")
                        }
                        .padding(.vertical, Space.xs)
                        .accessibilityElement(children: .contain)
                        .accessibilityIdentifier("older-failed")
                    }
                    ProgressView()
                        .padding()
                        // (Not beside the spinner of a conversation that is opening: one loader.)
                        .opacity(conversation.opening && conversation.isEmpty ? 0 : 1)
                        .modifier(AsksForOlder(conversation: conversation, inThread: thread != nil, looking: looking))
                }
                ConversationRows(session: session, conversation: conversation, suspended: suspended,
                                 work: work, scroller: scroller, marked: $marked) { acting = $0 }
                // In a part of the room around an older message, newer ones are fetched as
                // the reader moves down; at the latest, the room as it goes on takes over.
                if at != nil {
                    NewerMessages(conversation: conversation, ready: !looking, scroller: scroller) { onAt(nil) }
                }
                // Where the stack put its end, to keep its height true (ConversationFurniture.swift).
                MessagesEnd(end: stackEnd)
                    .id(stackEnd.turn)
            }
            .onGeometryChange(for: StackEnd.Told.self) { proxy in
                // (In sight: above the foot of the scroll view's bounds, in the stack's own space.)
                StackEnd.Told(end: proxy.frame(in: .scrollView).maxY,
                              inSight: proxy.size.height <= (proxy.bounds(of: .scrollView)?.maxY ?? 0) + 1)
            } action: { stackEnd.stack($0) }
            // (So that it can be told which messages are in sight: ConversationFurniture.swift.)
            .modifier(MessagesInSight())
            .coordinateSpace(.named(StackPlaces.stack))
            .background { ScrollFound(conversation: conversation) }
            .padding(.leading, MessageMeasure.inset.leading)
            // In a thread leave the way down its own space beside the messages. Keep it
            // even at the end so showing the button never rewraps the conversation.
            .padding(.trailing, MessageMeasure.inset.trailing + (thread == nil ? 0 : Touch.least))
            // Under the latest, the place of the line of who is typing, which stands over it
            // (not in a thread, where nobody is said to type): no band of its own between the
            // messages and the box, and nothing moves as people start and stop.
            // (Less the stack's spacing before the mark at its end.)
            .padding(.bottom, messagePadding - Space.xxs)
            .id(Self.all)
        }
        .defaultScrollAnchor(.bottom)
        // (And further up, what is read stays where it is as older messages load above it.)
        .modifier(HoldsThePlaceRead(conversation: conversation))
        // After a cut, follow the latest until the reader moves the messages (CatchingUp.swift).
        // Observe the messages here, before the composer adds the picker's own scroll views.
        .modifier(LatestAfterACut(conversation: conversation, scroller: scroller, all: Self.all, going: looking, enabled: at == nil))
        // Where the messages stand, for the picker under the box to keep them at their end as
        // its height changes (PickerSize.swift).
        .modifier(TellsThePickerTheEnd(room: pickerRoom) { scroller.scrollTo(Self.all, anchor: .bottom) })
        // On the conversation's own ground, under the bars too: black or white in smaltino's
        // own, as iOS's page was; a known scheme's ground in it (Palette.swift, `InChat`).
        .background(InChat.surface)
        .scrollDismissesKeyboard(.interactively)
        .modifier(AllInSight(fits: $allInSight))
        // Who is typing, over the foot of the messages, in the place they keep for it under the
        // latest; scrolled up, the messages run on under it, down to the box. (Not in a thread,
        // as on Android: who is typing may be writing in the room.)
        .overlay(alignment: .bottomLeading) {
            if thread == nil {
                TypingLine(conversation: conversation)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { typingHigh = $0 }
            }
        }
        // Moved up from the end, a button in the corner leads back down (ConversationFurniture.swift):
        // beside the messages in a thread, over them in a room, above what stands on the box.
        // (In a part of the room around an older message, where the box stands in the banner's place.)
        .overlay(alignment: .bottomTrailing) { ToLatest(around: at != nil, downInstead: at != nil && !older) { toLatest() } }
        .messageWork(work, session: session, roomId: roomId, conversation: conversation, scroller: scroller,
                     fits: $allInSight, looking: $looking, marked: $marked, close: close)
        .safeAreaInset(edge: .bottom, spacing: 0) { IdentityBar(session: session, roomId: roomId) }
        .environment(\.roomPeople, RoomPeople(me: session.userId, byId: conversation.people, want: { conversation.want() }))
        .environment(\.showPerson) { person = Looked(id: $0) }
        // The way into the room's call from the word of one that goes on, as the bar over the
        // conversation has it: not while this app is in it, nor in a thread.
        .environment(\.joinCall, callJoining)
        .environment(\.callBack, callingBack)
        // Someone's menu on their name or picture beside a message (PersonMenu.swift).
        .environment(\.personWays, PersonWays(roomId: roomId, facts: personFacts, show: { person = Looked(id: $0, ask: $1) },
                                              mention: boxed ? { mention($0, $1) } : nil, problem: { conversation.tell($0) }))
        // (For others' pictures, which may wait to be asked for in a room anyone may join: PictureRules.swift.)
        .environment(\.roomIsPublic, room?.isPublic ?? true)
        // (In a conversation of two nobody's name or picture stands at their messages: MessageLook.swift.)
        .environment(\.aloneWith, room?.aloneWith)
        // Back from a picture by itself leads here, by the room's name (OwnPicture.swift).
        .environment(\.pictureBackTo, room.map { $0.name.isEmpty ? t("Unnamed room") : $0.name })
        // Measure the safe top of the messages inside ConversationFurniture, below
        // both the pin bar and the way to what is new. This edge stays put as the
        // picker is dragged up from the foot of the conversation (PickerSize.swift).
        .safeAreaInset(edge: .top, spacing: 0) {
            Color.clear.frame(height: 0)
                .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: { pickerRoom.top = $0 }
        }
        // What stands around the messages: the day at the top, the way to what is new, effects.
        .modifier(ConversationFurniture(session: session, roomId: roomId, conversation: conversation, around: at != nil,
                                        looking: looking, scroller: scroller, making: $making, replyTo: draft.replyId, sent: { target in
                                            if let target, draft.replyId == target { write(.new) }
                                            toLatest()
                                        },
                                        work: work, onAt: { place in
                                            if let place, let onPlace { onPlace(place) } else { onAt(place) }
                                        }))
        // (With nothing between: the messages keep their own room under the latest, as on
        // Android and the web, where SwiftUI's own spacing put 8 more there.)
        .safeAreaInset(edge: .bottom, spacing: 0) { below }
        .bar(.top, thread == nil ? room?.replaces : nil) { ContinuesBar(older: $0) }
        // Catching up with the server, or not reaching it (CatchingUp.swift).
        .syncLine(session)
        // (A call is the room's: said over its conversation, not over a thread of it.)
        .safeAreaInset(edge: .top) { if thread == nil { InCallBar(session: session, room: room) } }
        .bar(.top, thread == nil ? CallsAround.of(session, room: room) : nil) { CallsAround(session: session, room: room, told: $0) }
        // Those asking to join, for those who may let them in (Knocking.swift).
        .safeAreaInset(edge: .top) { if thread == nil { JoinRequestsBar(session: session, roomId: roomId) } }
        // A conversation that could not be opened: why, and the way to try again, in its place
        // (States.swift); cross-faded with what was there. While it opens with nothing to show
        // yet: a spinner, after a moment, or at once where "Try again" asked for it.
        .overlay {
            ZStack {
                if let failed = conversation.failed {
                    ErrorView(title: t("Could not open the conversation"), reason: failed) {
                        Task { await conversation.again() }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(InChat.surface)
                    .transition(.opacity)
                } else if conversation.opening && conversation.isEmpty {
                    LoadingView(words: t("Opening…"), atOnce: conversation.attempts > 0)
                        .id(conversation.attempts)
                        .allowsHitTesting(false)
                }
            }
            .motion(Motion.standard(), value: conversation.failed == nil)
        }
        // What could not be done (a message not sent, a reaction not given): said for a
        // moment, as what was done is (Toast.swift), and the conversation stands still.
        .onChange(of: conversation.refusals) { if let refused = conversation.refused { work.tell(refused) } }
        .overlay(alignment: .top) { if looking { LookingForMessage() } }
        .navigationTitle(room?.name ?? "")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            // The bar's height holds a line of the name and one under it, at a size of text it
            // caps. At an accessibility size it is one row, as at the usual sizes (the owner's
            // choice, 2026-12-11; as Android's and the web's): the way back, the room's picture,
            // its name on one line, and "More" (RoomBarButtons.swift); the line under the name
            // left out. Held, the name is shown large and whole. (The name and the line under it
            // stood in a band of their own under the bar, and wrapped: bar and band took a third
            // of the screen.)
            ToolbarItem(placement: .principal) {
                // (As high as the bar's row: iOS gives what stands in the bar only the
                // touches within its frame, and the lock before the room's name takes those
                // over it, RoomLock.swift. The name stays in the middle of it.)
                title(room, oneLine: typeSize.isAccessibilitySize).frame(minHeight: thread == nil ? Touch.least : nil)
            }
            // The call and the search, close together as on Android; at an accessibility size
            // of text in "More", with the room's info (RoomBarButtons.swift).
            ToolbarItem(placement: .topBarTrailing) {
                RoomBarButtons(session: session, room: room, large: typeSize.isAccessibilitySize, narrow: narrowBar,
                               search: {
                                   if let pages { pages(.search(roomId: roomId)) } else { searching = true }
                               },
                               info: { openInfo(nil) }, failed: { work.tell($0) })
            }
            .ofTheRoom(thread)
        }
        // (Where the conversation pushes them as values of its stack's path, `pages`, these
        // stay false: RoomsView.swift, `RoomPage`.)
        .navigationDestination(isPresented: $showingInfo) {
            RoomInfoView(session: session, roomId: roomId, left: close, start: infoAt, pinned: work.pins?.messages.count ?? 0,
                         showPinned: {
                             // What is pinned, from its row in the info: over the conversation, once it is back.
                             showingInfo = false
                             work.showPinnedWhenBack()
                         })
                // (A file's message, gone to from the room's files: RoomFilesPage.swift.)
                .environment(\.showInConversation) { eventId in
                    showingInfo = false
                    work.goWhenBack(to: eventId)
                }
        }
        .navigationDestination(isPresented: $searching) { SearchView(session: session, roomId: roomId) }
        .sheet(item: $person) { PersonSheet(session: session, roomId: roomId, userId: $0.id, start: $0.ask) }
        .task {
            // (Again each time the conversation comes back on screen: it stays as it was left,
            // its timeline kept open.)
            await conversation.open(session, roomId: roomId, at: at, thread: thread)
            // A message that a search found is gone to; the room is opened at one that is
            // not at hand, and one that is not there either cannot be shown. (A thread is
            // looked through as far as it goes: it is the place the message was said in.)
            // Once: back on screen, the reader is where they were, not taken to it again.
            guard let sought, !wentToSought else { return }
            await goTo(sought, in: conversation, around: at != nil, inThread: thread != nil, scroller, fits: $allInSight,
                       looking: $looking, marked: $marked, marking: marking) {
                if at == nil && thread == nil { onAt(sought) } else { conversation.tell(t("That message cannot be shown.")) }
            }
            // (Not where the conversation left the screen meanwhile: gone to when it is back.)
            if !Task.isCancelled { wentToSought = true }
        }
        // What was announced of this room is done with, now that it is open; and while it is
        // on screen, what comes in it is not shown over the app (Push.swift, `willPresent`).
        .onAppear {
            Push.shared.seen(roomId)
            Push.shared.showing(roomId, of: session.userId, in: onScreen)
        }
        // What another app shared, laid ready here when this conversation alone was chosen
        // for it (ShareInbox.swift).
        .modifier(TakesShared(roomId: roomId, enabled: thread == nil, words: $words, picked: $picked, preparing: $preparing) { conversation.tell($0) })
        .onDisappear {
            Push.shared.notShowing(onScreen)
            conversation.leave()
            pendingCall?.cancel()
            pendingCall = nil
            // What plays, and what is being recorded, are this conversation's: left with it.
            // What was said until then lies ready here for when one comes back.
            Sounds.shared.stop()
            recordingBegins = nil
            // (Kept at once: this view goes before its `onChange` would keep it. Not where the
            // account was signed out.)
            let lying = picked
            if let said = endRecording(told: false), AccountsHere.userIdsIfOpen()?.contains(session.userId) != false {
                LaidReady.keep(lying + [said], pickedStickers.map(\.image), in: draftPlace(roomId, thread: thread), for: session.userId)
            }
        }
        .modifier(EndsRecording(going: recording != nil) { endRecording() })
        // While a voice message is recorded: how long it is, and how loud it was just now.
        .task(id: recording != nil) {
            while let going = recording, !Task.isCancelled {
                going.sample()
                recordedFor = going.length
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
        // (A look at an older part of the room is not reading up to there.)
        .modifier(ReadAlong(conversation: conversation, enabled: at == nil))
        // A message sent brings the reader to the latest, from wherever in the conversation
        // they were reading (as in Element): to the foot of all the messages, where the
        // one that was sent comes in and is followed. So does the button in the corner.
        .onChange(of: latestAsked) { scroller.scrollTo(Self.all, anchor: .bottom) }
        // Typed in the box, or emptied by sending: words put there to correct a message are
        // not typing.
        .onChange(of: words) { _, now in
            // Writing is moving on from the message gone to: its mark goes (Found.swift).
            marked = nil
            // (What the user's own hand writes, the box itself tells of: see `entry`.)
            if now.isEmpty { conversation.typed(now) }
            // Kept until it is sent (Drafts.swift); not the new words of a message being corrected.
            if !draft.isEdit { Drafts.keep(now, in: draftPlace(roomId, thread: thread), for: session.userId) }
        }
        // So are the people named in them; not those named in a correction.
        .onChange(of: mentions) { _, now in
            if !draft.isEdit { Drafts.keep(now, in: draftPlace(roomId, thread: thread), for: session.userId) }
        }
        .sheet(item: $acting, onDismiss: {
            then?()
            then = nil
        }) { message in
            MessageActions(
                message: message,
                mayDeleteOthers: conversation.mayDeleteOthers,
                react: { key, shortcode in Task { await conversation.react(message, key, shortcode: shortcode) } },
                reply: { then = { write(.reply(message)) } },
                edit: { then = { write(.edit(message)) } },
                delete: { reason in Task { await conversation.delete(message, reason: reason) } },
                work: work,
                posting: conversation.posting)
        }
        // The way into a thread, from under a message and from what can be done with one;
        // none from a thread (ThreadView.swift).
        .modifier(LeadsToThreads(session: session, roomId: roomId, enabled: thread == nil))
    }

    /// The name all the messages together go by, for going to the foot of them.
    private static let all = "messages"

    /// Sets the box to answer or correct a message, or back to a new one.
    private func write(_ next: Draft) {
        if case .edit = draft {
            boxPreview.start()
            let before = aside
            words = before
            // Its link anew, also where those are the very words the box had (which then
            // do not change, and so are not followed by themselves).
            followLink(before)
            // With the people named in them, as they were kept.
            mentions = Drafts.mentions(of: draftPlace(roomId, thread: thread), for: session.userId)
        }
        if case let .edit(message) = next {
            // The preview the message went with, before its words are in the box.
            boxPreview.start(for: message)
            aside = words
            words = message.typed ?? messageText(message.body).text
        }
        draft = next
        if next.isNew {
            // A correction that could not be sent, and waited for the box to be free.
            takeBack()
        } else {
            hand.focus()
        }
    }

    /// (A voice message recorded here goes by itself, from its own row: `recorded`.)
    private var sendableFiles: [Picked] { draft.isEdit ? [] : picked.filter { $0.attachment.voice == nil } }
    /// The voice message that was recorded here and waits to be listened to, sent or deleted.
    private var recorded: Picked? { draft.isEdit ? nil : picked.first { $0.attachment.voice != nil } }
    private var sendableStickers: [PickedSticker] { draft.isNew ? pickedStickers : [] }

    /// Keeps what lies ready above the box with this conversation's draft (LaidReady.swift).
    private func keepReady() {
        LaidReady.keep(picked, pickedStickers.map(\.image), in: draftPlace(roomId, thread: thread), for: session.userId)
    }

    /// What was sent and could not go, given back to the box of this conversation.
    private func giveBack(_ one: GivenBack.Unsent) {
        GivenBack.shared.give(one, to: draftPlace(roomId, thread: thread), for: session.userId)
    }

    /// Takes back what could not be sent: before whatever was written and chosen since.
    private func takeBack() {
        for one in GivenBack.shared.take(from: draftPlace(roomId, thread: thread), for: session.userId) {
            if one.draft.isEdit {
                // (The message corrected again, what was in the box put aside. Where something
                // else is answered or corrected by now, after that: `write`.)
                guard draft.isNew else {
                    GivenBack.shared.keep(one, for: draftPlace(roomId, thread: thread), of: session.userId)
                    continue
                }
                write(one.draft)
                words = one.text
                continue
            }
            if draft.isNew, words.trimmed.isEmpty, picked.isEmpty { draft = one.draft }
            picked.insert(contentsOf: one.files, at: min(cameBack.files, picked.count))
            cameBack.files += one.files.count
            pickedStickers.insert(contentsOf: one.stickers.map(PickedSticker.init), at: min(cameBack.stickers, pickedStickers.count))
            cameBack.stickers += one.stickers.count
            guard !one.text.isEmpty else { continue }
            let now = draft.isEdit ? aside : words
            let before = !cameBack.words.isEmpty && now.hasPrefix(cameBack.words) ? cameBack.words : ""
            let since = String(now.dropFirst(before.count)).trimmed
            cameBack.words = before.isEmpty ? one.text : "\(before)\n\(one.text)"
            let all = since.isEmpty ? cameBack.words : "\(cameBack.words)\n\(since)"
            if draft.isEdit { aside = all } else { words = all }
            mentions = one.mentions + mentions
        }
    }

    private func send() {
        guard !queuingReplyFiles, preparing == 0 else { return }
        let originalWords = words
        let text = words.trimmed
        let files = sendableFiles
        let stickers = sendableStickers.map(\.image)
        guard !text.isEmpty || !files.isEmpty || !stickers.isEmpty else { return }
        let what = draft
        let named = mentions
        // The preview of its link goes with words alone, not with a file's caption.
        let preview = files.isEmpty && stickers.isEmpty ? boxPreview.choice : nil
        let replyFiles = what.replyId != nil && !files.isEmpty
        // (This conversation, held for the send: from an older part of the room the view is
        // made anew at the latest, with a conversation of its own.)
        let conversation = self.conversation
        if replyFiles {
            // Until the core accepts each file, it can still be retried from this reply.
            queuingReplyFiles = true
        } else {
            words = ""
            mentions = []
            cameBack = ("", 0, 0)
            if !files.isEmpty { picked = [] }
            if !stickers.isEmpty { pickedStickers = [] }
            // (Before the box is set back: after a correction it has what was written before
            // it again, whose link it follows.)
            boxPreview.start()
            write(.new)
        }
        // Not for the new words of a message: those stand where the message does. (After its
        // place among what is sent, below: from an older part of the room the latest is opened,
        // and what is sent goes out through this part, which stays open for it.)
        defer { if !what.isEdit && !replyFiles { toLatest() } }
        // In its place among what is sent in the room, files and all, whatever is made ready
        // before the core is called (SendOrder.swift).
        SendOrder.run(in: roomId) {
            defer { if replyFiles { queuingReplyFiles = false } }
            if files.isEmpty && stickers.isEmpty {
                // A command such as "/invite" or "/topic" is done and not sent; anything else
                // goes out as a message. A caption and what a message is corrected to are
                // never commands.
                if !what.isEdit, text.hasPrefix("/") {
                    do {
                        let outcome = try await session.client.runCommand(roomId: roomId, text: text)
                        if outcome.done { return commanded(outcome) }
                    } catch {
                        conversation.tell(said(error))
                        // Not lost: back in the box.
                        giveBack(.init(draft: what, text: text, mentions: named))
                        return
                    }
                }
                let gone = await conversation.send(text, as: what, naming: named, preview: preview)
                if !gone { giveBack(.init(draft: what, text: text, mentions: named)) }
                return
            }
            // The words go under the first file; the others follow it.
            for (index, file) in files.enumerated() {
                let one = file.attachment
                let accepted = await conversation.send(Attachment(
                    filename: one.filename, mime: one.mime, bytes: one.bytes, width: one.width, height: one.height,
                    duration: one.duration, caption: index == 0 && !text.isEmpty ? text : nil,
                    thumbnail: one.thumbnail, voice: one.voice), replyingTo: what.replyId)
                if replyFiles {
                    guard accepted else { return }
                    picked.removeAll { $0.id == file.id }
                    if index == 0, draft.replyId == what.replyId, words == originalWords {
                        words = ""
                        mentions = []
                    }
                } else if !accepted {
                    giveBack(.init(text: index == 0 ? text : "", mentions: index == 0 ? named : [], files: [file]))
                }
            }
            if replyFiles, draft.replyId == what.replyId, words.isEmpty, picked.isEmpty, preparing == 0 {
                write(.new)
                toLatest()
            }
            for (index, sticker) in stickers.enumerated() {
                // A sticker cannot carry words: with words it goes as the picture it is.
                if index == 0, files.isEmpty, !text.isEmpty,
                   let bytes = try? await session.client.media(source: mediaSource(sticker.url)) {
                    let gone = await conversation.send(Attachment(
                        filename: sticker.body.isEmpty ? sticker.name : sticker.body, mime: sticker.mime ?? "image/png", bytes: bytes,
                        width: sticker.width, height: sticker.height, duration: nil, caption: text, thumbnail: nil, voice: nil))
                    if !gone { giveBack(.init(text: text, mentions: named, stickers: [sticker])) }
                } else if await !conversation.send(sticker) {
                    giveBack(.init(stickers: [sticker]))
                }
            }
        }
    }

    /// What a command that was done leads to: "/help" lists the commands; "/part" leaves
    /// this room; "/join" and "/msg" lead to another.
    private func commanded(_ outcome: Commanded) {
        if !outcome.help.isEmpty {
            commands = outcome.help
        } else if let next = outcome.room {
            openRoom(next)
        } else if outcome.left {
            close()
        }
    }

    /// Reads what was chosen, to go with the next message.
    private func take(_ reading: @escaping () async -> [Picked?]) {
        preparing += 1
        Task {
            let read = await reading()
            picked += read.compactMap { $0 }
            if read.contains(where: { $0 == nil }) { conversation.tell(t("A file could not be read.")) }
            preparing -= 1
        }
    }

    /// Takes a photo or a video with the camera, once the user lets the app use it; what was
    /// taken is laid ready as a picked file is.
    private func camera(_ take: CameraTake) {
        Task {
            if let refusal = await Camera.refusal() { return conversation.tell(refusal) }
            #if DEBUG
            if Camera.standsIn {
                let made = await Camera.standIn(take)
                return taken(made)
            }
            #endif
            hand.blur()
            taking = take
        }
    }

    /// What the camera took, as a file; nothing when it was given up.
    private func taken(_ file: URL?) {
        taking = nil
        guard let file else { return }
        preparing += 1
        Task {
            if let read = await readPicked(file) {
                picked.append(read)
            } else {
                conversation.tell(t("What the camera took could not be read."))
            }
            try? FileManager.default.removeItem(at: file)
            preparing -= 1
        }
    }

    /// The start of a name after "@", where the cursor stands in what is written (which
    /// need not be its end): someone is being named.
    private var naming: String? {
        beforeCursor.firstMatch(of: #/(?:^|\s)@([^\s@]*)$/#).map { String($0.1) }
    }

    /// What stands before the cursor.
    private var beforeCursor: String {
        let all = words as NSString
        return all.substring(to: min(hand.selection.location, all.length))
    }

    /// The room's people that fit the name being written, a few at most.
    private var fitting: [Member] {
        guard let naming else { return [] }
        return Array(conversation.members.filter { member in
            !member.isOwn && member.membership == .joined
                && (naming.isEmpty || [member.displayName, localpart(member.userId)].compactMap { $0 }
                    .contains { $0.localizedCaseInsensitiveContains(naming) })
        }.prefix(5))
    }

    /// Names `member` in full in place of what was typed of their name; the message will
    /// point at them.
    private func name(_ member: Member) {
        let word = "@" + (member.displayName ?? localpart(member.userId))
        // In place of what was typed of it, with the cursor behind it, and whatever stood
        // after the cursor still after it.
        let before = String(beforeCursor.dropLast((naming?.count ?? 0) + 1)) + word + " "
        let all = words as NSString
        let after = all.substring(from: min(hand.selection.location, all.length))
        mentions.append(Mention(userId: member.userId, text: word))
        hand.set(before + String(after.drop { $0 == " " }), selected: NSRange(location: (before as NSString).length, length: 0))
    }

    /// Whether there is a box to write in under the messages.
    private var boxed: Bool { work.chosen == nil && !older && room?.replacedBy == nil && conversation.posting.mayPost }

    /// Whether an older part of the room is shown with the banner in the box's place, which
    /// leads back to the latest. Not where something is written there: an answer or a
    /// correction chosen in it, or what was in the box already (words, files, a recording).
    /// Then the box is there, as in Element X, without the view moving; the way back is the
    /// button in the corner, and what is sent leads there. As on Android and the web.
    private var older: Bool {
        let filled = !words.trimmed.isEmpty || !picked.isEmpty || !pickedStickers.isEmpty || recording != nil
        return at != nil && !(room?.replacedBy == nil && (!draft.isNew || filled))
    }

    /// Brings the reader to the latest message: in a part of the room around an older one,
    /// the room is opened at it.
    private func toLatest() {
        guard at != nil else {
            latestAsked += 1
            return
        }
        // What the box holds now is what the view at the latest opens with: kept here, as
        // this view goes before its `onChange`s would keep it (emptied by sending, say).
        let place = draftPlace(roomId, thread: thread)
        if !draft.isEdit {
            Drafts.keep(words, in: place, for: session.userId)
            Drafts.keep(mentions, in: place, for: session.userId)
        }
        keepReady()
        onAt(nil)
    }

    /// Names someone where the cursor stands, from their menu among the messages
    /// (PersonMenu.swift), as if they had been chosen after an "@".
    private func mention(_ userId: String, _ name: String) {
        let word = "@" + name
        let lead = beforeCursor.isEmpty || beforeCursor.last?.isWhitespace == true ? "" : " "
        mentions.append(Mention(userId: userId, text: word))
        hand.insert(lead + word + " ")
    }

    /// Under the conversation: the box to write in. (Who is typing stands over the foot of the
    /// messages: `TypingLine`.)
    private var below: some View {
        VStack(spacing: 0) {
            if work.chosen != nil {
                // While messages are chosen to be forwarded: how many, and the way on.
                ChosenBar(session: session, work: work)
            } else if older {
                // An older part of the room, with nothing being written in it: the way back is here.
                OlderPart { onAt(nil) }
            } else if room?.replacedBy != nil {
                // Nor in a room that another took the place of: the way on is here.
                Replaced(session: session, roomId: roomId)
            } else if suspended {
                // Nor while the account is suspended: the box's place says so (Restricted.swift).
                SuspendedBanner(placement: .foot)
            } else if conversation.posting.heldBack {
                // Nor while somebody's changed identity holds back what is sent: what happened,
                // and the ways to settle it, stand here (`IdentityBar`).
                EmptyView()
            } else if !conversation.posting.mayPost {
                // Nor where only some members write (an announcement room, or one where the
                // user was muted): a line, until the room's power levels let them.
                Banner(tone: .info, text: t("Only some members can write in this conversation."), symbol: "lock",
                       placement: .foot, id: "may-not-post")
            } else {
                composer
            }
        }
        // On the conversation's own ground, as on Android and the web; and in its own colours,
        // the picker in the keyboard's place too (Palette.swift, `InChat`).
        .background(InChat.surface)
        .environment(\.inChat, true)
        // (What the picker under the box measures its height against: PickerSize.swift.)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { pickerRoom.below = $0 }
    }

    /// Whether the preview of a link written in the box comes by itself: where the server
    /// can read the room anyway, or where the user let it learn links from encrypted rooms.
    /// Elsewhere it is offered (BoxPreview.swift).
    private var previewsByThemselves: Bool {
        !(room?.isEncrypted ?? true) || ConversationChoices.shared.previewsSealed
    }

    /// (`written`: the words the box is being given, where they are not in it yet.)
    private func followLink(_ written: String? = nil) {
        boxPreview.follow(written ?? words, session: session, roomId: roomId, automatic: previewsByThemselves,
                          sealedToo: ConversationChoices.shared.previewsSealed)
    }

    private var composer: some View {
        // The people offered for a name over the box, as many as there is room for, the rest
        // scrolled to: laid out after the box, which keeps the words being written in sight
        // and leaves them one and a half rows (`OffersOverBox`, ComposerRow.swift). With the
        // keyboard up, an answer's card in the box and a few lines written, five of them took
        // all the room there was: the box was pressed to a few points and pushed under the
        // keyboard. As on Android.
        OffersOverBox(rows: fitting.count) {
            if !fitting.isEmpty {
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        // Each with their address, as someone is everywhere: a row of two lines.
                        ForEach(fitting, id: \.userId) { member in
                            let shown = member.displayName ?? localpart(member.userId)
                            ListRow(shown, supporting: member.userId,
                                    leading: .picture(session, id: member.userId, name: shown, mxc: member.avatarUrl)) { name(member) }
                                .accessibilityIdentifier("person \(shown)")
                        }
                    }
                    .padding(.top, Space.xs)
                }
                .scrollBounceBehavior(.basedOnSize)
                // (At the top again for other letters of a name.)
                .id(naming ?? "")
                .accessibilityElement(children: .contain)
                .accessibilityLabel(t("People to name"))
                .layoutValue(key: Offers.self, value: true)
            }
            VStack(spacing: 0) {
                if preparing > 0 {
                    LoadingInline(words: t("Getting the file ready…"), inset: false)
                        .padding(.top, Space.xs)
                        .accessibilityIdentifier("preparing")
                }
                if !sendableFiles.isEmpty || !sendableStickers.isEmpty {
                    PickedRow(picked: sendableFiles, stickers: sendableStickers, session: session,
                              remove: { gone in picked.removeAll { $0.id == gone.id } },
                              removeSticker: { gone in pickedStickers.removeAll { $0.id == gone.id } })
                } else if recording == nil && recorded == nil {
                    // The preview of the link written, to go along with the words (BoxPreview.swift).
                    BoxPreviewCard(session: session, box: boxPreview, automatic: previewsByThemselves) {
                        boxPreview.ask(session: session, roomId: roomId)
                    }
                }
                if let recording {
                    recorder(recording)
                } else if let recorded {
                    // (What it will be an answer to, if one is being given.)
                    if let card = draft.card {
                        DraftCard(heading: card.heading, words: card.words, line: draft.line ?? "") { write(.new) }
                            .padding([.horizontal, .top], Space.s)
                    }
                    RecordedPreview(voice: recorded) {
                        picked.removeAll { $0.id == recorded.id }
                        Haptics.done()
                    } send: {
                        sendRecorded(recorded)
                    } tell: {
                        conversation.tell($0)
                    }
                    .id(recorded.id)
                } else {
                    // The photo just taken, just above the box: touched, it lies ready as one
                    // chosen in the panel behind the plus does; it is not sent by itself.
                    if !draft.isEdit, let fresh = justTaken.asset {
                        JustTakenChip(picture: justTaken.picture) {
                            justTaken.done()
                            take { [await readPicked(fresh)] }
                        } dismiss: {
                            justTaken.done()
                        }
                    }
                    entry
                    // The formatting bar: between the box and the keyboard, where iOS's own apps
                    // have theirs. (Above the box, iOS's menu for what is selected would cover it.)
                    if formatting { FormattingBar(hand: hand) { formatting = false } }
                    // Under the box, in the keyboard's place: an emoji goes where the cursor
                    // stands, and the picker stays for more; a sticker or a GIF lies ready above
                    // the box like a file, to be sent with "Send", with words or without.
                    if picking {
                        ComposerPicker(
                            session: session, roomId: roomId, onlyEmoji: !draft.isNew,
                            emoji: { hand.insert($0) },
                            erase: { hand.erase() },
                            sticker: {
                                pickedStickers.append(PickedSticker(image: $0))
                                picking = false
                            },
                            gif: {
                                picked.append($0)
                                picking = false
                            },
                            room: pickerRoom, messagePadding: messagePadding)
                    }
                }
            }
        }
        // How high the keyboard stands when it comes up for the box, for the picker to open as tall.
        .keepsKeyboardHeight()
        // A photo just taken is looked for as the conversation opens, and as the app comes back
        // to the front, from the camera, say.
        .task(id: roomId) { await justTaken.look() }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
            Task { await justTaken.look() }
        }
        .motion(Motion.standard(), value: justTaken.asset?.localIdentifier)
        // The preview of the link written follows the words (BoxPreview.swift), where the
        // server makes previews: it says so once a session, and the core keeps what it said.
        .onChange(of: words, initial: true) { followLink() }
        .onChange(of: previewsByThemselves) { followLink() }
        .task(id: roomId) {
            boxPreview.made = await session.client.previewsAvailable()
            followLink()
        }
        .motion(Motion.standard(), value: boxPreview.showing(automatic: previewsByThemselves))
        // Like the words, what lies ready waits with its conversation, also over a new start of
        // the app (LaidReady.swift): what was kept comes back in its own time, before anything
        // laid ready since.
        .task {
            let back = await LaidReady.restored(draftPlace(roomId, thread: thread), for: session.userId)
            if !back.files.isEmpty { picked = back.files.filter { one in !picked.contains { $0.id == one.id } } + picked }
            if !back.stickers.isEmpty { pickedStickers = back.stickers.map(PickedSticker.init) + pickedStickers }
        }
        .onChange(of: picked.map(\.id)) { keepReady() }
        .onChange(of: pickedStickers.map(\.id)) { keepReady() }
        // What was sent from here and could not go (GivenBack.swift).
        .onChange(of: GivenBack.shared.given(to: draftPlace(roomId, thread: thread), for: session.userId), initial: true) { takeBack() }
        .sheet(isPresented: Binding(get: { commands != nil }, set: { if !$0 { commands = nil } })) {
            CommandList(commands: commands ?? [])
        }
        .fullScreenCover(item: $taking) { take in
            CameraView(take: take) { taken($0) }.ignoresSafeArea()
        }
        .onChange(of: naming != nil) { if naming != nil { conversation.want() } }
        // The people are asked for at the first "@" in the box, wherever it stands, and at
        // once for words with one that come back with the conversation: a name typed out in
        // full is a pill when it is done (`typedNames`), which needs them. Not when the
        // conversation opens: in a room of thousands that is a long list, fetched for nothing
        // where no one is named.
        .onChange(of: words.contains("@"), initial: true) { if words.contains("@") { conversation.want() } }
        .photosPicker(isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: 10,
                      matching: .any(of: [.images, .videos]))
        .onChange(of: photos) {
            let chosen = photos
            guard !chosen.isEmpty else { return }
            photos = []
            take { var read: [Picked?] = []; for item in chosen { read.append(await readPicked(item)) }; return read }
        }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            guard case let .success(urls) = result, !urls.isEmpty else { return }
            take { var read: [Picked?] = []; for url in urls { read.append(await readPicked(url)) }; return read }
        }
    }

    /// What can go with a message besides words, in the panel the plus opens from below
    /// (AttachPanel.swift): for a new message the newest photos and videos of the device, iOS's
    /// picker for the others, a photo or a video taken now, any file, a poll or a place; and
    /// marks for bold, a list and so on, over the box. A correction offers the formatting bar.
    private var attach: some View {
        Button {
            // (The keyboard would stand over the panel.)
            hand.blur()
            attaching = true
        } label: {
            // A plain plus, as on Android and the web.
            ComposerGlyph(symbol: "plus")
                .accessibilityLabel(t("Attach"))
        }
        .buttonStyle(.pressed)
        .accessibilityIdentifier("attach")
        .sheet(isPresented: $attaching, onDismiss: {
            let then = afterAttaching
            afterAttaching = nil
            then?()
        }) {
            AttachPanel(editing: draft.isEdit, formatting: formatting) { choice in
                // What the button does follows once the panel is gone: iOS shows one sheet at
                // a time.
                afterAttaching = { attached(choice) }
                attaching = false
            } add: { assets in
                attaching = false
                take { var read: [Picked?] = []; for asset in assets { read.append(await readPicked(asset)) }; return read }
            }
        }
    }

    /// What a button of the panel behind the plus does: what its item in the menu there did.
    private func attached(_ choice: AttachChoice) {
        switch choice {
        case .gallery: choosingPhotos = true
        case .camera: camera(.photo)
        case .video: camera(.video)
        case .file: choosingFiles = true
        case .poll: making = .poll
        case .location: making = .location
        case .formatting: formatting.toggle()
        }
    }

    private var entry: some View {
        // As on Android and the web, in WhatsApp's form: one filled box, the plus and the
        // emoji inside it at its foot and the words between them, and the button that sends
        // or records beside it (ComposerRow.swift). Each button 48 points square at the box's
        // foot, as on Android (ComposerButtons.swift).
        ComposerRow {
            // What is answered or corrected: a card at the top of the box, 8 points inside
            // its edge, as on Android; the words 12 under it.
            if let card = draft.card {
                DraftCard(heading: card.heading, words: card.words, line: draft.line ?? "") { write(.new) }
                    .padding([.horizontal, .top], Space.s)
            }
        } attach: {
            attach
        } field: {
            // The words: no higher than a line of writing needs, and 12 points over and under
            // it, at least 48 high, a line of them in the middle of it, level with the buttons.
            // That room is the box's view's own (ComposerBox.swift, `hold`): a touch anywhere
            // in it gives the box the keyboard.
            ComposerBox(
                text: $words, hand: hand, mentions: mentions, members: conversation.members,
                typed: { conversation.typed($0) },
                // The keyboard coming up for the box puts the picker away: one or the other.
                focused: { has in
                    if has { picking = false }
                },
                handed: { pictures in
                    guard !draft.isEdit else {
                        return conversation.tell(t("A picture can't be added while editing a message."))
                    }
                    take { var read: [Picked?] = []; for one in pictures { read.append(await readPicked(one)) }; return read }
                })
                .overlay(alignment: .topLeading) {
                    if words.isEmpty {
                        Text(sendableFiles.isEmpty && sendableStickers.isEmpty ? t("Message…") : t("Add a few words"))
                            .modifier(InChatWords())
                            .foregroundStyle(InChat.onSurfaceVariant)
                            .lineLimit(1)
                            .padding(.leading, Space.xs)
                            .padding(.top, hand.wordsTop)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                }
        } emoji: {
            // Emoji, and for a new message GIFs and stickers too: all behind one button. The
            // picker takes the keyboard's place, and the keyboard the picker's; its drawing,
            // a smile or a keyboard, cross-fades into the other (`Swapping`).
            Button {
                if !picking { hand.blur() }
                picking.toggle()
            } label: {
                Swapping(picking) { picking in
                    ComposerGlyph(symbol: picking ? "keyboard" : "face.smiling")
                }
                .accessibilityLabel(t("Emoji"))
            }
            .buttonStyle(.pressed)
            .accessibilityAddTraits(picking ? .isSelected : [])
            .accessibilityIdentifier("emoji-button")
        } main: {
            // With nothing written and nothing picked, the button records instead of sending:
            // both filled, in the same place, as on Android; the one cross-fades into the other.
            Swapping(words.trimmed.isEmpty && picked.isEmpty && pickedStickers.isEmpty && draft.isNew) { records in
                if records {
                    Button(action: record) {
                        ComposerRound(symbol: "mic")
                            .accessibilityLabel(t("Record a voice message"))
                    }
                    .buttonStyle(.pressed)
                    .accessibilityIdentifier("record")
                } else {
                    Button(action: send) {
                        Group {
                            if draft.isEdit { ComposerRound(symbol: "checkmark") } else { ComposerSend() }
                        }
                        .accessibilityLabel(draft.isEdit ? t("Save") : t("Send"))
                    }
                    .buttonStyle(.pressed)
                    .disabled(preparing > 0 || queuingReplyFiles || (words.trimmed.isEmpty && sendableFiles.isEmpty && sendableStickers.isEmpty))
                    .accessibilityIdentifier("send")
                }
            }
        }
        // (12 points from the screen's edge to the box, and 8 to the filled button's square:
        // its circle 12 from the edge, as on Android.)
        .padding(.leading, Space.m)
        .padding(.trailing, Space.s)
        .padding(.vertical, Space.s)
    }

    /// In place of the box while a voice message is recorded: for how long, and the ways
    /// out of it. As on Android: the time where the box was, then a plain cross and the
    /// filled button that stops, where the microphone was. Stopped, it is there to be
    /// listened to, and goes from there (`RecordedPreview`).
    private func recorder(_ going: Recording) -> some View {
        HStack(spacing: Space.s) {
            Text(t("Recording {time}", ["time": played(recordedFor)]))
                .font(.bodyLarge.monospacedDigit())
                .foregroundStyle(Theme.error)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityAddTraits(.updatesFrequently)
                .accessibilityIdentifier("recording")
            Button {
                guard recording === going else { return }
                recording = nil
                going.cancel()
                Haptics.done()
            } label: {
                ComposerGlyph(symbol: "xmark", size: 15)
                    .accessibilityLabel(t("Cancel"))
            }
            .buttonStyle(.pressed)
            .accessibilityIdentifier("record-cancel")
            Button {
                guard recording === going else { return }
                endRecording()
                Haptics.done()
            } label: {
                ComposerRound(symbol: "stop.fill", size: 16)
                    .accessibilityLabel(t("Stop recording"))
            }
            .buttonStyle(.pressed)
            .accessibilityIdentifier("record-stop")
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
    }

    /// Ends the recording, if one goes on: what was said lies ready, to be listened to.
    @discardableResult private func endRecording(told: Bool = true) -> Picked? {
        guard let going = recording else { return nil }
        recording = nil
        do {
            let voice = try going.finish()
            picked.append(voice)
            return voice
        } catch {
            NSLog("smaltino: the recording could not be finished: \(said(error))")
            if told { conversation.tell(t("Nothing was recorded.")) }
            return nil
        }
    }

    /// Sends the voice message that was listened to, by itself: as an answer, where one is
    /// being given. In its place among what is sent in the room (SendOrder.swift).
    private func sendRecorded(_ voice: Picked) {
        guard picked.contains(where: { $0.id == voice.id }) else { return }
        let what = draft
        let conversation = self.conversation
        picked.removeAll { $0.id == voice.id }
        if !what.isNew { draft = .new }
        Haptics.done()
        SendOrder.run(in: roomId) {
            // (Not lost where it could not go: it lies ready again, to be listened to.)
            if await !conversation.send(voice.attachment, replyingTo: what.replyId) {
                giveBack(.init(draft: what, files: [voice]))
            }
        }
        toLatest()
    }

    /// Begins a voice message, once the user lets the app hear the microphone.
    private func record() {
        // (Once: another touch while it begins does nothing more.)
        guard recordingBegins == nil, recording == nil, recorded == nil else { return }
        let asked = UUID()
        recordingBegins = asked
        Task {
            defer { if recordingBegins == asked { recordingBegins = nil } }
            #if DEBUG
            let touched = ContinuousClock.now
            #endif
            guard await Recording.allowed() else {
                conversation.tell(t("Without the microphone there is nothing to record. iOS's settings for this app can allow it."))
                return
            }
            // One sound at a time: what was playing gives way.
            Sounds.shared.stop()
            do {
                let began = try await Recording.start()
                // The conversation left while it began: nothing is recorded out of sight.
                guard recordingBegins == asked else { return began.cancel() }
                recordedFor = 0
                recording = began
                #if DEBUG
                ToldForTests.note("record-start", since: touched)
                #endif
                // (Felt as it begins, sent and thrown away, as on Android.)
                Haptics.done()
            } catch {
                NSLog("smaltino: recording could not begin: \(error)")
                conversation.tell(t("The microphone could not be used."))
            }
        }
    }
}

/// The rows of a conversation, in a stack of them: the only part of its page that reads its
/// items. A change to them (a receipt that moved, a reaction, a message that came) evaluates
/// these, and draws again the rows whose items it changed; not the page around them, with
/// its bars, box, banners and overlays, which it did at every change: 12 ms of SwiftUI's at
/// 780 items, in a debug build (3 December 2026).
private struct ConversationRows: View {
    let session: Session
    let conversation: Conversation
    /// Whether the account is suspended: a reaction is said not to work.
    let suspended: Bool
    let work: MessageWork
    let scroller: ScrollViewProxy
    /// The message gone to, while it is marked (Found.swift).
    @Binding var marked: String?
    /// Offers what can be done with a message. (A closure, new at every evaluation of the
    /// page, which evaluates these rows with it, as when they were part of it. Handed a
    /// binding instead, they were evaluated only for what they read, and a link to a message
    /// at hand, followed with the keyboard up, led back down to the latest as the message was
    /// reached: MessageActionTests' links, 10 times in 12, 3 December 2026.)
    let act: (Message) -> Void
    @Environment(\.roomIsPublic) private var roomIsPublic
    @Environment(\.aloneWith) private var aloneWith
    @Environment(Furniture.self) private var furniture: Furniture?

    var body: some View {
        let items = conversation.items
        let latestSent = latestWithServer(items)
        let offerBy = offerBy(items)
        ForEach(conversation.changes.rows(items)) { row in
            let index = row.index
            let item = items[index]
            if let line = row.line {
                RoomChangesLine(line: line) { turn(line) }
                    .modifier(StandsAt(id: row.id, standing: conversation.standing))
            } else { Group {
                ItemView(session: session, item: item,
                         before: index > 0 ? items[index - 1].message : nil,
                         act: act,
                         // (Suspended, or where only some members react: who gave which can
                         // still be looked at; giving is said not to work. One's own is taken
                         // back also where somebody's changed identity holds back what is sent:
                         // that is a deletion.)
                         react: { message, key in
                             let own = message.reactions.contains { $0.key == key && $0.own }
                             if suspended {
                                 conversation.tell(suspendedWords())
                             } else if conversation.posting.heldBack && !own {
                                 conversation.tell(t("Until you verify them again or withdraw the verification, nothing is sent here."))
                             } else if !conversation.posting.mayReact && !conversation.posting.heldBack {
                                 conversation.tell(t("Only some members can react in this conversation."))
                             } else {
                                 Task { await conversation.react(message, key) }
                             }
                         })
                    // (Drawn again only where what it shows changed: TimelineChanges.swift.)
                    .equatable()
                    .found(marked != nil && item.message?.eventId == marked) { marked = nil }
                    .worked(item, session: session, by: work, latest: item.id == latestSent)
                // The choice of when pictures show, by the latest that waits (MediaOffer.swift).
                if item.id == offerBy {
                    MediaOffer(session: session)
                        .padding(.leading, MessageMeasure.gutter(alone: aloneWith) - MessageMeasure.across)
                        .padding(.vertical, Space.xs)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .modifier(Arrives(now: conversation.justCame(item.id)))
            .modifier(StandsAt(id: item.id, standing: conversation.standing))
            }
        }
        // Who sent a message is in doubt, or someone's identity changed (Shields.swift).
        .environment(\.messageShields, shields(in: items))
        // Who shared a message sent before the user came (SharedHistory.swift).
        .environment(\.messageSharers, sharers(in: items))
        // What the room keeps pinned (PinnedPage.swift).
        .environment(\.pinnedMessages, Set((work.pins?.messages ?? []).map(\.eventId)))
        // The conversation or thread these rows belong to. Read its items only when
        // opening a picture, so receipts do not make every thumbnail render again.
        .environment(\.mediaConversation, conversation)
    }

    /// Opens changes of the room that stand in one line, or closes them. Further up in the
    /// conversation the line stays where it is, with what is over it; at the end iOS keeps to the
    /// end, as for whatever comes there, and where that takes the line itself out of sight, it is
    /// brought back to the top.
    private func turn(_ line: RoomChanges.Line) {
        if line.open, let marked, line.changes.contains(marked) { self.marked = nil }
        conversation.changes.turn(line)
        guard !line.open else { return }
        guard let furniture, #available(iOS 18.0, *) else {
            // (iOS 17 does not say what is in sight: it is asked to bring the line there by the
            // shortest way, which is none where it is.)
            Task {
                try? await Task.sleep(for: .milliseconds(150))
                scroller.scrollTo(line.id)
            }
            return
        }
        Task {
            try? await Task.sleep(for: .milliseconds(150))
            let inSight = furniture.inSight
            guard !inSight.isEmpty, !inSight.contains(line.id) else { return }
            scroller.scrollTo(line.id, anchor: .top)
        }
    }

    /// The item the choice of when pictures show is offered by, while it is offered: the
    /// latest message with a picture or a video that waits. As on Android and the web.
    private func offerBy(_ items: [TimelineItem]) -> String? {
        guard mediaOffered(), mediaHidden(Shown.shared.rules, roomIsPublic: roomIsPublic, own: false) else { return nil }
        return items.last { item in
            guard let message = item.message else { return false }
            return waitsInMessage(message, roomIsPublic: roomIsPublic)
        }?.id
    }

    /// The latest event the server has: if it is the user's own message, it carries the mark
    /// that says so (MessageLook.swift, `SentMark`), as on Android.
    private func latestWithServer(_ items: [TimelineItem]) -> String? {
        items.last {
            guard case let .event(_, eventId, _, _, _, _, _, _, _, _, sendState, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _) = $0, eventId != nil else { return false }
            switch sendState {
            case .sending, .failed: return false
            default: return true
            }
        }?.id
    }
}

/// Mark a live conversation read while it is on screen. The first items may arrive
/// before the timeline can send receipts. If the app leaves the screen in between
/// (or keeps syncing during a call), wait until it comes back. Observe the last ID
/// here so the page around the conversation need not update on every message.
private struct ReadAlong: ViewModifier {
    let conversation: Conversation
    let enabled: Bool
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        let reading = enabled && phase == .active && conversation.timeline != nil
        content.onChange(of: reading ? conversation.lastId : nil, initial: true) { _, last in
            guard last != nil, let timeline = conversation.timeline else { return }
            Task { try? await timeline.markAsRead() }
        }
    }
}

/// One item of a conversation: a message, a line of narration, a day's line or where the
/// reading stopped.
struct ItemView: View {
    let session: Session
    let item: TimelineItem
    /// The message just above, if it is one: a run of one sender's messages shows their
    /// name and picture once.
    let before: Message?
    /// Offers what can be done with a message.
    let act: (Message) -> Void
    /// Adds the user's reaction to a message, or takes it back.
    let react: (Message, String) -> Void

    var body: some View {
        // (As Android and the web have them: MessageLook.swift.)
        switch item {
        case let .dateDivider(_, timestamp):
            ConversationDivider(words: dayLabel(timestamp))
                .modifier(DayLineLeads())
        case .readMarker:
            ConversationDivider(words: t("New"))
                .modifier(NewLineWatched())
        case .timelineStart:
            EmptyView()
        case .event:
            if let message = item.message {
                if let line = narration(message.body, sender: message.who, own: message.isOwn) {
                    NarrationLine(session: session, message: message, line: line)
                } else {
                    MessageView(session: session, message: message, first: begins(message), thread: item.threadUnder,
                                act: act, react: react)
                }
            }
        }
    }
}

extension ItemView {
    /// Whether `message` begins a run of its sender's: a line of narration in between, or
    /// five minutes, ends one.
    func begins(_ message: Message) -> Bool {
        guard let before, narration(before.body, sender: before.who) == nil else { return true }
        return before.sender != message.sender || message.timestamp > before.timestamp + 5 * 60 * 1000
    }
}

private extension View {
    /// A shared audio file handles a long press on its header, leaving the slider free.
    @ViewBuilder
    func messageHold(audioFile: Bool, held: @escaping () -> Void) -> some View {
        if audioFile {
            self
        } else {
            self.onLongPressGesture(minimumDuration: 0.4, perform: held)
        }
    }
}

/// A message as Element X lays one out, as on Android (Room.kt, `EventRow`) and the web, with
/// their measures (MessageLook.swift): on a ground of its own, as wide as what it says up to
/// 78% of the screen, its time in the ground's bottom right corner. Everyone else's on the
/// left, the first of a run with their picture over the corner of its ground and their name
/// over it; the user's own on the right, a step darker, without either. What it answers at
/// its top, the thread under it at its foot; the reactions to it lie over the ground's foot.
/// A picture or a video by itself stands without a ground, its time on it.
struct MessageView: View {
    let session: Session
    let message: Message
    /// Whether this begins a run of messages from its sender.
    let first: Bool
    /// The thread that hangs under it, if answers were given in one.
    var thread: ThreadSummary?
    let act: (Message) -> Void
    let react: (Message, String) -> Void
    @Environment(\.roomPeople) private var people
    @Environment(\.showPerson) private var showPerson
    @Environment(\.followLink) private var followLink
    @Environment(\.openThread) private var openThread
    @Environment(\.showInConversation) private var showInConversation
    @Environment(\.messageShields) private var shields
    @Environment(\.messageSharers) private var sharers
    @Environment(\.pinnedMessages) private var pinned
    @Environment(Conversation.self) private var conversation: Conversation?
    @Environment(\.roomIsPublic) private var roomIsPublic
    @Environment(\.aloneWith) private var aloneWith
    /// Whether a link, a search or what is pinned led to it (Found.swift): its ground is
    /// marked then, and it says so.
    @Environment(\.foundHere) private var found
    /// By day or by night: a mention's pill is drawn in the colours of either.
    @Environment(\.colorScheme) private var scheme
    /// The parts its writer hid that were touched, and are shown; and the formatting they are
    /// parts of: once it was corrected, all it hides is covered again, as on Android and the web.
    @State private var opened: (of: String?, parts: Set<Int>) = (nil, [])
    private var shown: Set<Int> { opened.of == formattedOf(message.body) ? opened.parts : [] }
    /// Its links in sight; nil where it hides nothing (LinkCard.swift).
    private var inSight: [MessageLink]? { linksInSight(message.links, opened: shown) }
    /// The message with only the links that are in sight, for what can be done with it.
    private var asSeen: Message {
        var seen = message
        seen.links = inSight
        return seen
    }

    var body: some View {
        // In a conversation of two the other one's stand without their name and picture too, where
        // only a screen reader needs to be told.
        let plain = aloneWith == message.sender
        let introduced = first && !message.isOwn && !plain
        let audioFile: Bool = if case .media(.audio, _, _, _, _, _, _, _, _, _, _, false, _) = message.body {
            true
        } else {
            false
        }
        // (Of several files sent as one, each is a thing of its own to touch.)
        let apart = if case .gallery = message.body { true } else { audioFile }
        // (One's own has no picture beside it to keep clear of.)
        let start = message.isOwn ? 0 : MessageMeasure.gutter(alone: aloneWith, sender: message.sender) - MessageMeasure.across
        MessageAndReactions(own: message.isOwn, start: start, reserved: conversation?.threadRoot == nil ? 0 : Touch.least) {
            ZStack(alignment: .topLeading) {
                // The message gone to says so first, as on the web and Android.
                if found { FoundSaid() }
                if plain && first { SaidBy(name: message.who) }
                VStack(alignment: .leading, spacing: 0) {
                    // The name over the message, beside the picture, off its ground.
                    if introduced {
                        Text(message.who)
                            .font(.titleMedium)
                            .foregroundStyle(Palette.of(message.sender))
                            // (A Matrix ID after a name that is not the only one is never cut off.)
                            .lines(message.senderNameAmbiguous ? 2 : 1)
                            .onTapGesture { showPerson(message.sender) }
                            .personMenu(session: session, userId: message.sender, name: message.who)
                            .padding(.leading, MessageMeasure.across + MessageMeasure.nameClear)
                            .padding(.top, MessageMeasure.nameDrop)
                            .padding(.bottom, MessageMeasure.nameGap - MessageMeasure.down)
                    }
                    grounded
                }
                .padding(.leading, start)
                // Over the corner of the ground, ringed in the conversation's own so that the
                // two read apart.
                if introduced {
                    Avatar(session: session, id: message.sender, name: message.who, mxc: message.senderAvatar,
                           size: MessageMeasure.picture)
                        .background(Circle().fill(InChat.surface).padding(-2))
                        .onTapGesture { showPerson(message.sender) }
                        .personMenu(session: session, userId: message.sender, name: message.who)
                        .padding(.top, Space.xxs)
                }
            }
            .contentShape(Rectangle())
            .messageHold(audioFile: audioFile, held: held)
            .accessibilityElement(children: apart ? .contain : .combine)
            .accessibilityIdentifier("message")
            .accessibilityAction(named: t("Message actions")) { if offers(message) { act(asSeen) } }
            .accessibilityAction(named: t("About {sender}", ["sender": message.who])) { showPerson(message.sender) }
            // Keep the quotation in the row's spoken text and give it its own activation target.
            .overlayPreferenceValue(ReplyQuotePlace.self) { place in
                if let place, let reply = message.replyTo, let showInConversation {
                    GeometryReader { space in
                        let frame = space[place]
                        Color.clear
                            .frame(width: frame.width, height: frame.height)
                            .contentShape(Rectangle())
                            .onTapGesture { showInConversation(reply.eventId) }
                            .onLongPressGesture(minimumDuration: 0.4, perform: held)
                            .accessibilityElement()
                            .accessibilityLabel(t("Show in conversation"))
                            .accessibilityValue(reply.text.map(oneLine) ?? t("An earlier message"))
                            .accessibilityAddTraits(.isButton)
                            .accessibilityAction { showInConversation(reply.eventId) }
                            .accessibilityIdentifier("reply-original")
                            .offset(x: frame.minX, y: frame.minY)
                    }
                }
            }
            // The thread's summary on the message's ground, where room was kept for it, and
            // read out as a thing of its own: its answers are not the message's words.
            .overlayPreferenceValue(ThreadUnderPlace.self) { place in
                if let place, let threadOpen {
                    GeometryReader { space in
                        let frame = space[place]
                        ThreadUnder(thread: threadOpen.0, open: threadOpen.1)
                            .frame(width: frame.width, height: frame.height)
                            .offset(x: frame.minX, y: frame.minY)
                    }
                }
            }
            // Where it was first written, over its words where room was kept for it, and
            // read out by itself: a touch on it leads to the original (Forwarded.swift).
            .overlayPreferenceValue(ForwardedPlace.self) { place in
                if let place, let from = message.forwardedFrom {
                    GeometryReader { space in
                        let frame = space[place]
                        Forwarded(from: from)
                            .frame(width: frame.width, height: frame.height)
                            .offset(x: frame.minX, y: frame.minY)
                    }
                }
            }
            // The button that copies each block of code in it, laid over the block's corner
            // in the same way (MessageWords.swift); a long press on it is the message's.
            .codeCopying(held: held)
            if !message.reactions.isEmpty {
                // (The first chip grows in as the others do: `Reactions`.)
                Reactions(session: session, message: message, react: react).transition(.grow, taking: Motion.short)
            }
        }
        // The row of reactions opens out as the first comes (and as one more takes another
        // line), rather than pushing the conversation at once.
        .motion(Motion.standard(), value: message.reactions.count)
        .frame(maxWidth: .infinity, alignment: message.isOwn ? .trailing : .leading)
        .padding(.top, first ? MessageMeasure.runGap : 0)
        .task(id: message.id) { if namesSomeone(message.body) { people.want() } }
    }

    /// The ground: everyone else's a little off the conversation's own, the user's a step
    /// darker, one that names the user in the theme's container colour, one a search led to
    /// in its tertiary container's.
    private var ground: Color {
        found ? Theme.tertiaryContainer : message.highlighted ? Palette.mentionGround : message.isOwn ? Palette.ownGround : InChat.surfaceContainerHigh
    }

    /// A long press on it, anywhere: what can be done with it, if anything, and felt as it
    /// opens (as on Android; not where it is asked for otherwise, as VoiceOver does).
    private func held() {
        guard offers(message) else { return }
        Haptics.opens()
        act(asSeen)
    }

    /// Whether it is a picture or a video by itself, which stands without a ground. (Not an SVG
    /// drawing that could not be drawn: a file here, on its ground with its time, Svg.swift.)
    private var bare: Bool {
        guard case let .media(kind, text, _, _, source, thumbnail, mime, _, _, _, _, _, _) = message.body,
              kind == .image && Svg.shown(mime: mime, thumbnail: thumbnail, source: source) || kind == .video,
              text.isEmpty, message.replyTo == nil, message.forwardedFrom == nil, !message.highlighted, !found,
              threadOpen == nil,
              MediaWaiting(message.body, own: message.isOwn, roomIsPublic: roomIsPublic) == nil else { return false }
        return true
    }

    /// The thread under it, and the way into it; none in a thread.
    private var threadOpen: (ThreadSummary, () -> Void)? {
        guard let thread, let openThread, let under = message.eventId else { return nil }
        return (thread, { openThread(under) })
    }

    /// The message on its ground, or a picture by itself.
    @ViewBuilder private var grounded: some View {
        if bare {
            Attached(session: session, of: message.body, own: message.isOwn, id: message.id, held: held, stamp: message, from: message)
        } else {
            let (text, _) = messageText(message.body)
            let endsInWords = !text.isEmpty && threadOpen == nil
            Group {
                if endsInWords {
                    content
                } else {
                    // Under what ends it, its time; beside a thread's summary where there is room.
                    StampedBelow(beside: threadOpen != nil) {
                        VStack(alignment: .leading, spacing: Space.xs) {
                            content
                            // Its place: the summary itself is laid over it, outside what the
                            // message is read out as (`ThreadUnderPlace`).
                            if let threadOpen {
                                ThreadUnder(thread: threadOpen.0, open: {})
                                    .hidden()
                                    .accessibilityHidden(true)
                                    .anchorPreference(key: ThreadUnderPlace.self, value: .bounds) { $0 }
                            }
                        }
                        MessageStamp(message: message)
                    }
                }
            }
            .padding(.leading, MessageMeasure.across)
            .padding(.trailing, MessageMeasure.end)
            .padding(.vertical, MessageMeasure.down + MessageMeasure.wordsDown)
            .frame(minWidth: 40, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: MessageMeasure.corner).fill(ground))
            // Where it ends in words, its time in the ground's corner, over the room kept for it
            // after the last of them (`MessageStamp.room`).
            .overlay(alignment: .bottomTrailing) {
                if endsInWords {
                    MessageStamp(message: message)
                        .padding(.trailing, MessageMeasure.end)
                        .padding(.bottom, MessageMeasure.down)
                }
            }
        }
    }

    /// The words with their formatting, and the pictures among them (an emoji of the
    /// sender's own, someone named); what was hidden shows once it is touched. `before` and
    /// `after` them, so that it is read out whole (MessageWords.swift).
    private func words(before: String = "", after: Text) -> MessageWords {
        MessageWords(of: message.body, namesRoom: message.namesRoom, session: session, people: people, shown: shown,
                     size: UIFont.preferredFont(forTextStyle: .body).pointSize * (message.emojiOnly ? 3 : 1), dark: scheme == .dark,
                     before: before, after: after)
    }

    @ViewBuilder private var content: some View {
        let (text, standIn) = messageText(message.body)
        // Where it ends in words, room for its time beside the last of them (`grounded`).
        let room = threadOpen == nil
            ? MessageStamp.room(for: message, shielded: shields[message.id] != nil, shared: sharers[message.id] != nil,
                                pinned: message.isPinned(among: pinned)) : Text("")
        VStack(alignment: .leading, spacing: Space.xs) {
            if let from = message.forwardedFrom {
                // Its place: the line itself is laid over it, outside what the message is
                // read out as (`ForwardedPlace`).
                Forwarded(from: from)
                    .hidden()
                    .accessibilityHidden(true)
                    .anchorPreference(key: ForwardedPlace.self, value: .bounds) { $0 }
            }
            if let answered = message.replyTo {
                Quote(session: session, reply: answered)
                    .anchorPreference(key: ReplyQuotePlace.self, value: .bounds) { $0 }
            }
            // A long press on its file offers what can be done with the message, as anywhere on it.
            ForEach(filesOf(message)) { file in
                Attached(session: session, of: file.body, own: message.isOwn, id: file.id, held: held, from: message)
            }
            // A poll, a place, or a place as it changes (PollCard.swift, PlaceCard.swift).
            MessageCard(session: session, message: message)
            if !text.isEmpty {
                Group {
                    // Something one does ("/me waves") reads with one's name before it, as on
                    // Android and the web.
                    if case .emote = message.body {
                        words(before: "\(message.who) ", after: room).italic()
                    } else if standIn {
                        (Text(text) + room).italic().foregroundStyle(InChat.onSurfaceVariant)
                    } else {
                        words(after: room)
                    }
                }
                // In the typeface chosen for conversations (Typefaces.swift). A message of emoji
                // and nothing else: three times the size of words, as Element shows one,
                // however many they are.
                .modifier(InChatWords(emojiOnly: message.emojiOnly))
                .environment(\.openURL, OpenURLAction { url in
                    if url.scheme == hiddenScheme, let number = Int(url.absoluteString.dropFirst(hiddenScheme.count + 1)) {
                        opened = (formattedOf(message.body), shown.union([number]))
                        return .handled
                    }
                    // A link to a room or a message is followed in the app (MatrixLinks.swift).
                    return followLink(url) ? .handled : .systemAction
                })
                // Under them, what the page of a link in them says of itself (LinkCard.swift),
                // with room under it for the time, which is then under all.
                .modifier(LinkCarded(session: session, of: message.body, bundled: message.linkPreview, inSight: inSight?.map(\.url), own: message.isOwn,
                                     under: threadOpen == nil ? 16 : 0))
            }
        }
    }
}

private struct MediaConversationKey: EnvironmentKey {
    static let defaultValue: Conversation? = nil
}

private extension EnvironmentValues {
    var mediaConversation: Conversation? {
        get { self[MediaConversationKey.self] }
        set { self[MediaConversationKey.self] = newValue }
    }
}

/// A message's picture, video or file. The viewer can step through the pictures and
/// videos here. A document opens in the system's own viewer.
struct Attached: View {
    let session: Session
    let of: EventBody
    /// Whether the message is the user's own: others' pictures may wait to be asked for.
    var own = false
    /// Which of its message's files it is (`OneFile.id`).
    let id: String
    /// What a long press on it does.
    var held: () -> Void = {}
    /// The message, where its picture stands by itself (MessageView's `bare`): as wide as a
    /// message's ground, rounded as one, with the message's time on it in a dark pill.
    var stamp: Message?
    /// The message it is in: who sent it and when, for a picture's details.
    let from: Message
    /// The widest a picture is shown; in a conversation, the room a message is given.
    var widest: CGFloat = .infinity
    /// Its file, fetched, while it is looked at.
    @State private var looking: URL?
    @State private var fetching = false
    /// Whether the picture is shown by itself.
    @State private var alone = false
    /// Where the download of its picture stands, and how many times it was tried again.
    @State private var load = PictureLoad.loading
    @State private var attempt = 0
    /// The shape of a picture whose sender did not say, once it has come.
    @State private var came: CGFloat?
    @Environment(\.roomIsPublic) private var roomIsPublic
    @Environment(\.pictureBackTo) private var backTo
    @Environment(\.mediaConversation) private var conversation
    @Environment(\.showInConversation) private var showInConversation
    /// The message to go to once the picture is put away ("Show in conversation").
    @State private var goingTo: String?

    private var media: [RoomMedia] {
        let messages = conversation?.items.compactMap(\.message) ?? [from]
        return messages.flatMap { message in
            filesOf(message).compactMap {
                RoomMedia(id: $0.id, eventId: message.actionable ? message.eventId : nil, body: $0.body, words: $0.words, sender: message.who,
                          sent: message.timestamp, own: message.isOwn, roomIsPublic: roomIsPublic, together: $0.together)
            }
        }
    }

    var body: some View {
        // Others' pictures and videos as the account wants them shown (PictureRules.swift).
        if let waiting = MediaWaiting(of, own: own, roomIsPublic: roomIsPublic) {
            waiting
        } else if case let .media(.audio, _, _, filename, source, _, _, _, _, _, duration, voice, waveform) = of {
            // A sound is played where it is; a voice message is drawn as its loudness.
            SoundView(session: session, source: source, filename: filename, duration: duration,
                      voice: voice, waveform: waveform, held: held)
        } else if case let .media(kind, caption, _, filename, source, thumbnail, mime, size, width, height, duration, _, _) = of {
            // (An SVG drawing without a small version is drawn here; one that could not be is a
            // file, offered to be saved or shared: Svg.swift.)
            let undrawn = kind == .image && !Svg.shown(mime: mime, thumbnail: thumbnail, source: source)
            let picture = (kind == .image && !undrawn) || kind == .video
            // A picture is shown by its small version, where its sender made one, as on Android
            // and the web: the whole of it by itself (`PictureAlone`), which can be opened too
            // where the small one could not be loaded.
            let still = kind == .image ? thumbnail ?? source : thumbnail
            // Whether its picture has not come, and says so, with a way to try again.
            let troubled = kind == .image && !undrawn && load.troubled
            // A picture as wide and shallow as a screenshot of a line or two (3:1 or wider)
            // has the message's time under it, where it covers none of its words; the whole
            // of it is shown, as wide as any other. So has a small one, which the time would cover
            // for the most part. As on the web.
            let small = pictureShape(width, height) != nil && (width ?? 0 < 160 || height ?? 0 < 80)
            let under = kind == .image && (small || (pictureShape(width, height) ?? came).map { $0 >= 3 } == true)
            let corner: CGFloat = stamp != nil ? MessageMeasure.corner : 8
            VStack(alignment: .trailing, spacing: Space.xxs) {
                ZStack {
                    Group {
                        if picture {
                            // (A GIF plays where it stands, once the whole of it is there: Moving.swift.)
                            // A video by its still picture, or dark where it has none, as on Android.
                            Picture(session: session, source: still, width: width, height: height,
                                    moving: kind == .image && mayMove(mime) ? source : nil,
                                    drawn: kind == .image && thumbnail == nil && Svg.isSvg(mime), widest: widest,
                                    corner: corner, dark: kind == .video,
                                    called: pictureCalled(kind, filename: filename, caption: caption),
                                    attempt: attempt, load: $load, shape: $came)
                                .overlay {
                                    if kind == .video {
                                        // (A drawing, not words: kept outside the type roles, over the
                                        // video's picture.)
                                        Image(systemName: "play.circle.fill").font(.system(size: 44)).foregroundStyle(.white, .black.opacity(0.4))
                                    }
                                }
                                // Its length in one corner (the message's time is in the other: below).
                                .overlay(alignment: .bottomLeading) {
                                    if kind == .video, let duration, duration > 0 {
                                        Text(played(TimeInterval(duration) / 1000))
                                            .font(.labelSmall.monospacedDigit())
                                            .foregroundStyle(.white)
                                            .padding(.horizontal, Space.s)
                                            .padding(.vertical, Space.xxs)
                                            .background(.black.opacity(0.55), in: RoundedRectangle(cornerRadius: Radius.xs))
                                            .padding(Space.s)
                                    }
                                }
                        } else {
                            FileRow(what: undrawn ? t("Picture") : t("File"), filename: filename, size: size)
                        }
                    }
                    // One thing to who cannot see it, a video with its length: not the message's time
                    // laid on it, which is read with the message as any message's time is. (Inside,
                    // the time was a second "media" button, and tests that counted pictures counted
                    // it, 2026-11-24.) Nothing while its picture has not come: what is said over it
                    // then is (`PictureRetry`). (A hidden element is still found by a UI test, under
                    // its message: then not as a picture shown.)
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityIdentifier(troubled ? "media-not-come" : "media")
                    .accessibilityHidden(troubled)
                    .overlay(alignment: .bottomTrailing) {
                        if let stamp, picture, !under {
                            MessageStamp(message: stamp, onPicture: true)
                                .padding(.horizontal, Space.s)
                                .padding(.vertical, Space.xxs)
                                .background(.black.opacity(0.55), in: Capsule())
                                .padding(Space.s)
                        }
                    }
                    .overlay { if fetching { ProgressView() } }
                    .contentShape(Rectangle())
                    .onTapGesture {
                        if picture {
                            if !troubled { alone = true }
                            return
                        }
                        guard !fetching else { return }
                        fetching = true
                        Task {
                            looking = await session.file(source, named: undrawn ? Svg.named(filename) : filename)
                            fetching = false
                        }
                    }
                    .onLongPressGesture(minimumDuration: 0.4) { held() }
                    // Over a picture that has not come, what keeps it: this picture alone is
                    // tried again; or the whole of it is opened, where its small version was
                    // asked for. As high as it needs, over a picture too shallow for it.
                    if troubled {
                        PictureRetry(slow: load == .slow, again: { attempt += 1 },
                                     original: still != source ? { alone = true } : nil)
                            // (Clear of the message's time, where that lies on the picture.)
                            .padding(.bottom, stamp != nil && !under ? Space.xxl : 0)
                    }
                }
                .background {
                    if troubled { RoundedRectangle(cornerRadius: corner).fill(InChat.surfaceVariant) }
                }
                if let stamp, picture, under {
                    // (In the conversation's colours, on its ground, as the time of a message
                    // that ends in words is.)
                    MessageStamp(message: stamp)
                        .padding(.horizontal, Space.xs)
                        .background(InChat.surface)
                }
            }
            .looksAtFile($looking)
            .fullScreenCover(isPresented: $alone, onDismiss: {
                if let goingTo { showInConversation?(goingTo) }
                goingTo = nil
            }) {
                RoomMediaViewer(session: session, items: media, initial: id, backTo: backTo,
                                roomId: conversation?.roomId, conversation: conversation, goingTo: $goingTo)
            }
        }
    }
}

/// A file: a row with its drawing, its name, and under that its kind and size ("PDF · 25 kB"),
/// as on Android and the web.
private struct FileRow: View {
    /// What it is to who cannot see the drawing.
    let what: String
    let filename: String
    let size: UInt64?

    var body: some View {
        HStack(spacing: Space.m) {
            Image(systemName: "doc")
                .foregroundStyle(InChat.onSurfaceVariant)
                .frame(width: 40, height: 40)
                .background(InChat.surface, in: RoundedRectangle(cornerRadius: Radius.s))
                .accessibilityLabel(what)
            VStack(alignment: .leading, spacing: 0) {
                Text(filename).foregroundStyle(InChat.onSurface)
                let about = [fileKind(filename), size.map(fileSize)].compactMap { $0 }
                if !about.isEmpty {
                    Text(about.joined(separator: " · ")).font(.bodySmall).foregroundStyle(InChat.onSurfaceVariant)
                }
            }
        }
        .padding(.vertical, Space.xs)
    }
}

/// What a picture or a video in a conversation is called to who cannot see it: with its file's
/// name where it has no caption, which is read after it as the message's words are. (The web
/// and Android say the caption or the name too.)
private func pictureCalled(_ kind: MediaKind, filename: String, caption: String) -> String {
    let named = caption.isEmpty && !filename.isEmpty
    if kind == .video { return named ? t("Video: {name}", ["name": filename]) : t("Video") }
    return named ? "\(t("picture")): \(filename)" : t("picture")
}

/// A picture in a message, at the size its sender gave, within the screen. Where it stands
/// while it is fetched is told to who shows it (`load`), which says what to do where it is
/// taking longer or could not be loaded, and asks for it again (`attempt`): as on the web
/// (media.ts, `usePictureMedia`), a download that was given up on may still come, and is then
/// not shown.
struct Picture: View {
    let session: Session
    /// None for a video without a still picture, which is dark.
    let source: String?
    let width: UInt32?
    let height: UInt32?
    /// The whole file of a picture that may move (a GIF), which then plays here.
    var moving: String?
    /// Whether it is an SVG drawing without a small version, which is drawn here (Svg.swift).
    var drawn = false
    /// The widest it is shown, within the room it is given: as wide as that (as a message's
    /// ground may be, on Android and the web), unless that would make it taller than 360
    /// points, when it is narrower.
    var widest: CGFloat = 360
    var corner: CGFloat = 8
    /// Whether it stands for a video, whose ground is dark.
    var dark = false
    /// What it is to who cannot see it: that it is a picture or a video, and its file's name
    /// where no caption is read with it.
    var called = t("picture")
    /// How many times the user asked for it again ("Try again"): each asks for a new download.
    var attempt = 0
    /// Where its download stands.
    @Binding var load: PictureLoad
    /// Its shape, told once it has come where its sender did not say.
    @Binding var shape: CGFloat?
    @State private var image: UIImage?
    @State private var playing: UIImage?

    /// Its shape, width over height, as its sender gave it.
    private var given: CGFloat? { pictureShape(width, height) }

    /// A video's shape: as its sender gave it, else a usual photo's, from before its still
    /// comes to after. (A picture whose sender did not say: `UnsizedPlace`.)
    private var ratio: CGFloat { given ?? 4.0 / 3 }

    /// The shape of a picture whose sender did not say, once it has come.
    private var came: CGFloat? {
        guard given == nil, !dark, let drawn = playing ?? image, drawn.size.width > 0, drawn.size.height > 0 else { return nil }
        return drawn.size.width / drawn.size.height
    }

    /// A picture so wide and shallow (3:1 or wider, a screenshot of a line or two) that it is
    /// shown whole in a place a touch high at least, as on the web.
    private var panoramic: Bool { !dark && (given ?? came).map { $0 >= 3 } == true }

    /// The widest its place is: no wider than the picture itself, as its sender gave it, or than
    /// a touch needs. (A video's is as wide as any, for its button.)
    private var most: CGFloat {
        guard !dark, given != nil, let width else { return widest }
        return min(widest, max(CGFloat(width), Touch.least))
    }

    /// Its size, where it is narrower or lower than a touch needs: it is drawn as large as it is
    /// then, in the middle of its place.
    private var tiny: CGSize? {
        guard !dark, given != nil, let width, let height, CGFloat(min(width, height)) < Touch.least else { return nil }
        return CGSize(width: CGFloat(width), height: CGFloat(height))
    }

    var body: some View {
        placed {
            ZStack {
                // (A video's still, where the video's shape is not known: whole within a usual
                // photo's shape, on the dark it waited on. A picture keeps no ground once it is
                // there: it would show through a sticker's clear parts, as on Android and the web.)
                if dark, given == nil, image != nil || playing != nil { Color(white: 0x20 / 255) }
                if let playing {
                    MovingPicture(image: playing, fills: given != nil && !panoramic && tiny == nil)
                        .frame(maxWidth: tiny?.width, maxHeight: tiny?.height)
                } else if let image {
                    Image(uiImage: image).resizable().aspectRatio(contentMode: given != nil && !panoramic && tiny == nil ? .fill : .fit)
                        .frame(maxWidth: tiny?.width, maxHeight: tiny?.height)
                } else if dark {
                    Color(white: 0x20 / 255)
                } else {
                    InChat.surfaceVariant
                    // (Where it is taking longer, or did not come, who shows it says so.)
                    if load == .loading { LoadingPicture() }
                }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: corner))
        // (One thing to who cannot see it, whatever draws it: a picture that moves is drawn
        // by a view of UIKit's, which says nothing of itself.)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(called)
        .accessibilityValue(image == nil && playing == nil && load == .loading ? t("Loading picture…") : "")
        .task(id: Asked(source: source, attempt: attempt)) { await fetch() }
        .task(id: moving) {
            playing = await session.moving(moving)
            // (A picture that moves and plays has come, whatever became of its still.)
            if playing != nil { load = .ready }
        }
        .onChange(of: came) { shape = came }
    }

    /// What is fetched: a new download for each "Try again".
    private struct Asked: Equatable {
        let source: String?
        let attempt: Int
    }

    /// Fetches the picture (a new download where the user tried again), and says it is taking
    /// longer where it is. The answer to a download that was tried again meanwhile, or that is
    /// no longer wanted here, is not shown: the task it came to was cancelled.
    private func fetch() async {
        guard let source else { return }
        // (Tried again only while it has not come: a picture that came after a retry, shown
        // anew, is the one at hand.)
        let fresh = attempt > 0 && load != .ready
        if !fresh, let kept = drawn ? session.drawingAtHand(source, side: Svg.smallSide) : session.pictureAtHand(source) {
            image = kept
            load = .ready
            return
        }
        // (A picture that is shown stays until the next one comes: one's own, sent, is the
        // same picture at the server's address.)
        if image == nil { load = .loading }
        let slow = Task {
            try? await Task.sleep(for: pictureSlowAfter)
            if !Task.isCancelled, load == .loading { load = .slow }
        }
        let got = await withTaskCancellationHandler {
            // (An SVG drawing without a small version is drawn here, Svg.swift.)
            if drawn { return await session.drawing(source, side: Svg.smallSide, fresh: fresh) }
            return await session.picture(source, fresh: fresh)
        } onCancel: {
            slow.cancel()
        }
        slow.cancel()
        guard !Task.isCancelled else { return }
        if let got {
            image = got
            load = .ready
        } else if image == nil {
            load = .failed
        }
    }

    /// In its place: of the shape its sender gave (a video's, a usual photo's where not), or,
    /// for a picture whose sender did not say, as `UnsizedPlace` lays it out.
    @ViewBuilder private func placed<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        if given == nil, !dark {
            UnsizedPlace(came: came, widest: widest) { content() }
        } else if panoramic || tiny != nil {
            ShallowPlace(ratio: ratio, widest: most) { content() }
        } else {
            content()
                .aspectRatio(ratio, contentMode: .fit)
                .frame(maxWidth: min(most, MessageMeasure.tallest * ratio))
        }
    }
}

/// A picture's shape, width over height, where its sender gave both.
func pictureShape(_ width: UInt32?, _ height: UInt32?) -> CGFloat? {
    guard let width, let height, width > 0, height > 0 else { return nil }
    return CGFloat(width) / CGFloat(height)
}

/// The place of a picture so wide and shallow (`Picture.panoramic`) that at the widest a
/// picture is shown it would be lower than a touch: as wide as that, and a touch high, the
/// picture whole within it. As on the web (`.picture`, at least 48 pixels high).
private struct ShallowPlace: Layout {
    let ratio: CGFloat
    let widest: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let wide = min(proposal.width ?? widest, widest, MessageMeasure.tallest * ratio)
        return CGSize(width: wide, height: max(wide / ratio, Touch.least))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        // (In the middle: a picture lower than its place is whole in the middle of it.)
        for subview in subviews {
            subview.place(at: CGPoint(x: bounds.midX, y: bounds.midY), anchor: .center, proposal: ProposedViewSize(bounds.size))
        }
    }
}

/// The place of a picture whose sender did not say how large it is, as on Android and the
/// web: as high, from before it comes to after, as a usual photo (4:3) is at the widest a
/// picture is shown; until it has come as wide as that, and then as wide as its own shape
/// makes it at that height, up to that width. Nothing above or below it moves as it comes.
/// (A 4:3 place throughout, the picture whole within it on a grey ground, until 2026-12-01:
/// the grey showed through a sticker's clear parts.) One wider than 4:3 is whole in the middle
/// of it, as on the web (`.picture.unsized`, `object-fit: contain`): at its top until
/// 2026-12-08, a screenshot of a line far from its time under the place.
private struct UnsizedPlace: Layout {
    let came: CGFloat?
    let widest: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let photo: CGFloat = 4.0 / 3
        let wide = min(proposal.width ?? widest, widest, MessageMeasure.tallest * photo)
        let high = wide / photo
        return CGSize(width: came.map { min(wide, high * $0) } ?? wide, height: high)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for subview in subviews {
            subview.place(at: CGPoint(x: bounds.midX, y: bounds.midY), anchor: .center, proposal: ProposedViewSize(bounds.size))
        }
    }
}

/// The people of the room being shown, for the mentions in its messages.
struct RoomPeople {
    var me = ""
    var byId: [String: Named] = [:]
    /// Asks for them: until then, none are known.
    var want: () -> Void = {}
}

private struct RoomPeopleKey: EnvironmentKey {
    static let defaultValue = RoomPeople()
}

extension EnvironmentValues {
    var roomPeople: RoomPeople {
        get { self[RoomPeopleKey.self] }
        set { self[RoomPeopleKey.self] = newValue }
    }
}

/// A message that comes in while the conversation is open (`Conversation.justCame`), the
/// user's own too: it fades in as it rises the last 8 points into its place, from the side
/// the box is on (`medium`, `enter`). Drawn there only, so that nothing is laid out anew for
/// it: the conversation's foot stays where it is, and so does anything that goes to it.
/// What the conversation opened with, and older messages paged back to, are there at once;
/// so is everything where the system is asked for less motion.
private struct Arrives: ViewModifier {
    @State private var risen: Bool
    @Environment(\.accessibilityReduceMotion) private var reduced

    init(now: Bool) { _risen = State(initialValue: !now) }

    func body(content: Content) -> some View {
        let there = risen || reduced
        content
            .opacity(there ? 1 : 0)
            .offset(y: there ? 0 : Space.s)
            .onAppear {
                guard !risen else { return }
                withAnimation(reduced ? nil : Motion.enter()) { risen = true }
            }
    }
}

/// Who is typing, at the foot of the conversation, over the place the messages keep for it
/// under the latest (one line high): the conversation does not move as people start and stop,
/// and no band of its own stands between the messages and the box while nobody types. Scrolled up, the
/// messages run on under it; its words stand on the conversation's ground. They fade in and
/// out there. As on Android (Room.kt, `TypingLine`) and the web (`.typing`).
private struct TypingLine: View {
    /// (Read here, not handed in: the page around it is not evaluated again as people start
    /// and stop.)
    let conversation: Conversation
    private var typists: [Person] { conversation.typists }

    /// How far its words keep from the other side: clear of the button down to the latest
    /// (ToLatest: 12 in from the side, and a button about 40 across).
    private static let clear: CGFloat = 64

    var body: some View {
        ZStack(alignment: .leading) {
            // (The line's height, while nobody types too: the place kept for it.)
            Text(verbatim: " ").font(.bodySmall).hidden()
            if !typists.isEmpty {
                Text(typingLine(typists))
                    .font(.bodySmall)
                    // In the quiet words' colour at full strength, as on Android and the web: it
                    // was dimmed to 80% as in Element X, 4.1:1 on white, under the 4.5 words need
                    // (design step 9, Q4).
                    .foregroundStyle(InChat.onSurfaceVariant)
                    .lineLimit(1)
                    .accessibilityAddTraits(.updatesFrequently)
                    .accessibilityIdentifier("typing")
                    // (The ground reaches a little past the words at either side.)
                    .padding(.horizontal, Space.xs)
                    .background(InChat.surface)
                    .transition(.opacity)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.leading, MessageMeasure.typingAcross - Space.xs)
        .padding(.trailing, Self.clear)
        .allowsHitTesting(false)
        .motion(Motion.standard(), value: typists.isEmpty)
    }
}

/// Tells the room while the user is typing, as Android and the web do: `tell(true)` at every
/// change that leaves words in the box, `tell(false)` when the box is emptied or its words
/// sent, `stop()` when the conversation is left. A notice holds for three seconds before the
/// room is told again; five seconds without a change count as having stopped.
@MainActor
final class TypingNotice {
    private let say: (Bool) -> Void
    private var told: Date?
    private var pause: Task<Void, Never>?

    init(_ say: @escaping (Bool) -> Void) { self.say = say }

    func tell(_ typing: Bool) {
        pause?.cancel()
        pause = nil
        if typing {
            if told.map({ Date.now.timeIntervalSince($0) >= 3 }) ?? true {
                told = .now
                say(true)
            }
            pause = Task { [weak self] in
                try? await Task.sleep(for: .seconds(5))
                guard !Task.isCancelled else { return }
                self?.tell(false)
            }
        } else if told != nil {
            told = nil
            say(false)
        }
    }

    func stop() { tell(false) }
}
