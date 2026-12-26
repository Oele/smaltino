import SwiftUI

// How a conversation looks, part by part, as on Android (ui/Room.kt) and the web
// (styles.css, `.messages`), which took their measures from Element X: a message on a ground of its own, its time in the ground's corner; the
// sender's picture over the corner of the first of a run, their name over it; a line of
// narration small and grey, with the picture of whom it is about; a day, and where the new
// begins, as a small grey word between two lines. Until 24 November 2026 iOS had bubbles of
// its own (the time under them, the picture at their foot, one's own in the theme's tint).

private struct AloneWithKey: EnvironmentKey {
    static let defaultValue: String? = nil
}

extension EnvironmentValues {
    /// The other one of a conversation of two, encrypted or not, with nobody else in it or invited
    /// (the core says so): their messages stand without their name and picture, as the user's own
    /// do (chosen on 26 December 2026; as on Android and the web). Nil in any other room.
    var aloneWith: String? {
        get { self[AloneWithKey.self] }
        set { self[AloneWithKey.self] = newValue }
    }
}

/// Who says a message of theirs, for a screen reader: where no name stands over it.
struct SaidBy: View {
    let name: String

    var body: some View {
        Color.clear
            .frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(name)
            .accessibilityIdentifier("said-by")
    }
}

/// The measures of a message in the conversation, in points: Android's, in dp.
enum MessageMeasure {
    /// The sender's picture beside the first message of a run.
    static let picture: CGFloat = 32
    /// Where the words of every message start: a little inside the right edge of the
    /// sender's picture.
    static let gutter: CGFloat = 29
    /// The same, or in a conversation of two (`aloneWith`) no more than the ground's own reach: no
    /// picture stands there, nor is room kept for one, and it starts as far from its edge as the
    /// user's own from theirs. Beside what a third one wrote there, who has left since, one does
    /// (`sender`).
    static func gutter(alone: String?, sender: String? = nil) -> CGFloat {
        guard let alone, sender == nil || sender == alone else { return gutter }
        return across + inset.trailing - inset.leading
    }
    /// How far a message's ground reaches past what it holds: on the left, above and below
    /// (a point more inside), and on the right, where the time is.
    static let across: CGFloat = 12
    static let down: CGFloat = 5
    /// The room over and under a message's words inside its ground, besides `down` (Android's
    /// `WORDS_DOWN`).
    static let wordsDown: CGFloat = 1
    static let end: CGFloat = 8
    /// The corners of a message's ground.
    static let corner: CGFloat = 12
    /// The most of the screen's width a message's ground takes, as Element X's.
    static let share: CGFloat = 0.78
    /// How much further in the name beside the picture starts than the words under it, and
    /// the room under it.
    static let nameClear: CGFloat = 7.5
    static let nameGap: CGFloat = 8
    /// How much lower the name beside the picture stands than the top of its place: where it
    /// stood on the message's ground, as measured (Android's `NAME_DROP`, the web's
    /// `--name-drop`).
    static let nameDrop: CGFloat = 1
    /// Above the first message of a run (Android's `RUN_GAP`, the web's `--run-gap`).
    static let runGap: CGFloat = 14
    /// The least room between the end of a message's last line and its time beside it.
    static let stampGap: CGFloat = 10
    /// The tallest a picture or a video in a message is shown.
    static let tallest: CGFloat = 360
    /// The row under a message that says who has read up to it, or whether it was sent:
    /// the same height whichever it says.
    static let receipt: CGFloat = 24
    /// How far the conversation keeps from the screen's edges, left and right: a message's
    /// share of the screen is worked out from the room it is given.
    static let inset: (leading: CGFloat, trailing: CGFloat) = (12, 16)
    /// Where the words of who is typing start, from the conversation's side, at its foot
    /// (Android's `TYPING_ACROSS`, the web's `--typing-inset`).
    static let typingAcross: CGFloat = 20
    /// The day's chip over the conversation: as high as Material's chips, its words in the
    /// middle (Android's `DAY_CHIP`).
    static let dayChip: CGFloat = 32

    /// The widest a message's ground may be, where a message is given `width` (the
    /// conversation's, within its edges).
    static func widest(in width: CGFloat) -> CGFloat {
        (width + inset.leading + inset.trailing) * share
    }
}

