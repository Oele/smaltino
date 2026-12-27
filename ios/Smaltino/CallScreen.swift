import LiveKit
import SwiftUI

// A call with the whole screen, as a phone shows one: the others large (their screens on
// top, with twice the room of a camera; their camera, or who they are while they show
// nothing), one's own camera small in a corner, and the call's bar below with all its buttons. Opened when a call is started or answered; the way back
// leads to the conversation, where the call goes on in its bar, which leads here again. As
// Android's `CallScreen` (ui/Calls.kt).

/// The colours of a call's own screen: dark, as a call is shown on a phone.
private let callGround = Color(red: 0x16 / 255, green: 0x12 / 255, blue: 0x0E / 255)
private let callInk = Color(red: 0xF1 / 255, green: 0xE8 / 255, blue: 0xDE / 255)

struct CallScreen: View {
    let session: Session
    let state: CallState
    /// Whether somebody was asked to verify again from here, and the comparing is followed.
    @State private var verifying = false

    /// The room as the list knows it, for its picture and its people.
    private var room: RoomSummary? { session.rooms.first { $0.id == state.roomId } }
    private var people: [Person] { room?.inCall ?? [] }
    /// Theirs, screens first, as on Android.
    private var theirs: [CallPicture] {
        let all = state.pictures.filter { $0.of != CallPicture.own }
        return all.filter(\.screen) + all.filter { !$0.screen }
    }
    private var ours: CallPicture? { state.pictures.first { $0.of == CallPicture.own } }
    private var others: [CallMember] { state.members.filter { !$0.own && $0.userId != session.userId } }
    /// Who cannot be heard or seen, and why (on an SFU this device may not use), in the core's
    /// words: in the order they are in the call, a person's devices once.
    private var unreachable: [String] {
        guard !state.over else { return [] }
        var said: [String] = []
        for member in state.members {
            if let why = state.unreachable[member.memberId], !said.contains(why) { said.append(why) }
        }
        return said
    }

