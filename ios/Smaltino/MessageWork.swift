import SwiftUI

/// What is under way with the messages of an open conversation, beyond writing and
/// answering: the ones chosen to be forwarded together, what the room keeps pinned, who has
/// read a message, a message that is gone to, a link that is followed; and what was done,
/// said for a moment. One of these lives with a `RoomView`, which hands it to what can be
/// done with a message (MessageActions.swift), and each message's row asks it (`worked`).
/// As on Android (ui/Room.kt, `Room` and `ConversationAt`).
@Observable @MainActor
final class MessageWork {
    /// The messages chosen to be forwarded together, by item ID; nil while none are being
    /// chosen (Forwarding.swift).
    var chosen: Set<String>?
    /// Where messages are being forwarded to, while how it went in each is shown (SendTo.swift).
    var sending: SendingTo?
    /// What was done, said for a moment where it cannot be seen otherwise ("Reported.").
    private(set) var told: String?
    /// A refusal while the pinned list is open must appear over the sheet covering the room.
    private(set) var toldOnPins: String?
    /// What the room keeps pinned (PinnedPage.swift), as last asked, without what was deleted
    /// since.
    var pins: Pins? {
        guard let asked = askedPins, asked.messages.contains(where: { deletedPins.contains($0.eventId) }) else { return askedPins }
        return Pins(mayChange: asked.mayChange, messages: asked.messages.filter { !deletedPins.contains($0.eventId) })
    }
    private var askedPins: Pins?
    /// The messages deleted while the conversation was open: an answer asked for before one of
    /// them was may still name it.
    private var deletedPins: Set<String> = []
    /// Whether the list of what is pinned is shown. A refusal said over it goes with it.
    var showingPinned = false {
        didSet { if !showingPinned { toldOnPins = nil } }
    }
    /// Whether a pin or unpin is on its way. Each write replaces the room's whole list, so no
    /// other change is offered (Unpin in the list, Pin in a message's menu) until the list it
    /// made is in.
    private(set) var changingPins = false
    @ObservationIgnored private var pinWrites = 0
    /// How many times something was pinned or unpinned from here: asked again after each.
    private(set) var pinChanges = 0
    /// Which list of ignored people the pins are shown by, as the core counts them: they are
    /// asked once it is known, and again for every change of it.
    private(set) var pinVisibility: UInt32?
    /// Who has read a message, while they are listed (ReadersView.swift); and the one of
    /// them that was touched, shown once the list is gone.
    var readers: [Reader]?
    var reader: String?
    /// Who gave which reaction to a message, while they are listed (MessageActions.swift,
    /// `ReactionsList`); the one touched there is `reader` too.
    var reactions: [Reaction]?
    /// The message that is gone to here: a pinned one, or one that a link names.
    private(set) var going: Going?
    /// A message that is not at hand, while the part of the room around it lies over the
    /// conversation.
    var part: Looked?
    /// The room a link leads to that the user is not in, while joining it is asked about
    /// (MatrixLinks.swift).
    var joining: LinkedRoom?
    /// The thread a message that is gone to was said in, while it lies over the
    /// conversation with that message marked (ThreadView.swift).
    var inThread: OpenThread?

    /// The account the conversation is open in; none before it came on screen.
    @ObservationIgnored private(set) var session: Session?
    @ObservationIgnored private(set) var roomId = ""
    @ObservationIgnored private var conversation: Conversation?
    @ObservationIgnored private var tellings = 0
    /// When the conversation came on screen.
    @ObservationIgnored private var opened: Date?

    /// A message to go to. A new one each time, so that the same message can be gone to again.
    struct Going: Equatable {
        let eventId: String
        let asked = UUID()
        let since = Date.now

        /// Whether it was asked for just now: a going that was left in the middle is not
        /// taken up again much later.
        var isFresh: Bool { Date.now.timeIntervalSince(since) < 20 }
    }

