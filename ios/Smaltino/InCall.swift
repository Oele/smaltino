import SwiftUI

// Seeing that a call is going on in a room, and who is in it: a mark on the room's row in
// the list, and a line under the top of its conversation, with the way into the call. Who
// is in the call is what the room's state says (`RoomSummary.inCall`, read by the core), so
// both follow the room list as it changes. While the app is in the room's call, its bar
// stands there instead (Calls.swift). As on Android (ui/Rooms.kt and ui/Room.kt).

/// The mark on a room's row in the list while a call is going on there; nothing while none
/// is. (The row speaks as one thing, so the mark is found in what the row says, not by a
/// name of its own.)
struct InCallMark: View {
    let room: RoomSummary

    var body: some View {
        if !room.inCall.isEmpty {
            // (A drawing, not words: kept outside the type roles, as small as the badge beside it.)
            Image(systemName: "video.fill")
                .font(.footnote)
                .foregroundStyle(Theme.primary)
                .accessibilityLabel(t("A call is going on"))
        }
    }
}

/// What stands under the top of a conversation about the app's own call while it is in this
/// room's (Calls.swift): its bar. It comes and goes with the call's own screen, which lies
/// over it, and so at once. Other calls are `CallsAround`'s.
struct InCallBar: View {
    let session: Session
    let room: RoomSummary?

    var body: some View {
        if let state = Calls.shared.state, state.account == session.userId, let room, state.roomId == room.id {
            // (Nothing while the call has the whole screen, over this one.)
            if !Calls.shared.screen {
                VStack(spacing: 0) {
                    CallBar(state: state, people: room.inCall, ownId: session.userId)
                    CallStage(state: state, people: room.inCall)
                }
            }
        }
    }
}

/// What stands under the top of a conversation about calls when the app is not in this
/// room's: the bar of one it is in elsewhere, and the line that says who is in a call here,
/// if anyone is, with the way into it. It comes and goes as a bar does (`View.bar`), saying
/// what it said as it goes.
struct CallsAround: View {
    let session: Session
    let room: RoomSummary?
    let told: Told

    /// What is said: the call the app is in elsewhere, and who is in a call here.
    struct Told {
        let elsewhere: CallState?
        let line: String?
    }

    /// What there is to say over `room`'s conversation, if anything. (The user is not named
    /// in the line: they know they are there.)
    @MainActor static func of(_ session: Session, room: RoomSummary?) -> Told? {
        if let state = Calls.shared.state, state.account == session.userId, let room, state.roomId == room.id { return nil }
        let told = Told(elsewhere: CallElsewhere.call(session, outside: room?.id),
                        line: inCallLine(room?.inCall ?? [], ownId: session.userId))
        return told.elsewhere == nil && told.line == nil ? nil : told
    }

    var body: some View {
        VStack(spacing: 0) {
            if let elsewhere = told.elsewhere {
                CallBar(state: elsewhere, people: [], ownId: session.userId, elsewhere: true)
            }
            if let line = told.line {
                // (A banner, a ground of its own: the messages do not show through. Banner.swift.)
                Banner(tone: .info, text: line, symbol: "video.fill", wordsId: "call-bar",
                       actions: room.map { room in RoomCall.offer(room, in: session) == .join ? [
                           BannerAction(title: t("Join the call"), id: "call-join", main: true) {
                               Task { await Calls.shared.join(session, room: room) }
                           },
                       ] : [] } ?? [])
            }
        }
    }
}
