import SwiftUI

// Sending to several conversations at once (as Element X has shared to several rooms since
// 26.12): words or a file shared from another app, a message forwarded, or several chosen
// together, go to as many conversations as are ticked. As on Android (ui/SendTo.kt) and the
// web (SendTo.tsx): the conversations the user is in, sought by name, each ticked or not; how
// many on the answer that sends ("Send to 3 conversations"), which is the confirmation; then
// how it went in each, as it comes: sent, or not and why, with "Try again". A touch on one
// that has it opens it. What is forwarded may have words of the user's own before it, as a
// message of their own, written under the list. The core sends to each as a message written
// there goes, and one that fails holds up none of the others (several.rs). What another app
// shared, to one conversation alone, is not sent at once: that conversation opens with it laid
// ready in its box ("Open in conversation"), as before several could be chosen
// (ShareInbox.swift).

/// The conversations something can be sent to: those the user is in, not spaces, not one
/// another took the place of, and not `here`.
func destinations(_ rooms: [RoomSummary], here: String? = nil) -> [RoomSummary] {
    rooms.filter { $0.membership == .joined && !$0.isSpace && $0.replacedBy == nil && $0.id != here }
}

/// How what is sent goes to the conversations chosen: forwarded from one, or shared from
/// another app.
enum SendingWay {
    case forward, share

    /// The words of the answer that sends to `count` conversations.
    func words(_ count: Int) -> String {
        switch (self, count) {
        case (.forward, 0): t("Forward")
        case (.forward, 1): t("Forward to 1 conversation")
        case (.forward, _): t("Forward to {n} conversations", ["n": count])
        case (.share, 0): t("Send")
        // (To one, what was shared waits in its box: `SharesToRooms`.)
        case (.share, 1): t("Open in conversation")
        case (.share, _): t("Send to {n} conversations", ["n": count])
        }
    }

    /// What the tests know a row by: "forward-to NAME", "share-to NAME".
    var rowId: String { self == .forward ? "forward-to" : "share-to" }
}

private func nameOf(_ room: RoomSummary) -> String { room.name.isEmpty ? t("Unnamed room") : room.name }

/// The conversations to send to, several at once: sought by name, each ticked by a touch on
/// its row; the answer at the foot says how many and sends (`chosen` is given them, in the
/// list's order, and the words written). Where something is forwarded, a box above that answer
/// for words of the user's own to go before it, in sight however long the list is. A page of a
/// navigation stack, which whoever shows it gives a way out.
struct ChooseRooms: View {
    let session: Session
    let rooms: [RoomSummary]
    let way: SendingWay
    let chosen: ([RoomSummary], String) -> Void

    @State private var sought = ""
    @State private var ticked: Set<String> = []
    @State private var words = ""