    /// The conversation this is about: given when it comes on screen.
    func open(_ session: Session, roomId: String, conversation: Conversation) {
        if self.session == nil { opened = .now }
        // (A write for another room or account no longer holds back changes here.)
        if self.session !== session || self.roomId != roomId {
            pinWrites += 1
            changingPins = false
        }
        self.session = session
        self.roomId = roomId
        self.conversation = conversation
    }

    /// Whether the conversation came on screen only just now, and may still be opening.
    var isOpening: Bool { opened.map { Date.now.timeIntervalSince($0) < 3 } ?? true }

    /// Says what was done, for four seconds, or as long as it takes to read.
    func tell(_ words: String, onPins: Bool = false) {
        told = onPins ? nil : words
        toldOnPins = onPins ? words : nil
        tellings += 1
        let mine = tellings
        Task {
            try? await Task.sleep(for: .seconds(max(4, Double(words.count) / 15)))
            if tellings == mine {
                told = nil
                toldOnPins = nil
            }
        }
    }

    /// Goes to a message of this room, wherever it is.
    func go(to eventId: String) {
        going = Going(eventId: eventId)
    }

    /// Goes to a message of this room once the conversation is back on screen, from a page
    /// over it that is being left: moved while it slides back in, it ends up elsewhere than
    /// at the message (seen with a far one, 2026-11-22).
    func goWhenBack(to eventId: String) {
        Task {
            try? await Task.sleep(for: .milliseconds(700))
            go(to: eventId)
        }
    }

    /// Shows what the room keeps pinned once the conversation is back on screen, from the
    /// room's info that is being left: a sheet asked for while the info slides away is not
    /// shown, as a message gone to then is not reached (`goWhenBack`).
    func showPinnedWhenBack() {
        Task {
            try? await Task.sleep(for: .milliseconds(700))
            showingPinned = true
        }
    }

    /// That message was gone to, or a part of the room opened at it: it is not gone to
    /// once more when the conversation comes back on screen.
    func arrived(_ at: Going) {
        if going == at { going = nil }
    }

    // MARK: Forwarding

    /// The conversations a message can be sent on to: the others the user is in.
    var elsewhere: [RoomSummary] { destinations(session?.rooms ?? [], here: roomId) }

    /// Chooses a message to be forwarded with the others, or lets go of it.
    func toggle(_ id: String) {
        guard var now = chosen else { return }
        if now.contains(id) { now.remove(id) } else { now.insert(id) }
        chosen = now
    }

    /// Sends messages on to other conversations (or one file of a message: `filesOf`), in the
    /// order they were said, to each as one written there goes (SendTo.swift), after `words` of
    /// the user's own where those say something. To one, it says
    /// so: as one message that was sent on, or (`together`) as so many that were chosen, and
    /// before that, where it takes a while, that it is on its way (a file is fetched first, and
    /// goes up again); to several, or where it did not go, how it went in each (`sending`).
    /// `summed`: so to one as well, where the words said for a moment would be out of sight
    /// (over a picture that is looked at).
    func forward(_ ids: Set<String>, to rooms: [RoomSummary], after words: String, together: Bool = false, summed: Bool = false) {
        guard let conversation, !rooms.isEmpty else { return }
        // In the order they were said, whatever the order they were chosen in.
        let ordered = conversation.items.compactMap(\.message).enumerated()
            .sorted { ($0.element.timestamp, $0.offset) < ($1.element.timestamp, $1.offset) }
            .map(\.element.id)
            .flatMap { message in ids.filter { $0 == message || $0.hasPrefix("\(message) ") } }
        guard !ordered.isEmpty else { return }
        let run = SendingTo(rooms: rooms) { [weak self] room, was in
            if !was.waiting.isEmpty, let session = self?.session {
                return try await session.client.sendAgain(roomId: room.id, waiting: was.waiting)
            }
            let again = await self?.conversation?.asking {
                try await $0.forwardToRooms(ids: ordered, roomIds: [room.id], words: words, listener: SentToHeard { _ in })
            }
            return again?.first ?? was
        }
        if summed || rooms.count > 1 { sending = run }
        let name = rooms.first.map { $0.name.isEmpty ? t("Unnamed room") : $0.name } ?? ""
        let long = summed || rooms.count > 1 ? nil : Task {
            try await Task.sleep(for: .seconds(1))
            tell(t("Forwarding to {room}…", ["room": name]))
        }
        Task {
            defer { long?.cancel() }
            let all = await conversation.asking { open in
                try await open.forwardToRooms(ids: ordered, roomIds: rooms.map(\.id), words: words, listener: run.listener)
            }
            all?.forEach(run.heard)
            // (Why it could not be sent at all was said in the toast.)
            run.failRest(.other, nil)
            guard !summed, rooms.count == 1 else { return }
            if all?.first?.sent == true {
                tell(together ? t("{n} forwarded to {room}.", ["n": ordered.count, "room": name])
                     : t("Forwarded to {room}.", ["room": name]))
            } else if all != nil {
                sending = run
            }
        }
    }

