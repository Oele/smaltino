import SwiftUI

/// Coming back to what happened while the app was away.
///
/// When the app comes back on screen (Background.swift), or starts, what the device kept is
/// shown at once: the rooms, and the conversation that is opened, from the core's cache.
/// Meanwhile the core catches up with the server: two answers of its sync, which come at
/// once unless there is much to bring or the network is slow (a device just woken, after a
/// night away). For that while a line over the list and over the conversation says so,
/// once it has taken a moment (a quick one is not worth a flash), as the same banner says
/// when the server cannot be reached (`SyncLine`).
///
/// What the sync then brings may cut a conversation's start off: the core's event cache
/// takes an answer that says "more came than this" (a gap) as a reason to let go of all it
/// held of the room but the newest part, and the older messages come back only as the
/// conversation is paged back. The conversation then goes to its latest message
/// (`CutWatch`, `LatestAfterACut`): left where it was scrolled to, it showed nothing at
/// all, as what it had scrolled to was gone, and the paging back that brings the rest never
/// began.

/// Hears from the core whether the app is catching up with the server.
final class CatchingUpHeard: CatchingUpListener, @unchecked Sendable {
    private let heard: @Sendable (Bool) -> Void
    init(_ heard: @escaping @Sendable (Bool) -> Void) { self.heard = heard }
    func onChange(catchingUp: Bool) { heard(catchingUp) }
}

/// The banner over the list and over a conversation: catching up (with a spinner), offline
/// (amber: the user may want to look at their connection), or the sync failed (the error
/// tone). One banner, whose tone and words change in place as the connection does; it comes
/// and goes as a bar does (`View.bar`). Over the list a card, over a conversation a band.
struct SyncLine: View {
    let said: Said
    var placement: BannerPlacement = .top

    /// What the line says: that the app catches up, or what the connection's trouble is.
    enum Said: Equatable {
        case catchingUp
        case offline
        case failed(String)
    }

    /// What there is to say for `session`, if anything.
    static func of(_ session: Session) -> Said? {
        if session.catchingUp, session.sync == .running { return .catchingUp }
        switch session.sync {
        case .offline: return .offline
        case .error(let message): return .failed(message)
        default: return nil
        }
    }

    var body: some View {
        let banner = switch said {
        case .catchingUp: Banner(tone: .info, text: t("Catching up…"), busy: true, placement: placement, id: "catching-up")
        case .offline: Banner(tone: .warning, text: t("Offline. Reconnecting…"), symbol: "wifi.slash", placement: placement,
                              id: "offline")
        case let .failed(message): Banner(tone: .error, text: t("Sync failed: {message}", ["message": message]),
                                          symbol: "exclamationmark.triangle", placement: placement, id: "sync-failed")
        }
        if placement == .card {
            banner.listCard()
        } else {
            banner
        }
    }
}

extension View {
    /// A banner as a card over the list, 16 in from its edges, on the list's ground (this one,
    /// and the suspended account's: Restricted.swift).
    func listCard() -> some View {
        padding(.horizontal, Space.l)
            .padding(.vertical, Space.xs)
            // (Behind it only: a colour would otherwise reach up over the list's title.)
            .background(Palette.page, ignoresSafeAreaEdges: [])
    }
}

extension View {
    /// The banner over this view while the app catches up with `session`'s server or cannot
    /// reach it (`SyncLine`), as a card over a list or a band over a conversation: it comes
    /// and goes as a bar does. None over a conversation beside the list (a wide screen): the
    /// list's is beside it, as on the web.
    /// (None either where `shown` is false: over the list made compact, which is too narrow
    /// for it, and has the conversation beside it say it: ListFold.swift.)
    func syncLine(_ session: Session, placement: BannerPlacement = .top, shown: Bool = true) -> some View {
        modifier(SyncLining(session: session, placement: placement, shown: shown))
    }
}

private struct SyncLining: ViewModifier {
    let session: Session
    let placement: BannerPlacement
    let shown: Bool
    @Environment(\.listBeside) private var listBeside

    func body(content: Content) -> some View {
        content.bar(.top, listBeside || !shown ? nil : SyncLine.of(session)) { SyncLine(said: $0, placement: placement) }
    }
}

private struct ListBesideKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// Whether the room list stands beside what is shown, with its own line of the sync over
    /// it (RoomsView.swift: a wide screen, the list whole there).
    var listBeside: Bool {
        get { self[ListBesideKey.self] }
        set { self[ListBesideKey.self] = newValue }
    }
}

