import SwiftUI

// The choices (design step 8b), the same set as Android's ui/Choices.kt and the web's
// Choices.tsx, drawn as iOS draws its own where it has them:
//
//   Select     one value of several in a form or a settings page: the system's `Picker` in
//              a form (its menu style, as a room's levels and the space a new room goes in),
//              a `Menu` outside one (the typefaces, `TypefaceChoice`). Not drawn here.
//   Segmented  one of 2-4 fixed choices whose words are short, all seen at once, that applies
//              when touched: the system's `.segmented` `Picker` (the appearance, the size of
//              text, pictures, the list's arranging, the search's Chats and Messages, someone's
//              role, how long to share a location). Not drawn here, except at the accessibility
//              sizes of text (LargeText.swift): there iOS keeps the segments as wide as at the
//              usual sizes and cuts their words short ("Lar…" for both "Larger" and "Largest"),
//              so each choice is a chip of its own instead, the chosen one ticked, in a `Flow`
//              that wraps (`chipsAtLargeText`), as on Android.
//   Chip       one look, 32 high, radius s, touched over 44: a choice of a set that grows or
//              has long words, a search's filter (a Down at its end), something of one's own
//              that a touch takes out (a cross at its end), or words offered to take.
//
// Which is which: a fixed choice of 2-4 short words that applies at once is segmented; a set
// that grows, or words too long for a device's width, are chips; many values or long ones in
// a form a select; choices that each need a sentence radio rows (ListRow's `.check`, as the
// export's period and a room's joining and history).

/// What a chip is for (`Chip`).
enum ChipKind: Equatable {
    /// One of a set that grows or has long words: chosen, or not.
    case choice
    /// A search's filter, which opens its choices: a Down at its end; chosen while it
    /// narrows the search down.
    case filter
    /// Something of one's own (a keyword): a cross at its end, and a touch takes it out.
    /// Never chosen.
    case input
    /// Words offered to take. Never chosen.
    case suggestion
}

/// Material's chips in one look, as Android's and the web's: 32 high, `Radius.s`, outlined in
/// the outline-variant, its words in label-large on one line, `Space.l` at its sides
/// (`Space.s` on a drawing's side, and between the drawing and the words); touched over 44
/// (`touchArea`), where it is drawn to VoiceOver. Chosen, it is on the secondary container in
/// its on-colour, with no edge and no tick, and selected to VoiceOver; ground and edge
/// cross-fade at `short`. Kinds (`ChipKind`): a choice; a filter, with a Down of 18 at its end;
/// an input, with a cross of 18 at its end, the whole of it a button that takes it out, named
/// "Remove …"; a suggestion. A chip does what it says when touched, or opens a menu of its
/// choices (a filter, as the search's when and what kind); one of the user's own lists does the
/// one when touched and the other when held. Rows of chips are `Space.s` apart:
/// a `Flow` that wraps, or a `SidewaysRow` (the spaces above the list, the search's filters).
struct Chip<Choices: View>: View {
    private let text: String
    private let leading: AnyView?
    private let badge: AnyView?
    private let kind: ChipKind
    private let chosen: Bool
    private let action: (() -> Void)?
    private let choices: Choices

    /// A chip that does what it says when touched; with `leading`, a drawing at its start,
    /// as large as a chip's drawing is (a reaction, on its tab in who reacted); with `badge`, a
    /// count at its end (what is unread in a list of the user's own).
    init(_ text: String, leading: AnyView? = nil, badge: AnyView? = nil, kind: ChipKind = .choice, chosen: Bool = false,
         action: @escaping () -> Void) where Choices == EmptyView {
        self.text = text
        self.leading = leading
        self.badge = badge
        self.kind = kind
        self.chosen = chosen
        self.action = action
        choices = EmptyView()
    }

    /// A chip that does what it says when touched, and opens `held` when a finger stays on it.
    /// (Its own menu, and no `contextMenu`: in a list's row that is the whole row's, which
    /// lifts with every chip in it.)
    init(_ text: String, badge: AnyView? = nil, chosen: Bool, action: @escaping () -> Void, @ViewBuilder held: () -> Choices) {
        self.text = text
        leading = nil
        self.badge = badge
        kind = .choice
        self.chosen = chosen
        self.action = action
        choices = held()
    }