    /// Sends the chosen messages on, after `words`, and ends the choosing.
    func forwardChosen(to rooms: [RoomSummary], after words: String) {
        let ids = chosen ?? []
        chosen = nil
        forward(ids, to: rooms, after: words, together: true)
    }

    // MARK: One message

    /// A link to the message, for others; nil where none could be made.
    func permalink(_ message: Message) async -> String? {
        await conversation?.asking { try await $0.permalink(id: message.id) }
    }

    /// Every version of a corrected message, oldest first; nil where they could not be had.
    func versions(of message: Message) async -> [MessageVersion]? {
        await conversation?.asking { try await $0.editHistory(id: message.id) }
    }

    /// For developer mode (Sources.swift): a message's source, as the server sent it and
    /// decrypted; nil where it could not be had.
    func source(of message: Message) async -> EventSource? {
        await conversation?.asking { try await $0.eventSource(id: message.id) }
    }

    /// Whether the user is in the room, not only looking at one they left.
    var inRoom: Bool { session?.watch(roomId).room?.membership == .joined }

    /// Whether the user may change this poll now: their own, with the server, not ended, and
    /// still what was pressed; and nobody voted, which `editable` counts also where the poll
    /// keeps who chose what until its end. The core asks the same again as it is changed.
    func mayEditPoll(_ message: Message) -> Bool {
        guard case let .poll(_, _, _, _, ended) = message.body, !ended, let eventId = message.eventId,
              let session, let conversation, inRoom, conversation.posting.mayPost, session.account == .usable,
              session.watch(roomId).room?.replacedBy == nil,
              let now = conversation.items.lazy.compactMap(\.message).first(where: { $0.eventId == eventId })
        else { return false }
        return now.isOwn && now.actionable && now.editable && now.body == message.body
    }

    /// Changes it; false where it may not be changed any more by then, and nothing goes.
    func editPoll(_ message: Message, _ question: String, _ answers: [String], several: Bool, hidden: Bool) async throws -> Bool {
        guard mayEditPoll(message), let timeline = conversation?.timeline else { return false }
        try await timeline.editPoll(id: message.id, question: question, answers: answers, several: several, hidden: hidden)
        return true
    }

    /// Reports a message to those who run the server, with why if that was said; and, where that
    /// was chosen too, ignores who wrote it from then on. Two requests, the second only once the
    /// server took the first; a refusal of the second says that the first was done.
    func report(_ message: Message, reason: String?, ignore: Bool) {
        guard let conversation, let session else { return }
        Task {
            let done: Bool? = await conversation.asking {
                try await $0.report(id: message.id, reason: reason)
                return true
            }
            guard done == true else { return }
            do {
                if ignore { try await session.client.setIgnored(userId: message.sender, ignored: true) }
                tell(t("Reported."))
            } catch {
                tell(t("Reported, but this person could not be ignored."))
            }
        }
    }

