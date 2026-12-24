import SwiftUI

// The measures the app is drawn with, by the same names as the web's and Android's
// (ui/Tokens.kt): spacing, corner radii, motion and elevation. Colours are the theme's
// (Theme.swift, made by scripts/make-theme.sh) and Palette's. The conversation keeps its own
// measures besides these (MessageMeasure, MessageLook.swift), shared with the other two.

/// Distances between things and around them, in points.
enum Space {
    /// Between a line and its underline; hairline offsets.
    static let xxs: CGFloat = 2
    /// Between two lines of one row; an icon and its label in a chip.
    static let xs: CGFloat = 4
    /// Between controls; inside a chip or a small card.
    static let s: CGFloat = 8
    /// Between a picture and its words in a compact row; inside a card.
    static let m: CGFloat = 12
    /// A page's gutter; between a row's picture and its words; around a list.
    static let l: CGFloat = 16
    /// Inside a dialog or a sheet; between sections.
    static let xl: CGFloat = 24
    /// Between groups on a page that scrolls.
    static let xxl: CGFloat = 32
    /// Around an empty page's words; space at the scale of a page.
    static let xxxl: CGFloat = 48
}

/// The corners of things, in points. An inner corner is the outer one less the inset.
enum Radius {
    /// Fields, code, a link's picture.
    static let xs: CGFloat = 4
    /// Cards in a message, thumbnails, chips, a poll's answers.
    static let s: CGFloat = 8
    /// A message's ground, cards, banners laid out as cards.
    static let m: CGFloat = 12
    /// A row's highlight, settings cards.
    static let l: CGFloat = 16
    /// Dialogs, the box to write in, the tops of sheets.
    static let xl: CGFloat = 28
    /// Fully round: pills, pictures of people, badges, buttons.
    static let full = Capsule()
}

/// How long things take to move, in seconds, and how they move.
enum Motion {
    /// A change of state: selected, pressed, an icon swapped, a chip.
    static let short: TimeInterval = 0.15
    /// Something that comes or goes within a screen: a message, a reaction, a bar, a toast.
    static let medium: TimeInterval = 0.3
    /// A change of screen.
    static let long: TimeInterval = 0.4

    /// What grows in grows from this much of its size, and what shrinks away shrinks to it.
    static let grownFrom: CGFloat = 0.8

    /// A move within the screen.
    static func standard(_ duration: TimeInterval = medium) -> Animation {
        .timingCurve(0.2, 0, 0, 1, duration: duration)
    }

    /// What comes in.
    static func enter(_ duration: TimeInterval = medium) -> Animation {
        .timingCurve(0.05, 0.7, 0.1, 1, duration: duration)
    }

    /// What goes.
    static func exit(_ duration: TimeInterval = short) -> Animation {
        .timingCurve(0.3, 0, 0.8, 0.15, duration: duration)
    }
}

/// How far something floats over what it lies on, by its shadow.
struct Elevation {
    let colour: Color
    let radius: CGFloat
    let y: CGFloat

    /// Floats over the content: the ways to jump, the day's chip, a toast.
    static let raised = Elevation(colour: .black.opacity(0.15), radius: 3, y: 1)
    /// Over everything: menus, dialogs, a ringing call's card. (SwiftUI's own shadow colour.)
    static let overlay = Elevation(colour: Color(.sRGBLinear, white: 0, opacity: 0.33), radius: 6, y: 2)
}

extension View {
    /// Lifted to `level` over what it lies on.
    func elevation(_ level: Elevation) -> some View {
        shadow(color: level.colour, radius: level.radius, y: level.y)
    }

    /// What changes with `value` moves as `animation` says; at once where the system is
    /// asked for less motion.
    func motion<Value: Equatable>(_ animation: Animation, value: Value) -> some View {
        modifier(MotionUnlessReduced(animation: animation, value: value))
    }
}

