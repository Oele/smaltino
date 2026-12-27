import AVFoundation
import Combine
import SwiftUI

// Being in a call: joining or starting one from a conversation, and its bar, which says
// where the call stands and has its buttons. The call's own screen is CallScreen.swift. The
// media is ios/CallMedia/CallSession.swift's; this is the app's side of it. As Android's
// Calls.kt and ui/Calls.kt.

/// The one call this app can be in, kept for as long as the app runs, whatever is on screen.
@Observable @MainActor
final class Calls {
    static let shared = Calls()

    /// The call that is going on, or was and has something left to say; none otherwise.
    private(set) var state: CallState?
    /// Whether the call has the whole screen (CallScreen.swift), as against a bar over its
    /// conversation: from when it is started or answered, until the way back is taken.
    var screen = false

    @ObservationIgnored private var session: CallSession?
    /// Which call `session` is, so that what an earlier one still says is not taken for its.
    @ObservationIgnored private(set) var turn = 0
    /// How many calls are being joined (`join`), what iOS asks first included.
    @ObservationIgnored private(set) var joining = 0
    /// Whether a call to one person is being got ready (PersonCalls.swift): one at a time.
    var dialing = false
    /// What the extension that broadcasts the screen tells (ScreenBroadcast.swift).
    @ObservationIgnored private var broadcasts: AnyCancellable?

    init() {
        // (Its notification while the app is out of sight: InCallNotification.swift.)
        InCallNotification.begin()
        if ScreenBroadcast.here {
            broadcasts = ScreenBroadcast.watch { [weak self] going in self?.broadcast(going) }
        }
    }

    /// Whether a call is going on: the core then goes on syncing while the app is out of
    /// sight, as the keys of the call come through it (Background.swift).
    var going: Bool { state.map { !$0.over } ?? false }

    /// Whether the app stands in for the microphone with a tone: for the tests, on a Mac
    /// that has no microphone (CallTone.swift), as for voice messages (Recording.swift).
    static let standIn: Bool = {
        #if DEBUG
        ProcessInfo.processInfo.arguments.contains("--no-microphone")
        #else
        false
        #endif
    }()

    /// Joins the call of a room, or starts it; leaves the one that was going on elsewhere.
    /// iOS asks the user for the microphone first where it has not; refused, the call is
    /// joined all the same, to listen. So it is where iOS cannot ask, the app being out of sight.
    ///
    /// The call is on iOS's own call screen too, where there is one: answered there (`answered`,
    /// as it goes by there), or told of there now (SystemCalls.swift).
    ///
    /// Where it is a call to one person (PersonCalls.swift, whence it comes), `person` says whom,
    /// and whether the camera is on from the start: the core joins it only while they, and they
    /// alone, would be reached.
    func join(_ account: Session, room: RoomSummary, answered: UUID? = nil, person: CallPerson? = nil) async {
        joining += 1
        defer { joining -= 1 }
        // The room's missed calls are answered with it (CallNotifications.swift).
        CallNotifications.answered(room.id, account: account.userId)
        await askForTheMicrophone()
        if let answered, !SystemCalls.shared.joins(answered) { return }
        session?.leave()
        // One sound at a time: what was playing gives way to the call.
        Sounds.shared.stop()
        turn += 1
        let mine = turn
        let name = person?.name ?? (room.name.isEmpty ? t("Unnamed room") : room.name)
        var bySystem = answered != nil
        if answered == nil { bySystem = await SystemCalls.shared.join(with: name, video: person?.video == true) }
        // (Another call was joined meanwhile.)
        guard mine == turn else { return }
        let began = CallSession(client: account.client, roomId: room.id, roomName: name,
                                encrypted: room.isEncrypted, standIn: Self.standIn,
                                systemSound: bySystem) { [weak self] now in
            self?.heard(now, in: mine)
        }
        session = began
        screen = true
        began.start(person: person?.id, video: person?.video == true)
    }