/// A message and the reactions to it: the message (with the sender's picture and name, if
/// they are shown, `start` in from its own start to its ground), no wider than a message's
/// ground may be; the reactions under it, lying a point over its ground's foot, from where
/// its words begin, on either side. As Android's column of the two.
struct MessageAndReactions: Layout {
    /// Whether it is the user's own, which stands on the right.
    let own: Bool
    /// Where the message's ground begins in it: past the sender's picture.
    let start: CGFloat
    /// Space already set aside for the way down in a thread. Count it towards the
    /// screen width when working out the message's share, then fit the space left.
    let reserved: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let (message, reactions) = measured(proposal, subviews)
        guard let reactions else { return message }
        return CGSize(width: max(message.width, start + MessageMeasure.across + reactions.width),
                      height: message.height + reactions.height - 1)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        // (Measured as for the room it was offered, which a share of the screen is worked out
        // from: not for the room it took.)
        let (message, reactions) = measured(proposal, subviews)
        let left = own ? bounds.maxX - message.width : bounds.minX
        subviews[0].place(at: CGPoint(x: left, y: bounds.minY), proposal: ProposedViewSize(message))
        guard let reactions else { return }
        // From where its words begin; one's own as far left as they fit, if they reach past it.
        let from = min(left + start + MessageMeasure.across, bounds.maxX - reactions.width)
        subviews[1].place(at: CGPoint(x: max(bounds.minX, from), y: bounds.minY + message.height - 1),
                          proposal: ProposedViewSize(reactions))
    }

    private func measured(_ proposal: ProposedViewSize, _ subviews: Subviews) -> (CGSize, CGSize?) {
        guard let first = subviews.first else { return (.zero, nil) }
        let room = proposal.width.map { min($0, start + MessageMeasure.widest(in: $0 + reserved)) }
        let message = first.sizeThatFits(ProposedViewSize(width: room, height: nil))
        let reactions = subviews.count > 1 ? subviews[1].sizeThatFits(ProposedViewSize(width: proposal.width.map { max($0 - start - MessageMeasure.across, 0) }, height: nil)) : nil
        return (message, reactions)
    }
}

/// What a message's content ends with, under which its time stands: under it, at its right;
/// or, with `beside`, at the right of its foot where there is room for it there (beside a
/// thread's summary), else under it.
struct StampedBelow: Layout {
    var beside = false

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let (content, stamp, alongside) = measured(proposal, subviews)
        return alongside
            ? CGSize(width: content.width + MessageMeasure.stampGap + stamp.width, height: max(content.height, stamp.height))
            : CGSize(width: max(content.width, stamp.width), height: content.height + stamp.height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (content, stamp, _) = measured(proposal, subviews)
        subviews[0].place(at: bounds.origin, proposal: ProposedViewSize(content))
        // (A point lower, into the ground's room under it, as Element X's.)
        subviews[1].place(at: CGPoint(x: bounds.maxX - stamp.width, y: bounds.maxY - stamp.height + 1),
                          proposal: ProposedViewSize(stamp))
    }

    private func measured(_ proposal: ProposedViewSize, _ subviews: Subviews) -> (CGSize, CGSize, Bool) {
        let stamp = subviews[1].sizeThatFits(.unspecified)
        let content = subviews[0].sizeThatFits(ProposedViewSize(width: proposal.width, height: nil))
        let alongside = beside && content.width + MessageMeasure.stampGap + stamp.width <= (proposal.width ?? .infinity) + 0.5
        return (content, stamp, alongside)
    }
}

/// Where the summary of the thread under a message stands on the message's ground
/// (MessageView): room is kept for it there, and the summary laid over that room from
/// outside the message, so that it is read out by itself and not as the message's words.
struct ThreadUnderPlace: PreferenceKey {
    static var defaultValue: Anchor<CGRect>? { nil }

    static func reduce(value: inout Anchor<CGRect>?, nextValue: () -> Anchor<CGRect>?) {
        value = value ?? nextValue()
    }
}

/// Where the quoted original can be opened from a reply.
struct ReplyQuotePlace: PreferenceKey {
    static var defaultValue: Anchor<CGRect>? { nil }

    static func reduce(value: inout Anchor<CGRect>?, nextValue: () -> Anchor<CGRect>?) {
        value = value ?? nextValue()
    }
}