    /// A message that was not sent: tried again now, or given up.
    func unsent(_ message: Message, again: Bool) {
        guard let conversation else { return }
        Task {
            let _: Bool? = await conversation.asking { open in
                if again {
                    try await open.retry(id: message.id)
                } else {
                    // (Deleted, it starts the room's sending again by itself, should the
                    // server have refused it for good: the core does, since d3d8aeb.)
                    try await open.deleteMessage(id: message.id)
                }
                return true
            }
        }
    }

    // MARK: Pinned messages

    /// Someone was ignored, or is no more: what was shown goes at once, also where the list
    /// cannot be asked anew, and an answer still on its way is too old to be shown.
    func updatePinVisibility(_ revision: UInt32) {
        guard pinVisibility != revision else { return }
        if pinVisibility != nil {
            pinChanges += 1
            askedPins = nil
        }
        pinVisibility = revision
    }

    /// Asks what the room keeps pinned now; what was known stays where that cannot be asked.
    /// (An answer asked for before a change of the pins came in is older than that change.)
    @discardableResult
    func askPins() async -> Pins? {
        guard let session else { return pins }
        let change = pinChanges
        if let now = try? await session.client.pins(roomId: roomId), change == pinChanges { askedPins = now }
        return pins
    }

    /// Messages were deleted: they are pinned no more, though the room's list may name them still.
    func pinsDeleted(_ events: Set<String>) {
        if deletedPins != events { deletedPins = events }
    }

    /// Pins a message, or takes it off the pinned ones: one change at a time.
    func pin(_ eventId: String, _ pinned: Bool) {
        guard let session, !changingPins else { return }
        let here = roomId
        pinWrites += 1
        let write = pinWrites
        changingPins = true
        Task { [weak self] in
            do {
                try await session.client.setPinned(roomId: here, eventId: eventId, pinned: pinned)
                guard let self else { return }
                defer { self.pinWritten(write) }
                guard self.session === session, self.roomId == here else { return }
                await askPins()
                pinChanges += 1
            } catch {
                guard let self else { return }
                pinWritten(write)
                guard self.session === session, self.roomId == here, !Task.isCancelled else { return }
                let words = pinFailure(said(error), pinning: pinned)
                tell(words, onPins: showingPinned)
                if UIAccessibility.isVoiceOverRunning {
                    UIAccessibility.post(notification: .announcement, argument: words)
                }
            }
        }
    }

    /// The write `write` is done with, and the list it made is in: changes are offered again.
    private func pinWritten(_ write: Int) {
        if pinWrites == write { changingPins = false }
    }

    /// The server's explanation can include technical details and private identifiers.
    private func pinFailure(_ reason: String, pinning: Bool) -> String {
        // (The core's words, in the language the app speaks: see crates/smaltino-core/src/words.rs.)
        switch reason {
        case t("your account is locked"): t("Your account is locked")
        case t("your account is suspended: you can read, but not send"): suspendedWords()
        case t("parental control does not allow that"): t("Parental control on")
        case t("not signed in"): t("This account is not signed in here.")
        case t("you are not in this room"): t("Not in this room.")
        case _ where reason.contains("M_FORBIDDEN") || reason.contains("[403]"):
            pinning ? t("You do not have permission to pin messages here.")
                : t("You do not have permission to unpin messages here.")
        default:
            pinning ? t("Could not pin this message.") : t("Could not unpin this message.")
        }
    }

    // MARK: Links

    /// Follows a link into Matrix inside the app: to a message here, to another room the
    /// user is in (and a message there), or to the question whether to join a room they are
    /// not in; a link to a person shows them (`person`). True where the link is such a
    /// link, and is taken care of; any other is the system's to open.
    func follow(_ url: URL, person: @escaping (String) -> Void) -> Bool {
        guard intoMatrix(url), let session else { return false }
        let here = roomId
        Task {
            let target = try? await session.client.linkTarget(link: url.absoluteString)
            if let room = target?.roomId, target?.joined == true {
                if room == here {
                    if let event = target?.eventId { go(to: event) }
                } else {
                    if let event = target?.eventId { LinkedMessage.keep(event, in: room) }
                    openRoom(room)
                }
            } else if let address = target?.address {
                joining = LinkedRoom(address: address, eventId: target?.eventId)
            } else if let user = target?.userId {
                person(user)
            } else if url.scheme?.lowercased() == "matrix" {
                // (iOS would only hand it back to this app.)
                conversation?.tell(t("This link does not lead to a room, a message or a person."))
            } else {
                // Not a link the core knows what to do with after all: a page, then.
                await UIApplication.shared.open(url)
            }
        }
        return true
    }
}