private struct MotionUnlessReduced<Value: Equatable>: ViewModifier {
    let animation: Animation
    let value: Value
    @Environment(\.accessibilityReduceMotion) private var reduced

    func body(content: Content) -> some View {
        content.animation(reduced ? nil : animation, value: value)
    }
}

// Which transition where (the design inventory's 6.1, as on Android and the web).

extension AnyTransition {
    /// A bar or a banner: in from `edge` as it fades in, and back the same way.
    static func bar(_ edge: Edge) -> AnyTransition { .move(edge: edge).combined(with: .opacity) }

    /// Something small, as a reaction's chip: up from four fifths of its size as it fades
    /// in, and back down as it fades out.
    static var grow: AnyTransition { .scale(scale: Motion.grownFrom).combined(with: .opacity) }
}

extension View {
    /// Comes and goes as `transition` says, whatever moves what is around it: in as
    /// `Motion.enter(duration)` says, out as `Motion.exit()` does; at once where the system
    /// is asked for less motion.
    func transition(_ transition: AnyTransition, taking duration: TimeInterval) -> some View {
        modifier(TransitionUnlessReduced(transition: transition, duration: duration))
    }

    /// `bar` over the top (or under the foot) of this view while there is `what` to show in
    /// it, as `safeAreaInset` puts it, with `spacing` between the two: it comes in from that
    /// edge as it fades in, and goes back out the same way (`medium`). While there is
    /// nothing, the inset holds nothing either, and takes no spacing from this view (an empty
    /// stack would: the conversation sat lower for it). What it shows is what `what` was as
    /// it went, while it goes. (`what` is asked for apart from this view, so that what it
    /// reads redraws the bar alone.)
    func bar<What, Bar: View>(_ edge: VerticalEdge, _ what: @autoclosure @escaping () -> What?, spacing: CGFloat? = nil,
                              @ViewBuilder _ bar: @escaping (What) -> Bar) -> some View {
        modifier(BarInset(edge: edge, what: what, spacing: spacing, bar: bar))
    }

    /// Rows that come into this list, leave it or change places in it move there as
    /// `Motion.standard()` says, as `rows` change; not as the list first fills, which
    /// shows it at once. `rows` names what the list shows, in order: its rows' IDs.
    func listMotion<Rows: Equatable & Collection>(_ rows: Rows) -> some View {
        modifier(ListMotion(rows: rows))
    }
}

private struct BarInset<What, Bar: View>: ViewModifier {
    let edge: VerticalEdge
    let what: () -> What?
    let spacing: CGFloat?
    let bar: (What) -> Bar

    func body(content: Content) -> some View {
        let what = what()
        content.safeAreaInset(edge: edge, spacing: what == nil ? 0 : spacing) {
            BarOf(edge, what, bar: bar)
        }
    }
}

/// `bar` while there is `what` to show in it: it comes in from `edge` as it fades in, and
/// goes back out the same way (`medium`); while there is nothing, it has no height. What
/// `View.bar` puts in its inset, for a bar that stands elsewhere: in an inset or an overlay
/// of a view whose state decides it (who ask to join, a place shared, an identity changed).
struct BarOf<What, Bar: View>: View {
    let edge: VerticalEdge
    let what: What?
    let bar: (What) -> Bar

    init(_ edge: VerticalEdge, _ what: What?, @ViewBuilder bar: @escaping (What) -> Bar) {
        self.edge = edge
        self.what = what
        self.bar = bar
    }

    var body: some View {
        VStack(spacing: 0) {
            if let what { bar(what).transition(.bar(edge == .top ? .top : .bottom)) }
        }
        .motion(Motion.standard(), value: what == nil)
    }
}

private struct TransitionUnlessReduced: ViewModifier {
    let transition: AnyTransition
    let duration: TimeInterval
    @Environment(\.accessibilityReduceMotion) private var reduced

    func body(content: Content) -> some View {
        content.transition(reduced ? .identity : .asymmetric(insertion: transition.animation(Motion.enter(duration)),
                                                             removal: transition.animation(Motion.exit())))
    }
}