    /// Has iOS ask for the microphone where it has not: only while the app is in front. Asked
    /// out of sight (a call answered on the locked device), iOS would show nothing, and not
    /// answer.
    private func askForTheMicrophone() async {
        guard !Self.standIn, UIApplication.shared.applicationState != .background else { return }
        _ = await AVAudioApplication.requestRecordPermission()
    }

    /// Gives the call the whole screen, or goes back to the conversation.
    func showScreen(_ on: Bool) {
        screen = on && state != nil
    }

    private func heard(_ now: CallState, in call: Int) {
        guard call == turn else { return }
        // A call that was left has nothing more to say. One that ended some other way says
        // why, until that is closed (`dismiss`).
        let left = now.over && now.problem == nil
        state = left ? nil : now
        if left {
            session = nil
            screen = false
        }
        SystemCalls.shared.follow(state)
        InCallNotification.follow(state)
        // Over while the app is out of sight: it lets go of its stores now.
        if now.over { Background.shared.callOver() }
    }

    /// Keeps the microphone silent, or lets it be heard again. iOS asks the user first
    /// where it has not.
    func mute(_ muted: Bool) {
        guard let session else { return }
        Task {
            if !muted { await askForTheMicrophone() }
            session.mute(muted)
        }
    }

    /// Holds the call for another of the device's, or takes it up again: as iOS's call screen
    /// says (SystemCalls.swift).
    func hold(_ on: Bool) { session?.hold(on) }

    /// Turns the camera on or off. iOS asks the user first where it has not.
    func film(_ on: Bool) {
        guard let session else { return }
        Task {
            if on && !Self.standIn && AVCaptureDevice.authorizationStatus(for: .video) == .notDetermined {
                _ = await AVCaptureDevice.requestAccess(for: .video)
            }
            session.film(on)
        }
    }

    /// Turns to the other camera of the device.
    func turnCamera() { session?.turnCamera() }

    /// Has what the others say come from the loudspeaker, or not.
    func speak(_ on: Bool) { session?.speak(on) }

    /// Shows our screen to the others, or stops. Shown, it is the device's whole screen,
    /// whatever app is on it, from the extension that broadcasts it: iOS's picker is shown,
    /// in which the user starts the broadcast (or does not, which says nothing), and the screen
    /// goes to the call when it has begun (`broadcast`). As Android's, which asks Android first.
    func shareScreen(_ on: Bool) {
        guard let session else { return }
        if !on { return session.share(false) }
        // One going already (begun from Control Center, say): sent as it is.
        if ScreenBroadcast.going { session.share(true) } else { ScreenBroadcast.pick() }
    }

    /// A broadcast of the screen began, or ended: however it did, from the picker or from
    /// iOS's own controls (the red mark in the status bar, Control Center).
    private func broadcast(_ going: Bool) {
        NSLog("smaltino-call: a broadcast of the screen %@", going ? "began" : "ended")
        guard let session, state?.over != true else {
            // Begun with no call to show it in (from Control Center): let go of at once.
            if going { ScreenBroadcast.stop() }
            return
        }
        session.share(going)
    }

    /// Shows an emoji in the call for a moment.
    func react(_ emoji: String) {
        session?.gesture { try await $0.react(emoji: emoji) }
    }

    /// Raises our hand, or lowers it.
    func raiseHand(_ up: Bool) {
        session?.gesture { try await $0.setHand(raised: up) }
    }

    func leave() {
        NSLog("smaltino-call: leaving the call, as asked")
        session?.leave()
    }

    /// Takes away what is left to read of a call that is over.
    func dismiss() {
        guard state?.over == true else { return }
        session = nil
        state = nil
        screen = false
    }

    /// An account is signed out: a call it is in is left, and nothing is left to read of it.
    func forget(_ account: String) {
        guard state?.account == account else { return }
        session?.leave()
        session = nil
        state = nil
        screen = false
        SystemCalls.shared.follow(nil)
        InCallNotification.follow(nil)
    }
}