    var body: some View {
        let wanted = sought.trimmed
        let shown = wanted.isEmpty ? rooms : rooms.filter { nameOf($0).localizedCaseInsensitiveContains(wanted) }
        // (One that went meanwhile is no longer among those chosen.)
        let picked = rooms.filter { ticked.contains($0.id) }
        // (A name alone in a sheet: a compact row, as on Android and the web.)
        List {
            Group {
                // (A field to search in that is not a row: its own capsule, over the rows.)
                SearchField(t("Search conversations"), text: $sought, id: "rooms-search", size: .compact)
                    .padding(.vertical, Space.s)
                    .listRowInsets(EdgeInsets(top: 0, leading: Space.l, bottom: 0, trailing: Space.l))
                    .listRowSeparator(.hidden)
                if shown.isEmpty && !wanted.isEmpty {
                    EmptyState(text: t("No conversation has that name.")).stateRow()
                }
                ForEach(shown) { room in
                    let name = nameOf(room)
                    let on = ticked.contains(room.id)
                    ListRow(name, leading: .picture(session, id: room.pictureId, name: name, mxc: room.avatarUrl),
                            trailing: .check(on), density: .compact) {
                        if on { ticked.remove(room.id) } else { ticked.insert(room.id) }
                    }
                    .accessibilityIdentifier("\(way.rowId) \(name)")
                }
                // More rooms than the list has so far: asked for as its end comes in sight.
                if session.hasMore && wanted.isEmpty {
                    ProgressView()
                        .frame(maxWidth: .infinity)
                        .onAppear { session.showMore() }
                        .listRowSeparator(.hidden)
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        .surfaces()
        .accessibilityLabel(way == .forward ? t("Rooms to forward to") : t("Conversations to share to"))
        .navigationTitle(way == .forward ? t("Forward to") : t("Share to"))
        .navigationBarTitleDisplayMode(.inline)
        // The answer that sends, at the foot, filled: it says how many ("Send to 3
        // conversations"), which leaves no room for the title beside it in the bar.
        .safeAreaInset(edge: .bottom) {
            let ready = !picked.isEmpty
            VStack(spacing: Space.m) {
                if way == .forward {
                    Field(t("Add a message (optional)"), text: $words, id: "forward-words", kind: .lines(4))
                }
                Button { if ready { chosen(picked, words) } } label: {
                    // (Its words on-primary, as a banner's filled answer has them: the system's
                    // white stood out too little from the dark theme's primary.)
                    Text(way.words(picked.count))
                        .foregroundStyle(ready ? Theme.onPrimary : Theme.onSurfaceVariant)
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                // Before a conversation is chosen, out of reach: in the quiet role on a container's
                // surface, no longer in the primary, and not touched. That surface holds the quiet
                // words at 5.6:1 or more in every theme; on the highest one some had 4.5:1 and no
                // more, which an iPhone SE's coarser pixels drew at 4.45:1. Not `disabled`: iOS
                // fades a disabled filled button's words to its own grey whatever colour they are
                // given (1.1:1 on white). To VoiceOver and the tests it is one all the same
                // ("Forward, dimmed, button"), and the same size as when it is ready.
                .tint(ready ? Theme.primary : Theme.surfaceContainer)
                .controlSize(.large)
                .allowsHitTesting(ready)
                .accessibilityRepresentation {
                    Button(way.words(picked.count)) { if ready { chosen(picked, words) } }
                        .disabled(!ready)
                }
                .accessibilityIdentifier("send-to")
            }
            .padding(.horizontal, Space.l)
            .padding(.vertical, Space.s)
            .background(.bar)
        }
    }
}

/// Hears from the core how it went in each conversation, as it comes.
final class SentToHeard: SentToListener, @unchecked Sendable {
    private let heard: @Sendable (SentTo) -> Void
    init(_ heard: @escaping @Sendable (SentTo) -> Void) { self.heard = heard }
    func onSent(sent: SentTo) { heard(sent) }
}

/// Where something is being sent, and how it went in each conversation so far, by room ID;
/// `again` is "Try again" for one, told how it went there before.
@Observable @MainActor
final class SendingTo: Identifiable {
    let id = UUID()
    let rooms: [RoomSummary]
    private(set) var outcomes: [String: SentTo] = [:]
    let again: @MainActor (RoomSummary, SentTo) async throws -> SentTo

    init(rooms: [RoomSummary], again: @escaping @MainActor (RoomSummary, SentTo) async throws -> SentTo) {
        self.rooms = rooms
        self.again = again
    }

    /// Hears how it went in each, as it comes.
    var listener: SentToHeard {
        SentToHeard { [weak self] sent in
            Task { @MainActor in self?.heard(sent) }
        }
    }

    func heard(_ sent: SentTo) { outcomes[sent.roomId] = sent }

    /// "Try again" in one: "Sending…" there until it is known.
    func tryAgain(_ room: RoomSummary) {
        guard let was = outcomes[room.id] else { return }
        outcomes[room.id] = nil
        Task {
            do {
                heard(try await again(room, was))
            } catch {
                heard(SentTo(roomId: room.id, sent: false, why: .other, detail: said(error), waiting: was.waiting))
            }
        }
    }

    /// Every one not yet heard of, as not sent: what was to send them could not be done
    /// (`detail`, for the logs).
    func failRest(_ why: NotSent, _ detail: String?) {
        for room in rooms where outcomes[room.id] == nil {
            outcomes[room.id] = SentTo(roomId: room.id, sent: false, why: why, detail: detail, waiting: [])
        }
    }

    /// What the summary is headed with.
    var headed: String {
        let total = rooms.count
        let done = rooms.filter { outcomes[$0.id] != nil }.count
        let failed = rooms.filter { outcomes[$0.id]?.sent == false }.count
        if done < total { return total == 1 ? t("Sending…") : t("Sending to {n} conversations…", ["n": total]) }
        if failed > 0 {
            return total == 1 ? t("Not sent") : t("Not sent to {n} of {total} conversations", ["n": failed, "total": total])
        }
        return total == 1 ? t("Sent") : t("Sent to {n} conversations", ["n": total])
    }
}

/// What a conversation it was not sent to says of why, in the same words as on the web and
/// Android: the kinds the core tells apart (`NotSent`, several.rs); what the server said goes
/// to the logs.
func notSentWords(_ why: NotSent?) -> String {
    switch why {
    case .notAllowed: t("Not sent: you may not send there, or you left it.")
    case .tooLarge: t("Not sent: it is too large for the server.")
    case .tooMany: t("Not sent: too many at once. Try again in a moment.")
    case .noConnection: t("Not sent: no connection to the server.")
    case .roomGone: t("Not sent: the conversation is gone or was replaced.")
    case .suspended: t("Not sent: your account is suspended.")
    case .identityChanged: t("Not sent: someone's identity there has changed since you verified them. Open the conversation to settle that.")
    case .unreadable: t("What was shared could not be read.")
    case .notFetched: t("Not sent: the file could not be fetched.")
    case .tooLargeHere: t("Not sent: too large to forward from this device.")
    case .other, nil: t("Could not be sent.")
    }
}

/// The same of how it went in one: why a picture is not to be sent is said in the core's words
/// (`withoutNotes`).
private func notSentWords(_ outcome: SentTo) -> String {
    (outcome.why == .unreadable ? outcome.detail : nil) ?? notSentWords(outcome.why)
}

/// What a notification says of an answer from it that did not go out, in the same words as
/// on Android: the app's own for the kind of failure the core tells from its message
/// `problem` (`not_sent_of`), then what the server said, where it refused it; where it said
/// nothing and the kind has no words, what the core or the app said.
func answerNotSentWords(_ problem: String) -> String {
    let told = notSentOf(said: problem)
    let why = switch told.why {
    case .notAllowed: t("Your answer was not sent: you may not write in this conversation.")
    case .tooLarge: t("Your answer was not sent: it is too large for the server.")
    case .tooMany: t("Your answer was not sent: too many at once. Try again in a moment.")
    case .noConnection: t("Your answer was not sent: no connection to the server.")
    case .roomGone: t("Your answer was not sent: the conversation is gone or was replaced.")
    case .suspended: t("Your answer was not sent: your account is suspended.")
    case .identityChanged: t("Your answer was not sent: someone's identity has changed since you verified them. Open the conversation to settle that.")
    case .unreadable, .notFetched, .tooLargeHere, .other: t("Your answer was not sent.")
    }
    let after = told.serverSaid.map { t("The server said: {words}", ["words": $0]) }
        ?? (unexplained(told.why) ? problem : nil)
    return [why, after].compactMap { $0 }.joined(separator: "\n")
}

/// How sending to several conversations went, in each, as it comes: "Sending…", "Sent", or
/// "Not sent" and why, with "Try again". A touch on one that has it opens it (`open`). A sheet
/// of its own, with "Done" at its bar's end.
struct SentSummary: View {
    let session: Session
    let sending: SendingTo
    let open: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Group {
                    ForEach(sending.rooms) { room in
                        row(room).accessibilityIdentifier("sent-to \(nameOf(room))")
                    }
                }
                .flat()
            }
            .listStyle(.plain)
            .listOfRows()
            .surfaces()
            .navigationTitle(sending.headed)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    SheetAnswer(title: t("Done"), id: "sent-done") { dismiss() }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    @ViewBuilder private func row(_ room: RoomSummary) -> some View {
        let name = nameOf(room)
        let picture = Leading.picture(session, id: room.pictureId, name: name, mxc: room.avatarUrl)
        if let outcome = sending.outcomes[room.id], !outcome.sent {
            ListRow(name, supporting: notSentWords(outcome), leading: picture,
                    trailing: .control(AnyView(
                        Button(t("Try again")) { sending.tryAgain(room) }
                            .buttonStyle(.borderless)
                            .accessibilityIdentifier("send-again")
                    )), wrap: true)
        } else {
            ListRow(name, supporting: sending.outcomes[room.id] == nil ? t("Sending…") : t("Sent"), leading: picture) {
                open(room.id)
            }
        }
    }
}

/// What was shared from another app (`ShareInbox`), while it waits: the conversations to
/// send it to, chosen several at once (`ChooseRooms`), over the list; then it is sent to each,
/// and how it went in each is said in `SentSummary`, in the same sheet. With one, nothing is
/// sent: that conversation opens with what was shared laid ready in its box (`TakesShared`),
/// to be changed or added to before "Send". As on Android (`ShareToRooms`).
struct SharesToRooms: ViewModifier {
    let session: Session
    /// Opens a conversation.
    let open: (String) -> Void

    @State private var sending: SendingTo?
    /// Which share is offered (by `ShareInbox.arrivals`): each a moment after it came, once
    /// what handed it over (iOS's sheet for sharing) has gone from the screen. A number and
    /// not a flag: one left standing from the share before offered the next at the instant
    /// it came, and the sheet came, went and came again (2026-12-10).
    @State private var offered = 0

    private var showing: Binding<Bool> {
        Binding(get: {
            sending != nil || (offered == ShareInbox.shared.arrivals && ShareInbox.shared.waiting != nil)
        }, set: { shown in
            guard !shown else { return }
            if sending != nil { sending = nil } else { ShareInbox.shared.cancel() }
        })
    }

    func body(content: Content) -> some View {
        content
            .task(id: ShareInbox.shared.arrivals) {
                let arrival = ShareInbox.shared.arrivals
                guard ShareInbox.shared.waiting != nil else { return }
                try? await Task.sleep(for: .milliseconds(600))
                if !Task.isCancelled { offered = arrival }
            }
            .sheet(isPresented: showing) {
                if let sending {
                    SentSummary(session: session, sending: sending) { roomId in
                        self.sending = nil
                        open(roomId)
                    }
                } else {
                    NavigationStack {
                        ChooseRooms(session: session, rooms: destinations(session.rooms), way: .share) { rooms, _ in send(to: rooms) }
                            .toolbar {
                                ToolbarItem(placement: .cancellationAction) {
                                    Button(t("Cancel")) { ShareInbox.shared.cancel() }.onGlass().accessibilityIdentifier("share-cancel")
                                }
                            }
                    }
                    .presentationDetents([.medium, .large])
                }
            }
    }

    /// Sends what waits to the conversations chosen; to one, lays it ready there instead.
    private func send(to rooms: [RoomSummary]) {
        if rooms.count == 1 {
            ShareInbox.shared.lay(in: rooms[0].id)
            open(rooms[0].id)
            return
        }
        // (The summary takes the picker's place in the sheet, before what waits is taken, so
        // that the sheet stays.)
        let run = SendingTo(rooms: rooms) { room, was in try await again(room, was) }
        sending = run
        guard let shared = ShareInbox.shared.take() else { return }
        Task {
            let what: Outgoing
            do {
                what = try await read(shared)
            } catch {
                shared.done()
                prepared = .unreadable
                run.failRest(.unreadable, refusal(error))
                return
            }
            prepared = .read(what)
            shared.done()
            do {
                let all = try await session.client.sendToRooms(roomIds: rooms.map(\.id), what: what, listener: run.listener)
                all.forEach(run.heard)
            } catch {
                run.failRest(.other, said(error))
            }
        }
    }

    /// What was shared, as read for sending, kept for "Try again".
    private enum Prepared { case none, read(Outgoing), unreadable }
    @State private var prepared = Prepared.none

    /// "Try again" in one conversation: what waits there goes, or it is sent there anew.
    private func again(_ room: RoomSummary, _ was: SentTo) async throws -> SentTo {
        if !was.waiting.isEmpty { return try await session.client.sendAgain(roomId: room.id, waiting: was.waiting) }
        guard case let .read(what) = prepared else { return was }
        return try await session.client.sendToRooms(roomIds: [room.id], what: what, listener: SentToHeard { _ in }).first ?? was
    }

    /// Reads what was shared: the words, and the file as one picked to send is read (a photo
    /// made smaller, a video's still); throws where the file cannot be, or is not to be sent.
    private func read(_ shared: ShareInbox.Waiting) async throws -> Outgoing {
        guard let file = shared.file else { return Outgoing(text: shared.text, file: nil) }
        return Outgoing(text: shared.text, file: try await readPicked(file).attachment)
    }

    /// Why a picture is not to be sent, in the core's words; nil for anything else.
    private func refusal(_ error: Error) -> String? {
        if case ClientError.PictureRefused(let why) = error { why } else { nil }
    }
}

extension View {
    /// Over the list of rooms: what another app shared, to be sent to the conversations
    /// chosen for it (`SharesToRooms`).
    func sharesToRooms(_ session: Session, open: @escaping (String) -> Void) -> some View {
        modifier(SharesToRooms(session: session, open: open))
    }
}