private struct ListMotion<Rows: Equatable & Collection>: ViewModifier {
    let rows: Rows
    /// Whether the list has shown rows: what it shows after that moves.
    @State private var filled = false
    @Environment(\.accessibilityReduceMotion) private var reduced

    func body(content: Content) -> some View {
        content
            .animation(filled && !reduced ? Motion.standard() : nil, value: rows)
            .onChange(of: rows.isEmpty, initial: true) { _, empty in if !empty { filled = true } }
    }
}

// Touch (the design inventory's 6.1: "Pressed", "Touch" and "Haptics"), as on Android
// (Tokens.kt, Touch.kt) and the web: what is pressed shows it, what is small is touched over
// more than its drawing, and a few things are felt.

/// The least that something to touch takes each way, in points: iOS's own measure (48 on
/// Android and the web).
enum Touch {
    static let least: CGFloat = 44
}

/// Where something drawn smaller than `Touch.least` is touched: a rectangle that size about
/// it, which moves nothing (`touchArea`). It grows as much on either side, but no further
/// above than `rising` where what lies just above is to be touched too (a message's words
/// over a reaction's chip): what it cannot take above, it takes below. Where it reaches over
/// something drawn after it (further down a stack), that keeps its own touches.
struct TouchArea: Shape {
    var rising: CGFloat = .infinity

    func path(in rect: CGRect) -> Path {
        let across = max(0, Touch.least - rect.width) / 2
        let high = max(0, Touch.least - rect.height)
        let up = min(high / 2, max(rising, 0))
        return Path(CGRect(x: rect.minX - across, y: rect.minY - up, width: rect.width + 2 * across, height: rect.height + high))
    }
}

extension View {
    /// Touched over at least `Touch.least` each way about it, however small it is drawn,
    /// without moving it (`TouchArea`). For a button, on its label. Only the touch grows:
    /// to VoiceOver (and to a test reading its frame) it is where it is drawn, as a
    /// content shape of every kind would have lifted a reaction's chip 5 points onto the
    /// message above it.
    func touchArea(rising: CGFloat = .infinity) -> some View {
        contentShape(.interaction, TouchArea(rising: rising))
            .contentShape(.accessibility, Rectangle())
    }
}

/// A row that scrolls sideways, of things to touch drawn lower than `Touch.least` (chips,
/// tabs, the marks of the formatting bar): it has room in it for their touch above and under
/// them (`touchArea`), which a scrolling row would otherwise cut off at its edge, and gives
/// that room back to what is around it, so that nothing moves for it. Where it reaches over
/// what is around it, it lies over that.
struct SidewaysRow<Content: View>: View {
    @ViewBuilder let content: Content
    /// How high what it holds is drawn.
    @State private var drawn = Touch.least

    var body: some View {
        let over = max(0, Touch.least - drawn) / 2
        ScrollView(.horizontal, showsIndicators: false) {
            content
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { drawn = $0 }
                .padding(.vertical, over)
        }
        .padding(.vertical, -over)
        .zIndex(1)
    }
}

/// How a button of the app's own shows that it is pressed, in place of `.plain`, which shows
/// a row in a list nothing: `.pressed`, faded, for a button drawn as it likes (a cross, a
/// chip, a tile, a round button); `.lit(shape)`, its ground lit in its shape, for a row
/// outside a list (a bar, a suggestion, a thread's summary); and for a list's row,
/// `pressedRow()`, which lights the whole row as iOS lights a row of its own. At once as it
/// is pressed, and back at `short` as it is let go.
/// A scroll that begins on such a button ends its press (`scrollEndsPress`).
struct Pressing: PrimitiveButtonStyle {
    fileprivate enum Kind {
        case faded
        case lit(AnyShape)
        case row(Binding<Bool>)
    }

    fileprivate let kind: Kind