/// A call's trouble in the user's words.
func callProblemWords(_ problem: CallProblem) -> String {
    switch problem {
    case .reconnecting: t("Reconnecting to the call…")
    case .lost: t("The connection to the call was lost.")
    case .microphone(let why): t("The microphone could not be used: {problem}", ["problem": why ?? t("iOS has not allowed it.")])
    case .camera(let why): t("The camera could not be used: {problem}", ["problem": why ?? t("iOS has not allowed it.")])
    case .screen(let why): t("The screen could not be shown: {problem}", ["problem": why])
    case let .declined(userId, name): t("{name} declined the call.", ["name": name ?? localpart(userId)])
    case .ended(let words), .notBegun(let words): words
    }
}

/// That someone left the call, said where nobody else is in it any more: in a call of two,
/// until it ends here a moment later (as on Android and the web).
func callLeft(_ left: CallLeaver) -> String {
    t("{who} left", ["who": left.name ?? localpart(left.userId)])
}

/// That someone is waited for, if anyone is: the homeserver has not heard from them for a while,
/// and they are in the call still (as on Android and the web).
func callWaiting(_ state: CallState) -> String? {
    var names: [String] = []
    for away in state.away {
        let name = away.name ?? localpart(away.userId)
        if !names.contains(name) { names.append(name) }
    }
    return names.isEmpty ? nil : t("Waiting for {name}…", ["name": names.joined(separator: ", ")])
}

/// The same where nobody else is in the call (`others`) but people who are waited for: that is
/// then all there is to say of it.
func callOnlyWaiting(_ state: CallState, _ others: [CallMember]) -> String? {
    guard !others.isEmpty, others.allSatisfy({ other in state.away.contains { $0.memberId == other.memberId } }) else { return nil }
    return callWaiting(state)
}

/// That whoever is `unheard` hears and sees nothing of us, and why: the first by name, the others
/// counted (as on Android and the web).
func callUnheard(_ unheard: [Person]) -> String {
    let name = unheard.first.map { $0.displayName ?? localpart($0.userId) } ?? ""
    return switch unheard.count {
    case 0: ""
    case 1: t("{name} can't hear or see you: their identity changed.", ["name": name])
    case 2: t("{name} and 1 other can't hear or see you: their identity changed.", ["name": name])
    default: t("{name} and {n} others can't hear or see you: their identity changed.", ["name": name, "n": unheard.count - 1])
    }
}

/// What a member goes by: as the room has them in its call (`people`), or, waited for, as the
/// call has them.
func callMemberName(_ state: CallState, _ people: [Person], _ userId: String) -> String {
    people.first { $0.userId == userId }?.displayName ?? state.away.first { $0.userId == userId }?.name ?? localpart(userId)
}

/// What the bar says of where the call stands. `people` are the room's people in the call,
/// for their names.
func callStanding(_ state: CallState, people: [Person], ownId: String) -> String {
    if state.over {
        if case .notBegun(let words) = state.problem { return words }
        return state.problem.map { t("The call ended: {problem}", ["problem": callProblemWords($0)]) } ?? t("You left the call.")
    }
    switch state.status {
    case nil, .joining: return t("Joining the call…")
    case .disconnected: return t("The call lost its connection, and is trying to get it back…")
    case .leaving, .left: return t("Leaving the call…")
    default:
        if state.held { return t("The call is on hold.") }
        let others = state.members.filter { !$0.own && $0.userId != ownId }
        if let waiting = callOnlyWaiting(state, others) { return waiting }
        var names: [String] = []
        for member in others {
            let name = callMemberName(state, people, member.userId)
            if !names.contains(name) { names.append(name) }
        }
        let inIt = switch names.count {
        case 0: state.left.map(callLeft) ?? t("You are in the call. Nobody else is yet.")
        case 1: t("In the call with {name}.", ["name": names[0]])
        default: t("In the call with {names}.", ["names": names.joined(separator: ", ")])
        }
        return callWaiting(state).map { "\(inIt) \($0)" } ?? inIt
    }
}