    var body: some View {
        VStack(spacing: 0) {
            ZStack(alignment: .bottomTrailing) {
                if theirs.isEmpty {
                    VStack(spacing: Space.m) {
                        Avatar(session: session, id: room?.pictureId ?? state.roomId, name: state.roomName, mxc: room?.avatarUrl, size: 128)
                        Text(state.roomName)
                            .font(.headlineSmall)
                            .foregroundStyle(callInk)
                            .accessibilityAddTraits(.isHeader)
                            .accessibilityIdentifier("call-name")
                        // Nobody else in it: they are being called, while nobody has been
                        // here yet; once someone was, who left last, until the call ends.
                        if !state.over && others.isEmpty {
                            if let left = state.left {
                                Text(callLeft(left))
                                    .foregroundStyle(callInk.opacity(0.8))
                                    .accessibilityIdentifier("call-left")
                            } else {
                                Text((room?.memberCount ?? 0) <= 2 ? t("Calling {name}…", ["name": state.roomName]) : t("Waiting for the others…"))
                                    .foregroundStyle(callInk.opacity(0.8))
                                    .accessibilityIdentifier("call-calling")
                            }
                        }
                        // Or the other is waited for, who may be back any moment.
                        if !state.over, let waiting = callOnlyWaiting(state, others) {
                            Text(waiting)
                                .multilineTextAlignment(.center)
                                .foregroundStyle(callInk.opacity(0.8))
                                .accessibilityIdentifier("call-waiting")
                        }
                    }
                    .padding(Space.l)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    CallPictureShares(axis: .vertical) {
                        ForEach(theirs) { picture in
                            CallPictureView(picture: picture, name: name(of: picture.of))
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                                .layoutValue(key: CallPictureShare.self, value: picture.screen ? 2 : 1)
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("call-stage")
                }
                if let ours {
                    CallPictureView(picture: ours, name: t("You"))
                        .frame(maxWidth: 120, maxHeight: 180)
                        .id(ours.id)
                }
            }
            // Over the top of the call, as on Android and the web. They scroll where there is no
            // room for all of them, with large text or on a device on its side: those further
            // down lay under the call's bar, where nobody saw them. (Nothing under them on the
            // screen is touched.)
            .overlay {
                ScrollView {
                    VStack(spacing: Space.m) {
                        if !unreachable.isEmpty {
                            VStack(spacing: Space.xs) {
                                ForEach(unreachable, id: \.self) { why in
                                    Text(why)
                                        .font(.bodyMedium)
                                        .multilineTextAlignment(.center)
                                        .foregroundStyle(Theme.onErrorContainer)
                                        .padding(.horizontal, Space.m)
                                        .padding(.vertical, Space.xs)
                                        .background(Theme.errorContainer, in: RoundedRectangle(cornerRadius: Radius.l))
                                }
                            }
                            .frame(maxWidth: .infinity)
                            .accessibilityElement(children: .combine)
                            .accessibilityIdentifier("call-unreachable")
                        }
                        if !state.over, let first = state.unheard.first {
                            CallUnheard(session: session, unheard: state.unheard, verifying: $verifying)
                                .id(first.userId)
                        }
                        CallGestures(state: state, name: name)
                    }
                    .frame(maxWidth: .infinity)
                }
                .scrollBounceBehavior(.basedOnSize)
            }
            .padding(Space.m)
            CallBar(state: state, people: people, ownId: session.userId, onBack: back)
        }
        .background(callGround.ignoresSafeArea())
        // The status bar's own words and signs light, on the dark of this screen.
        .environment(\.colorScheme, .dark)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("call-screen")
        // (Over the call, which goes on.)
        .comparing(session, $verifying)
    }

    /// Back to the conversation the call is in, where its bar leads here again.
    private func back() {
        Calls.shared.screen = false
        Push.shared.opened = state.roomId
    }

    private func name(of member: String) -> String {
        guard let member = state.members.first(where: { $0.memberId == member }) else { return t("Someone") }
        return callMemberName(state, people, member.userId)
    }
}

/// That whoever is `unheard` hears and sees nothing of us, for as long as it is so; with the two
/// ways to settle it that the notice in the conversation has (`IdentityBar`), for the one who is
/// named: the next is named then. Once it is settled they hear and see us at once. As Android's
/// (ui/Calls.kt) and the web's (CallBar.tsx).
private struct CallUnheard: View {
    let session: Session
    let unheard: [Person]
    @Binding var verifying: Bool
    @State private var settling = Settling()
    @Environment(\.dynamicTypeSize) private var typeSize

    private var words: String { callUnheard(unheard) }

    var body: some View {
        VStack(spacing: 0) {
            Text(words)
                .font(.bodyMedium)
                .multilineTextAlignment(.center)
                .accessibilityIdentifier("call-unheard-words")
            if let problem = settling.problem {
                Text(problem)
                    .font(.bodyMedium)
                    .multilineTextAlignment(.center)
                    .padding(.top, Space.xs)
                    .accessibilityIdentifier("call-unheard-problem")
            }
            // (Side by side; under each other, over as many lines as they take, in the largest text.)
            if typeSize.isAccessibilitySize {
                VStack(spacing: 0) { ways }
            } else {
                Flow(spacing: Space.s) { ways }
            }
        }
        .foregroundStyle(Theme.onErrorContainer)
        .padding(.horizontal, Space.m)
        .padding(.top, Space.xs)
        .background(Theme.errorContainer, in: RoundedRectangle(cornerRadius: Radius.l))
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("call-unheard")
        // Told to who cannot see it, as it comes and when it is said of somebody else.
        .onChange(of: words, initial: true) { tell(words) }
        .onChange(of: settling.problem) { _, now in
            if let now { tell(now) }
        }
    }

    @ViewBuilder private var ways: some View {
        way(t("Withdraw verification"), id: "call-identity-settle") { client, who in
            try await client.withdrawVerification(userId: who)
        }
        way(t("Verify again"), id: "call-identity-verify") { client, who in
            try await client.requestVerificationOfPerson(userId: who)
            verifying = true
        }
    }

    private func way(_ words: String, id: String, _ how: @escaping @MainActor (Client, String) async throws -> Void) -> some View {
        Button {
            guard let who = unheard.first?.userId else { return }
            settling.by { try await how(session.client, who) }
        } label: {
            Text(words)
                .font(.labelLarge)
                .opacity(settling.busy ? 0.38 : 1)
                .padding(Space.s)
                .touchArea()
        }
        .buttonStyle(.borderless)
        .disabled(settling.busy)
        .accessibilityIdentifier(id)
    }

    private func tell(_ words: String) {
        guard UIAccessibility.isVoiceOverRunning else { return }
        var said = AttributedString(words)
        said.accessibilitySpeechAnnouncementPriority = .low
        AccessibilityNotification.Announcement(said).post()
    }
}

/// One picture of a call, with whose it is. Within the room it is given, it has the shape of
/// what is filmed, upright or lying, as the frames say once they come.
struct CallPictureView: View {
    let picture: CallPicture
    let name: String
    var caption = true

    var body: some View {
        CallPictureShaped(track: picture.track) {
            ZStack(alignment: .bottomLeading) {
                SwiftUIVideoView(picture.track, layoutMode: .fill)
                if caption {
                    Text(name)
                        .font(.labelMedium)
                        // (On one line, cut short where the picture is narrow: an upright
                        // screen beside the conversation.)
                        .lineLimit(1)
                        .foregroundStyle(.white)
                        .padding(.horizontal, Space.s)
                        .padding(.vertical, Space.xxs)
                        .background(.black.opacity(0.6), in: Capsule())
                        .padding(Space.s)
                        .accessibilityHidden(true)
                }
            }
        }
        .background(.black)
        .clipShape(RoundedRectangle(cornerRadius: Radius.m))
        .accessibilityElement()
        .accessibilityLabel(picture.screen ? t("Screen of {name}", ["name": name]) : t("Camera of {name}", ["name": name]))
        .accessibilityIdentifier("call-picture")
    }
}

/// How much of the room a picture of a call gets beside the others: a screen twice a
/// camera's, as on Android.
struct CallPictureShare: LayoutValueKey {
    static let defaultValue: CGFloat = 1
}

/// Pictures of a call side by side (`axis` horizontal) or one over the other, each with its
/// share of the length (`CallPictureShare`) and all of the breadth, standing in the middle of
/// what it is given.
struct CallPictureShares: Layout {
    let axis: Axis
    var spacing: CGFloat = 8

    /// What each is offered.
    private func offers(_ proposal: ProposedViewSize, _ subviews: Subviews) -> [ProposedViewSize] {
        let shares = subviews.map { $0[CallPictureShare.self] }
        let whole = max(shares.reduce(0, +), 1)
        let gaps = spacing * CGFloat(max(subviews.count - 1, 0))
        let length = axis == .horizontal ? proposal.width : proposal.height
        return shares.map { share in
            let part = length.map { max(0, $0 - gaps) * share / whole }
            return axis == .horizontal ? ProposedViewSize(width: part, height: proposal.height)
                : ProposedViewSize(width: proposal.width, height: part)
        }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let sizes = zip(subviews, offers(proposal, subviews)).map { $0.sizeThatFits($1) }
        let gaps = spacing * CGFloat(max(subviews.count - 1, 0))
        return axis == .horizontal
            ? CGSize(width: proposal.width ?? sizes.map(\.width).reduce(gaps, +), height: sizes.map(\.height).max() ?? 0)
            : CGSize(width: sizes.map(\.width).max() ?? 0, height: proposal.height ?? sizes.map(\.height).reduce(gaps, +))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var at = axis == .horizontal ? bounds.minX : bounds.minY
        for (subview, offer) in zip(subviews, offers(ProposedViewSize(bounds.size), subviews)) {
            let length = (axis == .horizontal ? offer.width : offer.height) ?? 0
            let middle = axis == .horizontal ? CGPoint(x: at + length / 2, y: bounds.midY) : CGPoint(x: bounds.midX, y: at + length / 2)
            subview.place(at: middle, anchor: .center, proposal: offer)
            at += length + spacing
        }
    }
}

/// What is inside, in the shape of what a track films once its frames have said it; until
/// then, as large as it is let be.
private struct CallPictureShaped<Content: View>: View {
    @StateObject private var seen: TrackDelegateObserver
    private let content: Content

    init(track: VideoTrack, @ViewBuilder content: () -> Content) {
        _seen = StateObject(wrappedValue: TrackDelegateObserver(track: track))
        self.content = content()
    }

    var body: some View {
        if let size = seen.dimensions, size.width > 0, size.height > 0 {
            content.aspectRatio(CGFloat(size.width) / CGFloat(size.height), contentMode: .fit)
        } else {
            content
        }
    }
}

/// What there is to see in the call while it is in its bar over the conversation: cameras
/// and screens side by side, a screen with twice the width of a camera, as on Android.
/// Nothing when nobody shows anything.
struct CallStage: View {
    let state: CallState
    let people: [Person]

    var body: some View {
        if !state.over && !state.pictures.isEmpty {
            CallPictureShares(axis: .horizontal) {
                ForEach(state.pictures) { picture in
                    CallPictureView(picture: picture, name: name(of: picture.of))
                        .frame(maxWidth: .infinity, maxHeight: 220)
                        .layoutValue(key: CallPictureShare.self, value: picture.screen ? 2 : 1)
                }
            }
            .padding(Space.s)
            .background(.bar)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("call-stage")
        }
    }

    private func name(of member: String) -> String {
        if member == CallPicture.own { return t("You") }
        guard let member = state.members.first(where: { $0.memberId == member }) else { return t("Someone") }
        return callMemberName(state, people, member.userId)
    }
}