/// How many tenths of a second a conversation is given to open before a message is
/// looked for in it: until it is open, nothing is at hand.
private let openingWait = 100

private final class PinVisibilityHeard: PinVisibilityListener, Sendable {
    private let changes: AsyncStream<UInt32>.Continuation
    init(_ changes: AsyncStream<UInt32>.Continuation) { self.changes = changes }
    func onUpdate(revision: UInt32) { changes.yield(revision) }
}

private final class PinChangesHeard: PinChangesListener, Sendable {
    private let changes: AsyncStream<UInt32>.Continuation
    init(_ changes: AsyncStream<UInt32>.Continuation) { self.changes = changes }
    func onChange(number: UInt32) { changes.yield(number) }
}

/// The pinned messages of a conversation (`MessageWork.pins`), asked for as it opens, and asked
/// again for whatever may have changed them: something said in the room, the list of them
/// shown, one pinned or unpinned from here, someone ignored or heard again, and what the core
/// tells of them (another pinned elsewhere, one deleted or corrected far back).
/// A modifier of its own, apart from `MessageWorking`:
/// what it waits on changes with every message in the room, and that one's evaluation again
/// hands the messages new ways to follow a link, which has every message evaluated again too.
private struct PinsAsked: ViewModifier {
    let work: MessageWork
    let session: Session
    let roomId: String
    let conversation: Conversation

    /// The latest the core told of the room's pinned messages.
    @State private var changed: UInt32 = 0

    private var watch: RoomWatch { session.watch(roomId) }
    private var joined: Bool { watch.room?.membership == .joined }

    /// What the pinned messages are asked again for.
    private var pinsKey: [String] {
        ["\(watch.latestAt)", "\(work.showingPinned)", "\(work.pinChanges)", "\(joined)", "\(changed)",
         work.pinVisibility.map { String($0) } ?? ""]
    }

    func body(content: Content) -> some View {
        content
            .task(id: ObjectIdentifier(session)) {
                let (updates, changes) = AsyncStream.makeStream(of: UInt32.self, bufferingPolicy: .bufferingNewest(1))
                let subscription = await session.client.subscribePinVisibility(listener: PinVisibilityHeard(changes))
                defer { subscription.cancel() }
                for await revision in updates {
                    guard !Task.isCancelled else { return }
                    work.updatePinVisibility(revision)
                }
            }
            // Which messages are pinned is part of the room's state, which the room list's sync
            // does not bring: it comes with the room's own subscription, a moment after the
            // conversation opens, and nothing need be said in the room after it. The core tells
            // of it then, as of a pinned message deleted or corrected far back.
            .task(id: "\(ObjectIdentifier(session)) \(roomId) \(joined)") {
                guard joined else { return }
                let (updates, changes) = AsyncStream.makeStream(of: UInt32.self, bufferingPolicy: .bufferingNewest(1))
                guard let subscription = try? await session.client.subscribePinChanges(roomId: roomId, listener: PinChangesHeard(changes))
                else { return }
                defer { subscription.cancel() }
                for await number in updates {
                    guard !Task.isCancelled else { return }
                    changed = number
                }
            }
            .onChange(of: conversation.deleted, initial: true) { _, events in work.pinsDeleted(events) }
            .task(id: pinsKey) {
                work.open(session, roomId: roomId, conversation: conversation)
                guard work.pinVisibility != nil, joined else { return }
                await work.askPins()
            }
    }
}