/// The bar of the call that is going on: who one is in it with, the microphone and the way
/// out. It stands over the conversation the call is in, and leads to the call's own screen;
/// `elsewhere`, it stands over another screen, names the room, and a touch on it leads
/// there. On the call's own screen (`onBack` given) it has all of the call's buttons, under
/// what it says, and the way back to the conversation.
struct CallBar: View {
    let state: CallState
    /// The room's people in the call, for their names.
    let people: [Person]
    let ownId: String
    var elsewhere = false
    var onBack: (() -> Void)?

    private var onScreen: Bool { onBack != nil }

    private var failed: Bool { state.over && state.problem != nil }

    private var told: String {
        var said = elsewhere ? "\(state.roomName): " : ""
        said += callStanding(state, people: people, ownId: ownId)
        if !state.over, let problem = state.problem { said += " " + callProblemWords(problem) }
        if !state.over, state.unsaid { said += " " + t("Could not send the reaction.") }
        return said
    }

    var body: some View {
        Group {
            if onScreen {
                VStack(spacing: Space.s) {
                    saying
                    // (Closer together where they would not fit: a narrow device, a camera
                    // to turn to; on two lines where even that is too wide, as on Android.)
                    CallButtonRows(wide: Space.m, spacing: Space.xs) { buttons }
                }
                .padding(.horizontal, Space.l)
                .padding(.vertical, Space.s)
                .frame(maxWidth: .infinity)
            } else {
                // (The buttons are touched over 44 points, more than they are drawn: that
                // keeps them apart, and from the words, and the bar as high and its red circle
                // as near the edge as before.)
                HStack(spacing: 0) {
                    HStack(spacing: Space.s) {
                        // (A drawing, not words: kept outside the type roles, at iOS's size for a
                        // symbol beside small words.)
                        Image(systemName: "video.fill")
                            .font(.footnote)
                            .accessibilityHidden(true)
                        saying
                            .padding(.vertical, Space.xs)
                    }
                    buttons
                }
                .padding(.leading, Space.l)
                .padding(.trailing, Space.xxs)
            }
        }
        // On the theme's secondary container, as on Android and the web; the colours of an
        // error where the call failed. Of a colour of its own, not a tint: over the
        // conversation, where large text makes the bar tall, the messages under it showed
        // through the tint (until 24 November 2026).
        .foregroundStyle(failed ? Theme.onErrorContainer : Theme.onSecondaryContainer)
        .background(failed ? Theme.errorContainer : Theme.secondaryContainer)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("in-call-bar")
    }

    private var saying: some View {
        Text(told)
            .font(.bodyMedium)
            .multilineTextAlignment(onScreen ? .center : .leading)
            .frame(maxWidth: .infinity, alignment: onScreen ? .center : .leading)
            .contentShape(Rectangle())
            .onTapGesture {
                if elsewhere {
                    Push.shared.opened = state.roomId
                } else if !onScreen && !state.over {
                    Calls.shared.showScreen(true)
                }
            }
            .accessibilityAddTraits(elsewhere || (!onScreen && !state.over) ? .isButton : [])
            .accessibilityIdentifier("call-told")
            // For who cannot hear whether it has: whether the SFU is reached, and whether
            // anyone's sound has come through (as Android's bar says it, and its tests read
            // it).
            .accessibilityValue([state.connected ? "connected" : nil, state.heard.isEmpty ? nil : "heard"]
                .compactMap { $0 }.joined(separator: " "))
    }

