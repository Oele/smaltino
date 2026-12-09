import SwiftUI

// A banner (design step 7): a band of one tone over a list or a conversation, or in the box's
// place, that says something that holds for a while (until it changes or is dealt with),
// with at most two actions. Not for what was just done (the Toast), not for a field's error
// (ErrorText, States.swift), not for a call (the call bars). The same thing as Android's
// ui/Banner.kt and the web's Banner.tsx, drawn as iOS draws: over the room list a card
// (`Radius.m`, 16 in from the edges, as the list's notices were); over and under a
// conversation a flat band, as iOS's bars are (Messages has them so).
//
// It comes and goes as a bar does (`View.bar`, or `.transition(.bar(edge), taking:)`); a
// banner whose tone or words change does so in place: its ground and its words cross-fade
// (`short`), and its height follows (`medium`).

/// What a banner says, by how much it asks of the user. Its colours are the theme's roles, as
/// on Android and the web; black keeps the dark tones, the info tone on the black theme's own
/// raised surface.
enum BannerTone: Equatable {
    /// Something to know: catching up, someone in a call here, a choice waiting.
    case info
    /// Something the user should act on: offline, this device not verified, no recovery.
    case warning
    /// Something wrong now: the sync failed, an identity changed since it was verified.
    case error

    /// The ground: surface-container-high, primary-container (amber) or error-container.
    var ground: Color {
        switch self {
        case .info: Look.shared.black ? Palette.raisedHigh : Theme.surfaceContainerHigh
        case .warning: Theme.primaryContainer
        case .error: Theme.errorContainer
        }
    }

    /// The words on it.
    var ink: Color {
        switch self {
        case .info: Theme.onSurface
        case .warning: Theme.onPrimaryContainer
        case .error: Theme.onErrorContainer
        }
    }

    /// Its drawing (or spinner).
    var drawing: Color {
        self == .info ? Theme.onSurfaceVariant : ink
    }

    /// Its actions, as text buttons.
    var action: Color {
        self == .info ? Theme.primary : ink
    }
}

/// Where a banner stands.
enum BannerPlacement {
    /// Over the room list: a card, 16 in from the edges.
    case card
    /// Under the bar over a conversation: a flat band, the screen's width.
    case top
    /// In the box's place (older messages, a room replaced, messages chosen): a flat band
    /// whose main action is filled, as the conversation's own; its ground reaches down to
    /// the screen's foot.
    case foot
}

/// One of a banner's actions: its words, what the tests know it by, what it does, and
/// whether it is the main one (last, at the end; filled in the box's place).
struct BannerAction {
    let title: String
    var id: String?
    var main = false
    var enabled = true
    let act: () -> Void
}

/// A banner: `text` (at most two lines, the whole of it said to VoiceOver), under an optional
/// `title`; a drawing at its start (`symbol`, an SF Symbol, or a small spinner while `busy`,
/// when its actions wait); "Not now" (`dismiss`) and up to two `actions`, the way out first
/// and the main one last, at the end. `problem`: what went wrong with the last action, under
/// the words (ErrorText's block).
///
/// The words and the actions share a line where the words fit on one line beside them, 56
/// high; else the actions take a line of their own under the words, at the end. To VoiceOver
/// the drawing and the words are one element (`wordsId`), the actions apart, all in one
/// container (`id`); heard as it comes and as its words change, politely: a lost connection
/// is no reason to interrupt.
struct Banner: View {
    let tone: BannerTone
    let text: String
    var title: String?
    var symbol: String?
    var busy = false
    var problem: String?
    var placement: BannerPlacement = .top
    /// What the tests know the whole of it by, and its words.
    var id: String?
    var wordsId: String?
    var dismiss: BannerAction?
    var actions: [BannerAction] = []

    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        BannerLayout {
            drawingAndWords
            if hasActions { buttons }
        }
        .padding(.horizontal, Space.l)
        .foregroundStyle(tone.ink)
        .background { ground.ignoresSafeArea(.container, edges: placement == .foot ? .bottom : []) }
        .motion(Motion.standard(Motion.short), value: tone)
        .motion(Motion.standard(), value: text)
        .accessibilityElement(children: .contain)
        .identified(id)
        .onAppear { announce() }
        .onChange(of: said) { announce() }
    }

    private var hasActions: Bool { dismiss != nil || !actions.isEmpty }

    /// All of what it says, as VoiceOver hears it.
    private var said: String { [title, text, problem].compactMap { $0 }.joined(separator: " ") }

    @ViewBuilder private var ground: some View {
        switch placement {
        case .card: RoundedRectangle(cornerRadius: Radius.m).fill(tone.ground)
        case .top, .foot: Rectangle().fill(tone.ground)
        }
    }

    /// The drawing at its start, or the spinner while busy, in a square of 24.
    @ViewBuilder private var leading: some View {
        if busy {
            ProgressView()
                .controlSize(.small)
                .tint(tone.drawing)
                .frame(width: Self.drawn, height: Self.drawn)
                .accessibilityHidden(true)
        } else if let symbol {
            // (A drawing, not words: kept outside the type roles, four fifths of its frame.)
            Image(systemName: symbol)
                .font(.system(size: Self.drawn * 0.8))
                .foregroundStyle(tone.drawing)
                .frame(width: Self.drawn, height: Self.drawn)
                .accessibilityHidden(true)
        }
    }

    /// How large its drawing is.
    private static let drawn: CGFloat = 24

    /// The drawing and the words, 16 apart: one element to VoiceOver, which hears all of what
    /// it says (also what was cut short).
    private var drawingAndWords: some View {
        // (The drawing beside the words' middle; beside the title, where there is one.)
        HStack(alignment: title == nil ? .center : .top, spacing: Space.l) {
            leading
            words
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(said)
        .identified(wordsId)
    }

    private var words: some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            if let title {
                Text(title).font(.titleSmall)
            }
            Text(text)
                .font(.bodyMedium)
                .lines(2)
                // (Known to the accessibility audit, which passes over its being cut short at the
                // usual sizes: ios/SmaltinoUITests/Audit.swift.)
                .accessibilityIdentifier("banner-words")
                .truncationMode(.tail)
                .id(text)
                .transition(.opacity)
            if let problem {
                ErrorText(problem, kind: .block)
                    .padding(.top, Space.xs)
            }
        }
    }

    /// "Not now" first, the main action last, at the end. Their words on one line; at the
    /// accessibility sizes they wrap where they are wider than the banner (LargeText.swift).
    private var buttons: some View {
        HStack(spacing: Space.l) {
            if let dismiss { button(dismiss, main: false) }
            ForEach(Array(actions.sorted { !$0.main && $1.main }.enumerated()), id: \.offset) { _, action in
                button(action, main: action.main)
            }
        }
        .fixedSize(horizontal: !typeSize.isAccessibilitySize, vertical: true)
    }

    @ViewBuilder private func button(_ action: BannerAction, main: Bool) -> some View {
        if main && placement == .foot {
            // (Its words on-primary: the banner's ink would reach into them otherwise.)
            Button(action: action.act) { Text(action.title).foregroundStyle(Theme.onPrimary) }
                .buttonStyle(.borderedProminent)
                .disabled(!action.enabled || busy)
                .identified(action.id)
        } else {
            let enabled = action.enabled && !busy
            Button(action: action.act) {
                // (In the tone's ink, faded while it cannot be touched, as Material has it.)
                Text(action.title).font(.labelLarge)
                    .foregroundStyle(tone.action.opacity(enabled ? 1 : 0.38))
                    .touchArea()
            }
            .buttonStyle(.borderless)
            .disabled(!enabled)
            .identified(action.id)
        }
    }

    /// Says what it says to VoiceOver, as it comes and as it changes, after what is being
    /// said (politely).
    private func announce() {
        guard UIAccessibility.isVoiceOverRunning else { return }
        var words = AttributedString(said)
        words.accessibilitySpeechAnnouncementPriority = .low
        AccessibilityNotification.Announcement(words).post()
    }
}