/// Where the line that says where a forwarded message was first written stands on the
/// message's ground (MessageView), laid over from outside the message as the thread's
/// summary is (`ThreadUnderPlace`): a thing of its own to touch, and to hear.
struct ForwardedPlace: PreferenceKey {
    static var defaultValue: Anchor<CGRect>? { nil }

    static func reduce(value: inout Anchor<CGRect>?, nextValue: () -> Anchor<CGRect>?) {
        value = value ?? nextValue()
    }
}

/// A message's time, with "(edited)" before it and the shield where who sent it is in
/// doubt: small and grey in the ground's corner, or white on a picture that stands by itself.
struct MessageStamp: View {
    let message: Message
    var onPicture = false

    var body: some View {
        HStack(spacing: Space.xs) {
            // (The shield is a button of its own: what it means is asked of it.)
            ShieldMark(of: message.id, doubt: onPicture ? .white : InChat.onSurfaceVariant)
            SharedMark(of: message.id, colour: onPicture ? .white : InChat.onSurfaceVariant)
            PinMark(of: message)
            if message.edited { Text(t("(edited)")) }
            Text(clockTime(message.timestamp))
                // Read with the message: whether it is still on its way, or why it could not go.
                .accessibilityLabel(spoken)
        }
        .font(.labelSmall)
        .monospacedDigit()
        .foregroundStyle(onPicture ? Color.white : InChat.onSurfaceVariant)
        .lineLimit(1)
        .fixedSize()
    }

    /// The time as it is read out, with what the mark Element puts beside it says.
    private var spoken: String {
        var said = [clockTime(message.timestamp)]
        switch message.sendState {
        case .sending: said.append(t("Sending…"))
        case let .failed(_, _, why, _): said.append(unsentWords(why))
        default: break
        }
        return said.joined(separator: " ")
    }

    /// Room for it after the last line of the words it stands beside: as wide as it is, in
    /// words of no colour, which go to a line of their own where the last one is full. The
    /// time itself is laid over that room (as on the web: styles.css, `.tail`).
    static func room(for message: Message, shielded: Bool, shared: Bool = false, pinned: Bool = false) -> Text {
        let words = (message.edited ? t("(edited)") + " " : "") + clockTime(message.timestamp) + (shielded ? "\u{2003}\u{2003}" : "")
            + (shared ? "\u{2003}\u{2003}" : "") + (pinned ? "\u{2003}\u{2003}" : "")
        // (A space that does not break, then the room: some of the gap between the two.)
        return Text("\u{00A0}\u{2002}" + words).font(.labelSmall.monospacedDigit()).foregroundColor(.clear)
    }
}

/// Whether one's own message is on its way, or with the server: a ring, with a tick in it
/// once it is there, under the latest message the server has, where nobody has read it yet.
/// As on Android (MessageActions.kt, `Receipt`) and the web. With `words`, they stand before
/// it, and are what it is read as: "Sent" under one's own picture, which says nothing of
/// itself as words do (as on the web).
struct SentMark: View {
    let sent: Bool
    var words: String?