/// The oldest message the items of a conversation showed in `before` and no longer show in
/// `after`, where fewer are shown: its start was cut off between the two. What a gap in what
/// the sync brought does (see above); not a message that is deleted, which stays as one
/// that was. Nil where nothing was cut off.
func cutStart(_ before: [TimelineItem], _ after: [TimelineItem]) -> String? {
    guard after.count < before.count,
          let oldest = before.lazy.compactMap({ $0.message?.eventId }).first,
          !after.contains(where: { $0.message?.eventId == oldest }) else { return nil }
    return oldest
}

/// Tells a conversation whose start was cut off (`cutStart`) from one that showed less for
/// a moment only. The core's timeline of a room does that too: as a thread of the room was
/// opened over its conversation, or the room's info and files, the conversation went from
/// 39 items to its latest 21 and back to the same 39 within a few milliseconds (seen in the
/// lab, 2026-11-24; also from 48 to 20 and back within 40 ms). Taken for a cut, that had the
/// conversation follow its latest (`LatestAfterACut`) until the reader moved it, and the
/// next change pulled it away from a message just gone to, or from the message a thread
/// hangs under once the thread was left. So it is a cut once the messages shown before have
/// not come back, the very same ones, within half a second. After a gap they do not: the gap
/// came with something new, which is among them when the rest has been paged back.
@MainActor
final class CutWatch {
    /// The messages shown before the cut, by event ID, while they may still come back.
    private var held: [String]?
    private var waiting: Task<Void, Never>?

    /// The conversation's items changed from `before` to `after`; `cut` is called once its
    /// start is known to have been cut off.
    func heard(_ before: [TimelineItem], _ after: [TimelineItem], cut: @escaping @MainActor () -> Void) {
        if let held {
            let now = after.compactMap { $0.message?.eventId }
            if now == held {
                waiting?.cancel()
                self.held = nil
                NSLog("smaltino: the conversation showed %d items for a moment, and all again", before.count)
            } else if let lost = held.first, now.contains(lost) {
                // (Back with more, or with others: paged back after a gap.)
                waiting?.cancel()
                self.held = nil
                cut()
            }
            return
        }
        guard cutStart(before, after) != nil else { return }
        held = before.compactMap { $0.message?.eventId }
        waiting = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(500))
            guard let self, !Task.isCancelled, self.held != nil else { return }
            self.held = nil
            cut()
        }
    }
}

/// After the conversation's start was cut off (`CutWatch`): it goes to its latest message,
/// and stays there while the messages before come back, page after page, until the reader
/// moves it, or a message is gone to. Left to itself, a scroll view whose few messages were
/// all in sight stays at its top as messages are put above them: it showed the start of the
/// conversation, and what came last was out of sight (seen in the tests of a start from a
/// notification). Without iOS 18, which tells when the reader moves it, it stays at the
/// latest for half a minute.
struct LatestAfterACut: ViewModifier {
    let conversation: Conversation
    let scroller: ScrollViewProxy
    /// What to scroll to the foot of: all the messages.
    let all: String
    /// Whether a message is being gone to (Found.swift): the reader asked to be there, not
    /// at the latest. A cut meanwhile is the going's to deal with: it pages back as far as the
    /// message lies, or opens the room at it.
    let going: Bool
    /// False in a part of the room around an older message, which no gap in what the sync
    /// brings reaches, and whose foot fetches newer messages while it is in sight.
    let enabled: Bool
    @State private var following = false
    @State private var since = Date.distantPast

    func body(content: Content) -> some View {
        content
            .onChange(of: conversation.resets) {
                guard enabled, !going else { return }
                NSLog("smaltino: the conversation's start was cut off; it goes to its latest")
                following = true
                since = Date()
                scroller.scrollTo(all, anchor: .bottom)
            }
            // Going to a message moves the conversation as the reader's own hand does: left
            // following the latest, the next change took it away from the message again.
            .onChange(of: going) { _, now in
                if now { following = false }
            }
            .onChange(of: conversation.count) {
                guard following else { return }
                if #unavailable(iOS 18.0), Date().timeIntervalSince(since) > 30 {
                    following = false
                    return
                }
                scroller.scrollTo(all, anchor: .bottom)
            }
            .modifier(ReaderMoves { following = false })
    }
}

/// Calls `moved` when the reader moves the scroll view, where iOS tells (iOS 18 on).
private struct ReaderMoves: ViewModifier {
    let moved: () -> Void

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content.onScrollPhaseChange { _, phase in
                if phase == .interacting { moved() }
            }
        } else {
            content
        }
    }
}