    /// A filter that opens `menu`, its choices. (Named `filter:`, so that a chip that does
    /// what it says is never taken for one: `Chip("…") {}`, with nothing in it to do, is a
    /// menu as much as an action.)
    init(filter text: String, chosen: Bool, @ViewBuilder menu: () -> Choices) {
        self.text = text
        leading = nil
        badge = nil
        kind = .filter
        self.chosen = chosen
        action = nil
        choices = menu()
    }

    private var lit: Bool { chosen && (kind == .choice || kind == .filter) }

    var body: some View {
        Group {
            if let action, Choices.self != EmptyView.self {
                Menu { choices } label: { ChipLook(text: text, badge: badge, kind: kind, chosen: lit) } primaryAction: { action() }
            } else if let action {
                // (A style of its own: in a row of a form, each chip a button of its own,
                // which does not take the touches of the whole row.)
                Button(action: action) { ChipLook(text: text, leading: leading, badge: badge, kind: kind, chosen: lit) }
                    .buttonStyle(.pressed)
            } else {
                Menu { choices } label: { ChipLook(text: text, leading: leading, kind: kind, chosen: lit) }
            }
        }
        .accessibilityAddTraits(lit ? .isSelected : [])
        .modifier(Removing(text: text, kind: kind))
    }
}

/// An input chip's name: what a touch does to it ("Remove kiln"), as on Android and the web.
private struct Removing: ViewModifier {
    let text: String
    let kind: ChipKind

    func body(content: Content) -> some View {
        if kind == .input {
            content.accessibilityLabel(t("Remove {name}", ["name": text]))
        } else {
            content
        }
    }
}

/// What a chip shows: its words, its drawing, its ground and its edge.
private struct ChipLook: View {
    let text: String
    var leading: AnyView?
    var badge: AnyView?
    let kind: ChipKind
    let chosen: Bool

    @Environment(\.isEnabled) private var enabled
    /// A chip's drawing (a filter's Down, an input's cross): Material's 18, growing with the
    /// device's size of text.
    @ScaledMetric(relativeTo: .subheadline) private var drawing: CGFloat = 18
    /// How high it is drawn: 32 at the device's size of text as it comes, growing with it.
    @ScaledMetric(relativeTo: .subheadline) private var high: CGFloat = 32

    private var mark: String? {
        switch kind {
        case .filter: "chevron.down"
        case .input: "xmark"
        case .choice, .suggestion: nil
        }
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Radius.s)
        HStack(spacing: Space.s) {
            if let leading {
                leading
                    .frame(width: drawing, height: drawing)
                    .accessibilityHidden(true)
            }
            Text(text)
                .lineLimit(1)
                .foregroundStyle(chosen ? Theme.onSecondaryContainer : kind == .input ? Theme.onSurface : Theme.onSurfaceVariant)
            if let badge { badge }
            if let mark {
                // (The mark of what a touch does; the chip's name says it to those who hear it.)
                // (A drawing, not words: kept outside the type roles, two thirds of its frame.)
                Image(systemName: mark)
                    .font(.system(size: drawing * 2 / 3, weight: .semibold))
                    .foregroundStyle(chosen ? Theme.onSecondaryContainer : Theme.onSurfaceVariant)
                    .frame(width: drawing, height: drawing)
                    .accessibilityHidden(true)
            }
        }
        .font(.labelLarge)
        .padding(.leading, leading == nil ? Space.l : Space.s)
        .padding(.trailing, mark == nil && badge == nil ? Space.l : Space.s)
        .frame(minHeight: high)
        .background { shape.fill(chosen ? Theme.secondaryContainer : .clear) }
        .overlay { shape.strokeBorder(chosen ? .clear : Theme.outlineVariant) }
        .motion(Motion.standard(Motion.short), value: chosen)
        .opacity(enabled ? 1 : Pressing.faded)
        .touchArea()
    }
}