    @ViewBuilder private var buttons: some View {
        if state.over {
            CallButton(symbol: "xmark", label: t("Close"), id: "call-close", large: onScreen) { Calls.shared.dismiss() }
        } else {
            CallButton(symbol: state.muted ? "mic.slash.fill" : "mic.fill",
                       label: state.muted ? t("Unmute the microphone") : t("Mute the microphone"),
                       id: "call-microphone", large: onScreen) { Calls.shared.mute(!state.muted) }
            if let onBack {
                CallButton(symbol: state.camera ? "video.fill" : "video.slash.fill",
                           label: state.camera ? t("Turn the camera off") : t("Turn the camera on"),
                           id: "call-camera", large: true) { Calls.shared.film(!state.camera) }
                // The other camera, front or back: while one is on, on a device that has two.
                if state.camera && state.cameraChoice {
                    CallButton(symbol: "arrow.triangle.2.circlepath.camera",
                               label: state.backCamera ? t("Switch to the front camera") : t("Switch to the back camera"),
                               id: "call-turn-camera", large: true) { Calls.shared.turnCamera() }
                }
                // (Only where there is something besides the loudspeaker: not on an iPad.)
                if state.speakerChoice {
                    CallButton(symbol: state.speaker ? "speaker.wave.2.fill" : "speaker.slash.fill",
                               label: state.speaker ? t("Turn the loudspeaker off") : t("Turn the loudspeaker on"),
                               id: "call-speaker", large: true) { Calls.shared.speak(!state.speaker) }
                }
                // Lit while it is shown, as on Android and the web. (Only where this build has
                // the extension that broadcasts the screen: an app alone can show only itself.)
                if ScreenBroadcast.here {
                    CallButton(symbol: "rectangle.inset.filled.and.person.filled",
                               label: state.screen ? t("Stop showing your screen") : t("Show your screen"),
                               id: "call-share-screen", large: true, lit: state.screen) { Calls.shared.shareScreen(!state.screen) }
                }
                if let up = state.ownHand { CallReactionsButton(up: up) }
                CallButton(symbol: "text.bubble.fill", label: t("Back to the conversation"), id: "call-back", large: true, act: onBack)
            } else if !elsewhere {
                CallButton(symbol: "arrow.up.left.and.arrow.down.right", label: t("Show the call"), id: "call-show", large: false) {
                    Calls.shared.showScreen(true)
                }
            }
            // A round button as the others, red, with a call put down, as phones have it: no
            // word, which a narrow device or large text broke in two ("Le", "ave"). In iOS's
            // own red, as iOS's and CallKit's call screens hang up (design step 9, Q2).
            CallButton(symbol: "phone.down.fill", label: t("Leave the call"), id: "call-leave", large: onScreen, ground: .red) {
                Calls.shared.leave()
            }
        }
    }
}

/// One of the call's round buttons, drawn by a symbol and named for who cannot see it, as
/// Android's are drawn (ui/Calls.kt, `DrawnButton`): no word in it. On a `ground` of its own
/// colour (the way out: red), the symbol white. Touched over 44 points at least, as iOS asks
/// of anything to be touched (and Android's are over 48), also where its circle is drawn
/// smaller: in the bar over a conversation. `lit`, it is drawn on white: what it switches on
/// is on (the screen that is shown).
struct CallButton: View {
    let symbol: String
    let label: String
    let id: String
    let large: Bool
    var ground: Color?
    var lit = false
    let act: () -> Void

    /// Its drawing's colour: white on a ground of its own; on none, the colour of the bar's own
    /// words (the theme's on-secondary-container, on-error-container where the call failed),
    /// as Android's take the colour of what they stand on (`LocalContentColor`).
    private var ink: AnyShapeStyle {
        if lit { return AnyShapeStyle(Color.black) }
        return ground == nil ? AnyShapeStyle(ForegroundStyle()) : AnyShapeStyle(Color.white)
    }

    private var circle: AnyShapeStyle {
        if lit { return AnyShapeStyle(Color.white) }
        return ground.map { AnyShapeStyle($0) } ?? (large ? AnyShapeStyle(.white.opacity(0.14)) : AnyShapeStyle(.clear))
    }

    /// How large its circle is drawn: as the others on the call's screen, smaller in the bar.
    private var drawn: CGFloat { large ? 48 : 32 }