/// Shows the toast, lists and questions over a conversation and follows links to messages.
/// The pinned bar sits above the other controls in `ConversationFurniture`.
private struct MessageWorking: ViewModifier {
    let work: MessageWork
    let session: Session
    let roomId: String
    let conversation: Conversation
    let scroller: ScrollViewProxy
    /// Whether all of the conversation is in sight (Found.swift).
    @Binding var fits: Bool
    @Binding var looking: Bool
    @Binding var marked: String?
    let close: () -> Void
    @Environment(Furniture.self) private var furniture: Furniture?
    @Environment(\.showPerson) private var showPerson
    @Environment(\.roomStay) private var stay
    /// The way into a thread: none in a thread, which leads into none.
    @Environment(\.openThread) private var openThread

    func body(content: Content) -> some View {
        @Bindable var work = work
        content
            .environment(\.followLink) { url in work.follow(url, person: showPerson) }
            .environment(\.showInConversation) { work.go(to: $0) }
            .environment(\.showReactions) { work.reactions = $0 }
            // (What a button in a message says it did: a block of code copied, MessageWords.swift.)
            .environment(\.tell) { words in work.tell(words) }
            // What was done, said for a moment over the foot of the conversation (Toast.swift).
            .toast(work.told)
            .onAppear { work.open(session, roomId: roomId, conversation: conversation) }
            // The pinned messages, asked for and asked again (by themselves: what they wait on
            // changes with every message in the room).
            .modifier(PinsAsked(work: work, session: session, roomId: roomId, conversation: conversation))
            // A message that a link named, touched in another room, is gone to as this
            // one opens.
            .task {
                work.open(session, roomId: roomId, conversation: conversation)
                if let event = LinkedMessage.take(for: roomId) { work.go(to: event) }
            }
            .task(id: work.going) {
                guard let going = work.going else { return }
                // (One that was asked for a while ago, and left in the middle of: no longer.)
                guard going.isFresh else {
                    looking = false
                    work.arrived(going)
                    return
                }
                looking = true
                // A message said in a thread is read there, as on Android (asked first): the
                // conversation goes to the message the thread hangs under, and then the thread
                // comes in over it with the message marked. (Not both at once: the room's
                // timeline and the thread's would be fetching at the same time.) From a
                // thread, an older message in the same thread is reached there. For another
                // thread or the room itself, `FoundRoom` resolves the destination.
                // (Asked while the conversation opens, below: the server may have to be asked.)
                let client = session.client
                let currentThread = conversation.threadRoot
                let needsThread = openThread != nil || (currentThread != nil && !conversation.items.contains { $0.message?.eventId == going.eventId })
                let asking = needsThread ? Task { [roomId] in
                    try? await client.threadOf(roomId: roomId, eventId: going.eventId)
                } : nil
                // (Not before the conversation is open: nothing is at hand until then. And as
                // it opens, not before what it opens with has come: it is still coming
                // while the number of its messages changes.)
                let opening = work.isOpening
                var (waited, quiet, count) = (0, 0, -1)
                while (conversation.items.isEmpty || (opening && quiet < 4)) && conversation.failed == nil
                        && waited < openingWait && !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(100))
                    waited += 1
                    quiet = conversation.items.count == count ? quiet + 1 : 0
                    count = conversation.items.count
                }
                var thread: OpenThread?
                var inCurrentThread = currentThread == going.eventId
                if let asking {
                    let under = await withTaskCancellationHandler { await asking.value } onCancel: { asking.cancel() }
                    if let currentThread {
                        inCurrentThread = inCurrentThread || currentThread == under
                    } else if let under, openThread != nil, under != going.eventId {
                        thread = OpenThread(under: under, sought: going.eventId)
                    }
                }
                guard !Task.isCancelled else { return }
                // Among what is at hand, it is brought into view and marked; else a part
                // of the room is opened at it, over this conversation. (For a message in a
                // thread, the part is opened for that message: it opens the thread itself.)
                // Once the message a thread hangs under is in view, the thread over it.
                let opener = thread.map { thread in
                    Task {
                        while looking && !Task.isCancelled { try? await Task.sleep(for: .milliseconds(100)) }
                        // Not while older messages are fetched for the conversation, nor just
                        // before it fetches more (it waits half a second between): a thread
                        // opened then left the conversation cut down to its latest twenty
                        // messages afterwards, saying that it began there (the core's or the
                        // SDK's doing; seen on the lab asaroton, 2026-11-22). Ten seconds at most.
                        var (quiet, waited) = (0, 0)
                        while quiet < 7 && waited < 100 && !Task.isCancelled {
                            try? await Task.sleep(for: .milliseconds(100))
                            quiet = conversation.loading ? 0 : quiet + 1
                            waited += 1
                        }
                        guard !Task.isCancelled, work.part == nil else { return }
                        // (Arrived first: come back from the thread, it is not opened again.)
                        work.arrived(going)
                        work.inThread = thread
                    }
                }
                var missing = false
                await goTo(thread?.under ?? going.eventId, in: conversation, around: false, inThread: inCurrentThread, scroller, fits: $fits,
                           looking: $looking, marked: $marked, furniture: furniture) {
                    missing = true
                    if inCurrentThread {
                        work.tell(t("That message cannot be shown."))
                    } else {
                        work.part = Looked(id: going.eventId)
                    }
                }
                // Found, the thread comes in over it once the conversation is still, as the
                // opener waits for (goTo no longer waits out a mark of a moment, which gave it
                // that time); not found, a part of the room is opened instead.
                if let opener {
                    if missing {
                        opener.cancel()
                    } else {
                        await withTaskCancellationHandler { await opener.value } onCancel: { opener.cancel() }
                    }
                }
                // (Called off, this begins again for the same message, or the conversation
                // has left the screen: then it is gone to when it is back.)
                if !Task.isCancelled { work.arrived(going) }
            }
            // The thread a message gone to was said in, with that message marked.
            .navigationDestination(item: $work.inThread) { ThreadView(session: session, roomId: roomId, thread: $0) }
            // (As what a search found is shown, opened at the message from the start.)
            .navigationDestination(item: $work.part) { wanted in
                FoundRoom(session: session, roomId: roomId, sought: wanted.id, pinWalk: stay?.pinWalk) {
                    work.part = nil
                    close()
                }
            }
            .sheet(isPresented: $work.showingPinned) {
                PinnedPage(session: session, work: work).toast(work.toldOnPins, id: "pinned-refusal")
                    // (Its pictures, small, are shown as those in the conversation are.)
                    .environment(\.roomIsPublic, session.watch(roomId).room?.isPublic ?? true)
            }
            .sheet(isPresented: Binding(get: { work.readers != nil }, set: { if !$0 { work.readers = nil } }), onDismiss: {
                // Who was touched in the list is shown once the list is gone.
                if let reader = work.reader { showPerson(reader) }
                work.reader = nil
            }) {
                ReadersList(session: session, readers: work.readers ?? []) { userId in
                    work.reader = userId
                    work.readers = nil
                }
            }
            .sheet(isPresented: Binding(get: { work.reactions != nil }, set: { if !$0 { work.reactions = nil } }), onDismiss: {
                if let reader = work.reader { showPerson(reader) }
                work.reader = nil
            }) {
                ReactionsList(session: session, roomId: roomId, reactions: work.reactions ?? []) { userId in
                    work.reader = userId
                    work.reactions = nil
                }
            }
            .sheet(item: $work.joining) { asked in
                LinkJoining(session: session, asked: asked)
            }
            // How forwarding to several conversations went in each (SendTo.swift).
            .sheet(item: $work.sending) { run in
                SentSummary(session: session, sending: run) { roomId in
                    work.sending = nil
                    if roomId != self.roomId { openRoom(roomId) }
                }
            }
    }
}

