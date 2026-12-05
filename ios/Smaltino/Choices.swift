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
//              role, how long to share a location). Not drawn here.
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
/// choices (a filter, as the search's when and what kind). Rows of chips are `Space.s` apart:
/// a `Flow` that wraps, or a `SidewaysRow` (the spaces above the list, the search's filters).
struct Chip<Choices: View>: View {
    private let text: String
    private let leading: AnyView?
    private let kind: ChipKind
    private let chosen: Bool
    private let action: (() -> Void)?
    private let choices: Choices

    /// A chip that does what it says when touched; with `leading`, a drawing at its start,
    /// as large as a chip's drawing is (a reaction, on its tab in who reacted).
    init(_ text: String, leading: AnyView? = nil, kind: ChipKind = .choice, chosen: Bool = false,
         action: @escaping () -> Void) where Choices == EmptyView {
        self.text = text
        self.leading = leading
        self.kind = kind
        self.chosen = chosen
        self.action = action
        choices = EmptyView()
    }

    /// A filter that opens `menu`, its choices. (Named `filter:`, so that a chip that does
    /// what it says is never taken for one: `Chip("…") {}`, with nothing in it to do, is a
    /// menu as much as an action.)
    init(filter text: String, chosen: Bool, @ViewBuilder menu: () -> Choices) {
        self.text = text
        leading = nil
        kind = .filter
        self.chosen = chosen
        action = nil
        choices = menu()
    }

    private var held: Bool { chosen && (kind == .choice || kind == .filter) }

    var body: some View {
        Group {
            if let action {
                // (A style of its own: in a row of a form, each chip a button of its own,
                // which does not take the touches of the whole row.)
                Button(action: action) { ChipLook(text: text, leading: leading, kind: kind, chosen: held) }
                    .buttonStyle(.pressed)
            } else {
                Menu { choices } label: { ChipLook(text: text, leading: leading, kind: kind, chosen: held) }
            }
        }
        .accessibilityAddTraits(held ? .isSelected : [])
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
        .padding(.trailing, mark == nil ? Space.l : Space.s)
        .frame(minHeight: high)
        .background { shape.fill(chosen ? Theme.secondaryContainer : .clear) }
        .overlay { shape.strokeBorder(chosen ? .clear : Theme.outlineVariant) }
        .motion(Motion.standard(Motion.short), value: chosen)
        .opacity(enabled ? 1 : Pressing.faded)
        .touchArea()
    }
}
