import SwiftUI

// Room upgrades: a room moved to a newer version, which made a new room in its place. The old
// one leads to the new one, and the new one back to what was said before. As on Android
// (ui/Upgrades.kt) and the web.

/// In place of the box of a room that was replaced: what happened, and the way to the new room.
struct Replaced: View {
    let session: Session
    let roomId: String
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        // (A banner in the box's place, its way on filled; what went wrong under its words.)
        Banner(tone: .info, text: t("This room has been replaced, and is no longer used. The conversation goes on in the new room."),
               symbol: "arrow.up.forward.square", problem: problem, placement: .foot, id: "replaced",
               actions: [BannerAction(title: busy ? t("Joining…") : t("Go to the new room"), id: "follow-upgrade", main: true,
                                      enabled: !busy) {
                   busy = true
                   problem = nil
                   Task {
                       do {
                           let newer = try await session.client.followUpgrade(roomId: roomId)
                           openRoom(newer)
                       } catch {
                           problem = said(error)
                       }
                       busy = false
                   }
               }])
            .transition(.bar(.bottom), taking: Motion.medium)
    }
}

/// Over a room that replaced another: the way back to what was said there.
struct ContinuesBar: View {
    /// The room this one took the place of.
    let older: String

    var body: some View {
        Banner(tone: .info, text: t("This room continues an older one."), symbol: "arrow.uturn.backward", id: "continues",
               actions: [BannerAction(title: t("Older messages"), id: "older-messages", main: true) { openRoom(older) }])
    }
}
