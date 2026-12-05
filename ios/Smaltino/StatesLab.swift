import SwiftUI

/// For the tests (StatesLookTests), started with `--states-lab` in a build for testing: the
/// banners (Banner.swift) in each tone and place, over everything else, as Android's
/// StatesTest draws them without a server. Light, dark or black as the settings would have
/// it (`-brightness dark` among the launch arguments). "lab-next" changes the connection's
/// banner in place: catching up, offline, failed, and round again. Started otherwise, and in
/// every build that is not for testing: nothing.
struct StatesLabForTests: ViewModifier {
    func body(content: Content) -> some View {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--states-lab") {
            content.overlay { StatesLab() }
        } else {
            content
        }
        #else
        content
        #endif
    }
}

#if DEBUG
private struct StatesLab: View {
    @State private var said = SyncLine.Said.catchingUp

    var body: some View {
        ScrollView {
            VStack(spacing: Space.s) {
                // Over the list: cards.
                Banner(tone: .warning, text: t("Confirm it is you to read your message history on this device."),
                       symbol: "lock.shield", placement: .card, id: "lab-card-warning",
                       actions: [BannerAction(title: t("Verify"), id: "lab-verify", main: true) {}])
                Banner(tone: .info, text: t("Hear of new messages while smaltino is in the background?"), symbol: "bell",
                       placement: .card, id: "lab-card-info",
                       dismiss: BannerAction(title: t("Not now"), id: "lab-not-now") {},
                       actions: [BannerAction(title: t("Turn on"), id: "lab-turn-on", main: true) {}])
                Group {
                    // Over a conversation: bands, the screen's width.
                    SyncLine(said: said)
                    Banner(tone: .warning, text: t("Offline. Reconnecting…"), symbol: "wifi.slash", id: "lab-offline")
                    Banner(tone: .error, text: t("Sync failed: {message}", ["message": "the server answered 500."]),
                           symbol: "exclamationmark.triangle", id: "lab-failed")
                    Banner(tone: .info, text: t("1 person asks to join"), symbol: "person.badge.plus",
                           id: "lab-one-line", wordsId: "lab-one-line-words",
                           actions: [BannerAction(title: t("View"), id: "lab-view", main: true) {}])
                    Banner(tone: .info, text: t("This room continues an older one."), symbol: "arrow.uturn.backward",
                           id: "lab-continues",
                           actions: [BannerAction(title: t("Older messages"), id: "lab-older", main: true) {}])
                    Banner(tone: .error, text: t("Their messages carry a warning until you withdraw the verification or verify them again."),
                           title: t("{name}'s identity has changed since you verified them.", ["name": "Jan"]),
                           symbol: "exclamationmark.shield", id: "lab-two-line", wordsId: "lab-two-line-words",
                           actions: [BannerAction(title: t("Withdraw verification"), id: "lab-withdraw", main: true) {}])
                    // In the box's place: the main action filled.
                    Banner(tone: .info, text: t("{n} messages chosen", ["n": 2]), placement: .foot, id: "lab-foot",
                           actions: [BannerAction(title: t("Cancel"), id: "lab-cancel") {},
                                     BannerAction(title: t("Forward"), id: "lab-forward", main: true) {}])
                }
                .padding(.horizontal, -Space.l)
            }
            .padding(.horizontal, Space.l)
        }
        .safeAreaInset(edge: .top) {
            Button {
                said = switch said {
                case .catchingUp: .offline
                case .offline: .failed("the server answered 500.")
                case .failed: .catchingUp
                }
            } label: {
                Text(verbatim: "Next")
            }
            .accessibilityIdentifier("lab-next")
        }
        .background(Palette.page)
    }
}
#endif