    var body: some View {
        Button(action: act) {
            // (A drawing, not words: kept outside the type roles, at iOS's sizes for a symbol in a
            // circle of 48 or 32.)
            Image(systemName: symbol)
                .font(large ? .title3 : .body)
                // (Larger text makes the drawing larger only so far: past that it would stand
                // out of its circle, which keeps its size, as Android's do.)
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .foregroundStyle(ink)
                .frame(width: drawn, height: drawn)
                .background(circle, in: Circle())
                .frame(width: max(drawn, 44), height: max(drawn, 44))
                .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(label)
        .accessibilityAddTraits(lit ? .isSelected : [])
        .accessibilityIdentifier(id)
    }
}

/// The call's buttons side by side, centred, `wide` apart where that leaves them room on one
/// line; else `spacing` apart, on as many lines as they need where one is too narrow for them
/// all (a device with two cameras and an earpiece, with the camera on, and the screen's
/// button), as Android's and the web's wrap. (One layout, rather than a `ViewThatFits` of a
/// stack and this, which can go on choosing again: LargeText.swift, `BesideOrUnder`.)
private struct CallButtonRows: Layout {
    let wide: CGFloat
    let spacing: CGFloat

    /// How far apart the buttons stand in `width`: `wide` where they all fit on one line so.
    private func apart(_ width: CGFloat?, _ subviews: Subviews) -> CGFloat {
        guard let width else { return wide }
        let all = subviews.map { $0.sizeThatFits(.unspecified).width }.reduce(0, +)
        return all + wide * CGFloat(max(subviews.count - 1, 0)) <= width ? wide : spacing
    }

    /// Which buttons go on which line, within `width`, `apart` apart.
    private func lines(_ width: CGFloat?, _ apart: CGFloat, _ subviews: Subviews) -> [[LayoutSubviews.Element]] {
        var lines: [[LayoutSubviews.Element]] = []
        var used: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified).width
            if let width, let line = lines.last, !line.isEmpty, used + apart + size > width {
                lines.append([])
                used = 0
            }
            if lines.isEmpty { lines.append([]) }
            used += (lines[lines.count - 1].isEmpty ? 0 : apart) + size
            lines[lines.count - 1].append(subview)
        }
        return lines
    }

    private func size(of line: [LayoutSubviews.Element], _ apart: CGFloat) -> CGSize {
        let sizes = line.map { $0.sizeThatFits(.unspecified) }
        return CGSize(width: sizes.map(\.width).reduce(0, +) + apart * CGFloat(max(line.count - 1, 0)),
                      height: sizes.map(\.height).max() ?? 0)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil }
        let apart = apart(width, subviews)
        let sizes = lines(width, apart, subviews).map { size(of: $0, apart) }
        return CGSize(width: sizes.map(\.width).max() ?? 0,
                      height: sizes.map(\.height).reduce(0, +) + apart * CGFloat(max(sizes.count - 1, 0)))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let apart = apart(bounds.width, subviews)
        var y = bounds.minY
        for line in lines(bounds.width, apart, subviews) {
            let whole = size(of: line, apart)
            var x = bounds.midX - whole.width / 2
            for subview in line {
                let size = subview.sizeThatFits(.unspecified)
                subview.place(at: CGPoint(x: x, y: y + whole.height / 2), anchor: .leading, proposal: ProposedViewSize(size))
                x += size.width + apart
            }
            y += whole.height + apart
        }
    }
}

/// The call that is going on in another room than the one on screen, or over the room list:
/// its bar, which leads there. Nothing while there is none.
struct CallElsewhere: View {
    let session: Session
    /// The room on screen, if any: its own call is shown in it (InCallBar).
    var roomId: String?

    /// The call the app is in, if it is in one in another room than `roomId`.
    @MainActor static func call(_ session: Session, outside roomId: String? = nil) -> CallState? {
        guard let state = Calls.shared.state, state.account == session.userId, state.roomId != roomId else { return nil }
        return state
    }

    var body: some View {
        if let state = Self.call(session, outside: roomId) {
            CallBar(state: state, people: [], ownId: session.userId, elsewhere: true)
        }
    }
}