extension View {
    /// A segmented `Picker` (this) as chips at the accessibility sizes of text: a `Chip` for
    /// each of `options` (its value and its words), the one `chosen` ticked, in a `Flow` that
    /// wraps, so that a chip that does not fit goes whole to the next line, its words whole.
    /// A touch on another chooses it (`choose`), as a touch on its segment does. To VoiceOver a
    /// group named `name`, its chips buttons, the chosen one selected. The group is known to
    /// the tests as `id`, each chip as `id-N`, N counting from 0. Below those sizes the
    /// `Picker` as it is. With `again`, a touch on the chosen one chooses it too: where it is
    /// only a default that nothing has kept yet (and `touchOnChosen` for the `Picker`).
    func chipsAtLargeText<Value: Hashable>(_ name: String, id: String, options: [(Value, String)], chosen: Value,
                                           again: Bool = false, choose: @escaping (Value) -> Void) -> some View {
        modifier(SegmentedChips(name: name, id: id, options: options, chosen: chosen, again: again, choose: choose))
    }

    /// A segmented `Picker` (this) that tells of a touch on the segment already chosen, the
    /// `chosen`th of `segments` (from 0), which its selection does not: `touched`, while
    /// `enabled`. Where the one shown chosen is only a default that nothing has kept yet, and
    /// touching it keeps it. A touch on another segment is the Picker's, as ever.
    func touchOnChosen(segments: Int, chosen: Int?, when enabled: Bool, touched: @escaping () -> Void) -> some View {
        modifier(TouchOnChosen(segments: segments, chosen: chosen, enabled: enabled, touched: touched))
    }
}

/// Over the chosen segment only, a touch of its own: the Picker under it does nothing with a
/// touch there, and SwiftUI's gestures beside its segments (UIKit's) are never told of one.
/// The segments are as wide as each other, as UIKit draws them, and in the same order.
private struct TouchOnChosen: ViewModifier {
    let segments: Int
    let chosen: Int?
    let enabled: Bool
    let touched: () -> Void

    func body(content: Content) -> some View {
        content.overlay {
            if enabled, let chosen {
                HStack(spacing: 0) {
                    ForEach(0..<segments, id: \.self) { at in
                        if at == chosen {
                            Color.clear.contentShape(Rectangle()).onTapGesture(perform: touched)
                        } else {
                            Color.clear.allowsHitTesting(false)
                        }
                    }
                }
                // (To VoiceOver the Picker alone, as it was.)
                .accessibilityHidden(true)
            }
        }
    }
}

private struct SegmentedChips<Value: Hashable>: ViewModifier {
    let name: String
    let id: String
    let options: [(Value, String)]
    let chosen: Value
    let again: Bool
    let choose: (Value) -> Void

    @Environment(\.dynamicTypeSize) private var size

    func body(content: Content) -> some View {
        if size.isAccessibilitySize {
            Flow(spacing: Space.s) {
                ForEach(options.indices, id: \.self) { at in
                    let value = options[at].0
                    let held = value == chosen
                    Chip(options[at].1, leading: held ? AnyView(Tick()) : nil, chosen: held) {
                        if !held || again { choose(value) }
                    }
                    .accessibilityIdentifier("\(id)-\(at)")
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(name)
            .accessibilityIdentifier(id)
        } else {
            content
        }
    }
}

/// The tick before a chosen chip's words where it has one (`chipsAtLargeText`): a drawing in
/// the frame a chip gives its drawing, in the on-colour of the chosen.
private struct Tick: View {
    /// A chip's drawing, as `ChipLook` has it: 18, growing with the device's size of text.
    @ScaledMetric(relativeTo: .subheadline) private var drawing: CGFloat = 18

    var body: some View {
        // (A drawing, not words: sized by its frame, two thirds of a chip's drawing.)
        Image(systemName: "checkmark")
            .resizable()
            .scaledToFit()
            .fontWeight(.semibold)
            .frame(width: drawing * 2 / 3, height: drawing * 2 / 3)
            .foregroundStyle(Theme.onSecondaryContainer)
    }
}