    /// How much of a faded button shows while it is pressed.
    static let faded: Double = 0.4
    /// The ground of what is lit while it is pressed: iOS's own for a row it lights.
    static let ground = Color(.systemGray4)

    func makeBody(configuration: Configuration) -> some View {
        Button(configuration)
            .buttonStyle(Drawn(kind: kind))
            .scrollEndsPress()
    }

    /// The button as it is drawn, pressed and not.
    private struct Drawn: ButtonStyle {
        let kind: Kind

        @ViewBuilder func makeBody(configuration: Configuration) -> some View {
            let pressed = configuration.isPressed
            switch kind {
            case .faded:
                configuration.label.pressedLook(pressed)
            case let .lit(shape):
                configuration.label.background {
                    // (Only the ground comes and goes so: not what changes in the label as the
                    // button is let go and does what it does.)
                    shape.fill(Pressing.ground)
                        .animation(pressed ? nil : Motion.standard(Motion.short)) { $0.opacity(pressed ? 1 : 0) }
                }
            case let .row(told):
                configuration.label.onChange(of: pressed) { _, now in told.wrappedValue = now }
            }
        }
    }
}

extension PrimitiveButtonStyle where Self == Pressing {
    /// A button drawn as it likes: faded while it is pressed.
    static var pressed: Pressing { Pressing(kind: .faded) }

    /// A row outside a list: its ground lit in `shape` while it is pressed.
    static func lit(_ shape: some Shape = Rectangle()) -> Pressing { Pressing(kind: .lit(AnyShape(shape))) }
}

extension View {
    /// For a button, or a page that scrolls with buttons in it: a scroll that begins on a
    /// button ends its press, and the button does nothing as the finger lets go. iOS sees to
    /// that itself except in a `ScrollView` in a sheet (since iOS 18, still in 27.2, plain
    /// buttons too; Apple's FB18927179): a finger that rested on a button there for a quarter
    /// of a second before it scrolled set the button off at the scroll's end. A tap listened
    /// for beside the button's own, which does nothing, has iOS end the press as elsewhere. On
    /// the whole button: on its label, inside it, it took the button's taps (seen on 27.2). The
    /// app's own styles have it (`Pressing`, `.filledPrimary`, `.borderedPrimary`); buttons in
    /// iOS's own get it from the page they are on, where that is a `ScrollView` in a sheet.
    func scrollEndsPress() -> some View {
        simultaneousGesture(TapGesture())
    }

    /// Faded, as a button of the app's own is while it is pressed (`Pressing.pressed`): only
    /// its opacity, not what changes in it as it is let go.
    func pressedLook(_ pressed: Bool) -> some View {
        animation(pressed ? nil : Motion.standard(Motion.short)) { $0.opacity(pressed ? Pressing.faded : 1) }
    }

    /// A row of a list (or a form) whose buttons light the whole of it while one is pressed,
    /// as iOS lights a row of its own (a row whose button has a style of its own, it does
    /// not); otherwise as `raised()` has it, where `raised`, or on the list's own ground. On
    /// the row itself, where a list reads it.
    func pressedRow(raised: Bool = true) -> some View {
        modifier(PressedRow(raised: raised))
    }
}

private struct PressedRow: ViewModifier {
    let raised: Bool
    @State private var pressed = false

    func body(content: Content) -> some View {
        content
            .buttonStyle(Pressing(kind: .row($pressed)))
            .listRowBackground(pressed ? AnyView(Pressing.ground) : raised && Look.shared.cards != nil ? AnyView(RowGround()) : nil)
    }
}

/// What is felt, where the system lets apps be felt: a long press that opens a message's
/// actions, and something given, begun or ended with a touch (a reaction given, a voice
/// message begun, sent or thrown away). Nothing else. As Android's `Haptics` (Tokens.kt).
@MainActor
enum Haptics {
    /// A long press that opens actions, felt as iOS's own menus are.
    static func opens() {
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
    }

    /// Something given, begun or ended with a touch: lighter than a long press.
    static func done() {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }
}