extension View {
    /// Around a conversation: what `work` shows over it and does in it.
    func messageWork(_ work: MessageWork, session: Session, roomId: String, conversation: Conversation,
                     scroller: ScrollViewProxy, fits: Binding<Bool>, looking: Binding<Bool>, marked: Binding<String?>,
                     close: @escaping () -> Void) -> some View {
        modifier(MessageWorking(work: work, session: session, roomId: roomId, conversation: conversation,
                                scroller: scroller, fits: fits, looking: looking, marked: marked, close: close))
    }

    /// Around one item of a conversation, what `work` adds to a message: the mark it is
    /// chosen by while messages are chosen, the way to try one again that was not sent,
    /// and who has read up to it, else whether it is on its way or (where it is the `latest`
    /// the server has) with the server.
    func worked(_ item: TimelineItem, session: Session, by work: MessageWork, latest: Bool = false) -> some View {
        MessageWorked(item: item, session: session, work: work, latest: latest) { self }
    }
}

/// A message's row with what `MessageWork` adds to it.
private struct MessageWorked<Row: View>: View {
    let item: TimelineItem
    let session: Session
    let work: MessageWork
    let latest: Bool
    @ViewBuilder let row: () -> Row

    var body: some View {
        let message = item.message
        let choosing = work.chosen != nil && message.map(forwardable) == true
        let receipt = message.flatMap(standing(of:))
        VStack(alignment: .trailing, spacing: Space.xxs) {
            row()
                .choosable(choosing ? message : nil, chosen: message.map { work.chosen?.contains($0.id) == true } ?? false) {
                    if let message { work.toggle(message.id) }
                }
            if let message, case let .failed(said, _, why, serverSaid) = message.sendState {
                UnsentRow(why: unsentWords(why), detail: unsentDetail(why: why, serverSaid: serverSaid, message: said),
                          again: { work.unsent(message, again: true) }, delete: { work.unsent(message, again: false) })
            }
            // Where the message stands, under it on the right, off its ground, as in Element X
            // and on Android: who has read up to it, else whether one's own is on its way or
            // with the server. One as high as another, so that one takes the other's place
            // without a move; the row opens out and fades in where it comes (and closes where it
            // goes), as readers move on from message to message.
            if let receipt {
                Group {
                    switch receipt {
                    case .readers:
                        ReadersRow(session: session, readers: item.readBy) { work.readers = item.readBy }
                    case .sending:
                        // One's own picture says it in words, and can be stopped (PictureFeedback.swift).
                        if let message, ownPicture(message) {
                            PendingPicture { work.unsent(message, again: false) }.padding(.top, MessageMeasure.down)
                        } else {
                            SentMark(sent: false).padding(.top, MessageMeasure.down + 2)
                        }
                    case .sent:
                        SentMark(sent: true, words: message.map { ownPicture($0) } == true ? t("Sent") : nil)
                            .padding(.top, MessageMeasure.down + 2)
                    }
                }
                .frame(minHeight: MessageMeasure.receipt, alignment: .top)
                .padding(.trailing, MessageMeasure.end)
                .transition(.opacity)
            }
        }
        .motion(Motion.standard(), value: receipt)
    }

    /// What is said under `message` of where it stands, if anything. (Under a message: not
    /// under a line about who joined.)
    private func standing(of message: Message) -> Receipt? {
        guard narration(message.body, sender: message.who) == nil else { return nil }
        if !item.readBy.isEmpty { return .readers }
        if case .sending = message.sendState { return .sending }
        return message.isOwn && latest ? .sent : nil
    }

    /// Whether `message` is a picture of the user's own: one that is on its way says so, and
    /// may be stopped; the latest the server has says "Sent", until someone reads it.
    private func ownPicture(_ message: Message) -> Bool {
        guard message.isOwn, case .media(.image, _, _, _, _, _, _, _, _, _, _, _, _) = message.body else { return false }
        return true
    }
}

/// Where a message stands, as said under it: read by some, on its way, or with the server.
private enum Receipt {
    case readers, sending, sent
}