    var body: some View {
        if let words {
            HStack(spacing: Space.xs) {
                Text(words)
                    .font(.labelSmall)
                    .foregroundStyle(InChat.onSurfaceVariant)
                mark
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(words)
            .accessibilityIdentifier(sent ? "sent-mark" : "sending-mark")
        } else {
            mark
                .accessibilityElement()
                .accessibilityLabel(sent ? t("Sent") : t("Sending…"))
                .accessibilityIdentifier(sent ? "sent-mark" : "sending-mark")
        }
    }

    /// The ring, with its tick once it is sent.
    private var mark: some View {
        Canvas { context, size in
            // Drawn on a grid of 16, as Android's and the web's.
            let unit = min(size.width, size.height) / 16
            let style = StrokeStyle(lineWidth: 1.4 * unit, lineCap: .round, lineJoin: .round)
            let colour = GraphicsContext.Shading.color(InChat.onSurfaceVariant)
            context.stroke(Path(ellipseIn: CGRect(x: 1.75 * unit, y: 1.75 * unit, width: 12.5 * unit, height: 12.5 * unit)),
                           with: colour, style: style)
            if sent {
                var tick = Path()
                tick.move(to: CGPoint(x: 5.3 * unit, y: 8.3 * unit))
                tick.addLine(to: CGPoint(x: 7.2 * unit, y: 10.2 * unit))
                tick.addLine(to: CGPoint(x: 10.8 * unit, y: 6.2 * unit))
                context.stroke(tick, with: colour, style: style)
            }
        }
        .frame(width: 14, height: 14)
    }
}

/// A line of narration among the messages (who joined, what was changed): small and grey,
/// from where the messages' words begin, behind the small picture of who did it; a touch
/// shows whom it is about. As on Android and the web.
struct NarrationLine: View {
    let session: Session
    let message: Message
    let line: String
    @Environment(\.showPerson) private var showPerson
    @Environment(\.joinCall) private var joinCall
    @Environment(\.callBack) private var callBack
    @Environment(\.foundHere) private var found
    @Environment(\.aloneWith) private var aloneWith
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        // (At an accessibility size of text what can be done about a call stands under its word.)
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: Space.s)) : AnyLayout(HStackLayout(alignment: .center, spacing: Space.s))
        layout {
            HStack(alignment: .center, spacing: Space.xs) {
                Avatar(session: session, id: message.sender, name: message.who, mxc: message.senderAvatar, size: 14)
                words
                    .foregroundStyle(found ? Theme.onTertiaryContainer : InChat.onSurfaceVariant)
                    .multilineTextAlignment(.leading)
            }
            // (Gone to, it is marked as a message is.)
            .background(found ? Theme.tertiaryContainer : .clear, in: RoundedRectangle(cornerRadius: Radius.xs))
            .overlay(alignment: .topLeading) { if found { FoundSaid() } }
            .contentShape(Rectangle())
            .onTapGesture { showPerson(about) }
            .accessibilityElement(children: .combine)
            .accessibilityAction(named: t("About this person")) { showPerson(about) }
            if let offer {
                Button(offer.label, action: offer.act)
                    .buttonStyle(.borderless)
                    .font(.labelLarge)
                    .accessibilityIdentifier(offer.id)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.leading, MessageMeasure.gutter(alone: aloneWith))
        .padding(.vertical, Space.xs)
    }

    /// The line; the word of a call with its time after it, as a message has.
    private var words: Text {
        let said = Text(line).font(.bodySmall)
        guard case .call = message.body else { return said }
        return said + Text(verbatim: "\u{2002}" + clockTime(message.timestamp)).font(.labelSmall.monospacedDigit())
    }

    /// What can be done about the call this line is the word of, where it is offered: the way
    /// into it while it goes on, and to call back where nobody answered.
    private var offer: (label: String, id: String, act: () -> Void)? {
        guard case let .call(standing) = message.body else { return nil }
        return switch standing {
        case .ongoing: joinCall.map { (t("Join"), "call-item-join", $0) }
        case .missed: callBack.map { (t("Call back"), "call-item-back", $0) }
        case .unanswered: callBack.map { (t("Call again"), "call-item-back", $0) }
        case .started, .ended: nil
        }
    }

    /// Whom the line is about: who joined or left, which need not be who did it.
    private var about: String {
        switch message.body {
        case let .membership(userId, _, _, _, _, _), let .profileChange(userId, _, _): userId
        default: message.sender
        }
    }
}

private struct JoinCallKey: EnvironmentKey {
    static let defaultValue: (() -> Void)? = nil
}

private struct CallBackKey: EnvironmentKey {
    static let defaultValue: (() -> Void)? = nil
}

extension EnvironmentValues {
    /// The way into the room's call from the word of one that goes on (`NarrationLine`), as
    /// the bar over the conversation has it: a conversation sets it where it is offered.
    var joinCall: (() -> Void)? {
        get { self[JoinCallKey.self] }
        set { self[JoinCallKey.self] = newValue }
    }

    /// The first of the calls the room offers (in a conversation of two by voice), to call back
    /// from the word of one nobody answered (`NarrationLine`): none while one goes on.
    var callBack: (() -> Void)? {
        get { self[CallBackKey.self] }
        set { self[CallBackKey.self] = newValue }
    }
}

/// A day among the messages, and where the new ones begin: a small grey word between two
/// thin lines, as on Android and the web.
struct ConversationDivider: View {
    let words: String

    var body: some View {
        HStack(spacing: Space.s) {
            InChat.outlineVariant.frame(height: 1)
            Text(words).font(.bodySmall).foregroundStyle(InChat.onSurfaceVariant).fixedSize()
            InChat.outlineVariant.frame(height: 1)
        }
        .padding(.vertical, Space.s)
    }
}