/// A banner's parts in place: its drawing and words, and its actions (where it has any) at
/// the end. The actions stand on the words' line where the words fit on one line beside
/// them, the line 56 high (a text button is drawn 40 high on Android, with 8 above and
/// under); else on a line of their own under the words, 40 high, 4 under them and 4 above
/// the foot. Words alone have 8 above and under them. As Android's `BannerLayout`.
private struct BannerLayout: Layout {
    /// Above and under what is seen.
    private let edge = Space.s
    /// Between the words and the actions beside them.
    private let gap = Space.s
    /// The line the actions take.
    private let actionLine: CGFloat = 40
    /// Above and under the actions' own line, when they are under the words.
    private let reach = Space.xs

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        arrange(proposal.width, subviews).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (subview, frame) in zip(subviews, arrange(bounds.width, subviews).frames) {
            subview.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY), proposal: ProposedViewSize(frame.size))
        }
    }

    private func arrange(_ width: CGFloat?, _ subviews: Subviews) -> (size: CGSize, frames: [CGRect]) {
        guard let words = subviews.first else { return (.zero, []) }
        let ideal = words.sizeThatFits(.unspecified)
        guard subviews.count > 1 else {
            let across = width ?? ideal.width
            let high = words.sizeThatFits(ProposedViewSize(width: across, height: nil)).height
            return (CGSize(width: across, height: high + 2 * edge), [CGRect(x: 0, y: edge, width: across, height: high)])
        }
        let actions = subviews[1].sizeThatFits(.unspecified)
        let across = width ?? ideal.width + gap + actions.width
        if ideal.width + gap + actions.width <= across {
            // Beside the words, on one line.
            let high = max(ideal.height, actions.height, actionLine) + 2 * edge
            return (CGSize(width: across, height: high), [
                CGRect(x: 0, y: (high - ideal.height) / 2, width: across - gap - actions.width, height: ideal.height),
                CGRect(x: across - actions.width, y: (high - actions.height) / 2, width: actions.width, height: actions.height),
            ])
        }
        // Under the words, at the end; no wider than the banner (their words wrap then, at the
        // accessibility sizes), as on Android.
        let wordsHigh = words.sizeThatFits(ProposedViewSize(width: across, height: nil)).height
        let fitted = actions.width > across ? subviews[1].sizeThatFits(ProposedViewSize(width: across, height: nil)) : actions
        let line = max(fitted.height, actionLine)
        return (CGSize(width: across, height: edge + wordsHigh + reach + line + reach), [
            CGRect(x: 0, y: edge, width: across, height: wordsHigh),
            CGRect(x: across - fitted.width, y: edge + wordsHigh + reach + (line - fitted.height) / 2,
                   width: fitted.width, height: fitted.height),
        ])
    }
}

extension View {
    /// Known to the tests as `id`, where it has one.
    @ViewBuilder func identified(_ id: String?) -> some View {
        if let id { accessibilityIdentifier(id) } else { self }
    }

    /// A banner over the room list: a row of the list, 16 in from its edges and 4 from what
    /// is above and under it, on the list's own ground.
    func bannerRow() -> some View {
        listRowInsets(EdgeInsets(top: Space.xs, leading: Space.l, bottom: Space.xs, trailing: Space.l))
            .listRowSeparator(.hidden)
            .listRowBackground(Color.clear)
    }
}
