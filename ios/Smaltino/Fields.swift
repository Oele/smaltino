import SwiftUI

// The fields (design step 8a): `Field`, a field that is written in, and `SearchField`, a field
// that something is sought in. The same set as Android's ui/Fields.kt and the web's
// TextInput.tsx, drawn as iOS draws its own. Outside a form, a `Field` is an outline of
// `Radius.xs` round a line of words with `Space.m` about it, its label above it and its
// supporting words, error or count under it; inside a form it is the system's row (the
// design's Q1), which leaves those to the section's footer. A search is a capsule on a ground
// of its own (Q2), with a magnifier, and a cross that empties it while there are words.
//
// The test name stays on the text field itself, where every test finds it; a search's cross
// is `<id>-clear` (the main search's "search-clear"), the eye of a field that hides what is
// typed `<id>-reveal`. The composer (ComposerBox.swift) and the alerts' fields are fields of
// their own.

/// Whether iOS is kept from offering to keep a password, as the UI tests ask: with
/// `SMALTINO_PASSWORD_OFFER=off` in the app's environment (which a test's own launch arguments
/// leave as it is). Its "Save Password?" sheet came after every sign-in, a few seconds after
/// the form was gone or much later on a busy screen, stood over the app and took every touch
/// until it was answered: now and then a touch meant for the app went to it, however often
/// the tests looked for it first (the send button in ChatTests, on Synapse, 2026-12-03).
/// Kept from it, a form empties its fields of passwords as it sends what they hold, and puts
/// it back if that is refused: a form that goes with its password fields empty has nothing
/// for iOS to keep. (Telling iOS the field holds a one-time code did not keep it away.)
enum PasswordOffer {
    static let off = ProcessInfo.processInfo.environment["SMALTINO_PASSWORD_OFFER"] == "off"

    /// What `field` holds, emptied where iOS is kept from offering to keep it; `back()` puts
    /// it back, for the form to be used again.
    @MainActor
    static func taken(_ field: Binding<String>) -> (typed: String, back: () -> Void) {
        let typed = field.wrappedValue
        guard off else { return (typed, {}) }
        field.wrappedValue = ""
        return (typed, { field.wrappedValue = typed })
    }
}

/// What a field takes, and how.
enum FieldKind: Equatable {
    /// Words on one line.
    case words
    /// A password: hidden as it is typed, offered from Passwords, no capitals or corrections.
    case password
    /// A code of `digits` digits at most, digits only, centred in figures of one width, on a
    /// keyboard of numbers, offered from a mail or a message (a one-time code); `hidden` as a
    /// password is (the lock's, parental control's), or shown (the two of a QR sign-in).
    case code(digits: Int, hidden: Bool)
    /// Words over several lines: it grows from one line to `lines`, then scrolls; Return is a
    /// new line. A key in figures of one width (`monospaced`), as typed.
    case lines(Int, monospaced: Bool = false)
    /// The recovery key: hidden as a password is, until its eye shows it; shown, over as many
    /// as `lines` lines in figures of one width, as typed.
    case key(lines: Int)

    /// Written as typed: no capitals, no corrections.
    fileprivate var asTyped: Bool {
        switch self {
        case .words: false
        case .password, .code, .key: true
        case let .lines(_, monospaced): monospaced
        }
    }

    /// What the eye at the end of a field that hides what is typed says it does, hidden and
    /// shown (to VoiceOver its name); nil for a field that hides nothing.
    fileprivate var eye: (show: String, hide: String)? {
        switch self {
        case .password: (t("Show password"), t("Hide password"))
        case .code(_, true): (t("Show code"), t("Hide code"))
        case .key: (t("Show recovery key"), t("Hide recovery key"))
        default: nil
        }
    }
}

extension Text {
    /// What an empty field shows of what goes in it, in the quiet role (on-surface-variant), as
    /// every field of the app shows it: iOS's own grey for it, which a field without a prompt
    /// of its own shows its title in, was 1.7:1 to 2.4:1 on a form's row (ThemesTests), less
    /// than the 4.5:1 that words are to be read at. A field given a prompt has no name of its
    /// own for VoiceOver: it is named with `.accessibilityLabel` too.
    static func quiet(_ words: String) -> Text {
        Text(words).foregroundStyle(Theme.onSurfaceVariant)
    }

    /// The same, for words that are no text of the app's (an example address).
    static func quiet(verbatim words: String) -> Text {
        Text(verbatim: words).foregroundStyle(Theme.onSurfaceVariant)
    }
}

/// A field that is written in. Its `label` stands above it, always; `prompt` is an example of
/// what goes in ("example.org"), never the label again. Under it, `supporting` words of help,
/// or in their place what is `error` (step 7's `ErrorText`, the edge in the error's colour and
/// the words read after the field's value), and from 80% of a `limit` the count at the line's
/// end; typing stops at the limit, and at a code's digits. Its edge is the theme's outline,
/// the primary (twice as wide) while it has the keyboard. As a `row` of a form, the system's
/// row: its label (or its prompt) is what it shows while empty, and its supporting words,
/// error and count go in the section's footer (`FieldCount`).
///
/// A field that hides what is typed (a password, a code that is `hidden`, the recovery key)
/// has an eye at its end, inside its edge, that shows what is typed and hides it again
/// (`<id>-reveal`, "Show password" and "Hide password" to VoiceOver): hidden as it comes, as
/// Element X's and the system's own. The keyboard stays with the field.
struct Field: View {
    let label: String
    @Binding var text: String
    var prompt: String?
    /// How the tests find it.
    let id: String
    var kind: FieldKind = .words
    var supporting: String?
    var error: String?
    /// How the tests find the error.
    var errorId: String?
    var limit: Int?
    var keyboard: UIKeyboardType = .default
    var content: UITextContentType?
    /// Written as typed (an address, a name): no capitals, no corrections.
    var asTyped = false
    var row = false
    /// Whose focus it is, where what holds it gives or takes the keyboard; else its own.
    var focus: FocusState<Bool>.Binding?

    @FocusState private var own: Bool
    @FocusState private var shownPassword: Bool
    /// Whether what is typed is shown, where the field hides it (its eye).
    @State private var revealed = false
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var reduced
    /// A line of body, growing with the device's size of text: as high as a line of words is
    /// drawn, a password's too (whose field is drawn two points lower of itself).
    @ScaledMetric(relativeTo: .body) private var line: CGFloat = 22
    @Environment(\.dynamicTypeSize) private var typeSize

    init(_ label: String, text: Binding<String>, prompt: String? = nil, id: String, kind: FieldKind = .words,
         supporting: String? = nil, error: String? = nil, errorId: String? = nil, limit: Int? = nil,
         keyboard: UIKeyboardType = .default, content: UITextContentType? = nil, asTyped: Bool = false,
         row: Bool = false, focus: FocusState<Bool>.Binding? = nil) {
        self.label = label
        _text = text
        self.prompt = prompt
        self.id = id
        self.kind = kind
        self.supporting = supporting
        self.error = error
        self.errorId = errorId
        self.limit = limit
        self.keyboard = keyboard
        self.content = content
        self.asTyped = asTyped
        self.row = row
        self.focus = focus
    }

    private var focused: FocusState<Bool>.Binding {
        kind == .password && revealed ? $shownPassword : focus ?? $own
    }

    private var code: Bool {
        if case .code = kind { true } else { false }
    }

    var body: some View {
        Group {
            if row {
                withEye
                    // A touch on the row about the words, `Touch.least` high, gives the field the
                    // keyboard too, as its outline does outside a form (`whole`).
                    .background {
                        Rectangle().fill(.clear).touchArea().onTapGesture { focused.wrappedValue = true }
                    }
            } else {
                outlined
            }
        }
        .onChange(of: text) { _, typed in
            let kept: String = switch kind {
            case let .code(digits, _): String(typed.filter { ("0"..."9").contains($0) }.prefix(digits))
            default: limit.map { String(typed.prefix($0)) } ?? typed
            }
            if kept != typed { text = kept }
        }
    }

    /// The text field itself, by its kind.
    @ViewBuilder private var field: some View {
        // (Outside a form, an example or nothing: never the label again, which stands above.
        // In a form's row, its prompt or else its label, which stand nowhere else; in the quiet
        // role either way, not in iOS's own grey.)
        let shown: Text = .quiet(row ? prompt ?? label : prompt ?? "")
        switch kind {
        case .password:
            // Removing a filled SecureField makes iOS offer to save the password,
            // even before sign-in. Keep it in the form while the eye is open.
            ZStack {
                SecureField(label, text: $text, prompt: shown)
                    .focused(focus ?? $own)
                    .opacity(revealed ? 0 : 1)
                    .accessibilityHidden(revealed)
                    .allowsHitTesting(!revealed)
                if revealed {
                    TextField(label, text: $text, prompt: shown)
                        .focused($shownPassword)
                }
            }
            .textContentType(content ?? .password)
        case let .code(_, hidden):
            Group {
                if hidden && !revealed {
                    SecureField(label, text: $text, prompt: shown)
                } else {
                    TextField(label, text: $text, prompt: shown)
                }
            }
            .keyboardType(.numberPad)
            // (Not a password of the user's: iOS is not to offer one, nor to keep it.)
            .textContentType(.oneTimeCode)
        case let .key(lines):
            Group {
                if revealed {
                    TextField(label, text: $text, prompt: shown, axis: .vertical)
                        .lineLimit(1...lines)
                        // (As `lines` below: made anew at another size of text.)
                        .id(typeSize)
                } else {
                    SecureField(label, text: $text, prompt: shown)
                }
            }
            // (Not a password of the user's either.)
            .textContentType(.oneTimeCode)
        case let .lines(lines, _):
            TextField(label, text: $text, prompt: shown, axis: .vertical)
                .lineLimit(1...lines)
                .keyboardType(keyboard)
                .textContentType(content)
                // Made anew at another size of text: iOS's field of several lines grows with a
                // larger size, but kept its height when the size came down again.
                .id(typeSize)
        case .words:
            TextField(label, text: $text, prompt: shown)
                .keyboardType(keyboard)
                .textContentType(content)
        }
    }

    private var font: Font {
        switch kind {
        case .code: .bodyLarge.monospacedDigit()
        case .lines(_, monospaced: true), .key: .bodyLarge.monospaced()
        default: .bodyLarge
        }
    }

    /// The field with what it says of itself to VoiceOver and the tests: after its value, its
    /// error or its supporting words.
    private var input: some View {
        Group {
            if kind == .password {
                // Each password input has its own focus; only the visible one takes the keyboard.
                field
            } else {
                field.focused(focused)
            }
        }
            .textInputAutocapitalization(asTyped || kind.asTyped ? .never : nil)
            .autocorrectionDisabled(asTyped || kind.asTyped)
            .multilineTextAlignment(code ? .center : .leading)
            // Its label, said by the field itself (given a prompt, iOS's field says none of its
            // own: an empty one was heard as no more than "text field").
            .accessibilityLabel(label)
            .accessibilityIdentifier(id)
            .accessibilityHint(error ?? supporting ?? "")
    }

    /// The field, and where it hides what is typed, its eye at its end: after the words; over
    /// a code's end, whose digits stay in the middle of all of it (and its words where they
    /// begin, `Space.m` in).
    @ViewBuilder private var withEye: some View {
        if let eye = kind.eye {
            if code {
                input.overlay(alignment: .trailing) { eyeButton(eye) }
            } else {
                HStack(spacing: Space.s) {
                    input
                    eyeButton(eye)
                }
            }
        } else {
            input
        }
    }

    /// The eye: what is typed shown or hidden again at a touch, the keyboard kept in the field.
    private func eyeButton(_ eye: (show: String, hide: String)) -> some View {
        Button {
            let had = focused.wrappedValue
            revealed.toggle()
            // The field is made anew, shown or hidden: the keyboard goes back to it.
            if had { Task { @MainActor in focused.wrappedValue = true } }
        } label: {
            eyeDrawing.foregroundStyle(Theme.onSurfaceVariant).touchArea()
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(revealed ? eye.hide : eye.show)
        .accessibilityIdentifier("\(id)-reveal")
    }

    /// The eye: open while what is typed is hidden (a touch shows it), struck through while it is shown.
    private var eyeDrawing: some View {
        Image(systemName: revealed ? "eye.slash" : "eye")
    }

    /// Outside a form: the field in its outline, with its label and what is under it. Given
    /// the keyboard, it is brought into sight whole once the keyboard is up, where it stands in
    /// something that scrolls: the system brings only the words into sight, and the outline
    /// under them stayed under the keyboard (a place's words). Where the keyboard is up already,
    /// a moment after the field has it; on a busy device the keyboard is later than that moment,
    /// so again when it is there; and when the field has grown by a line.
    private var outlined: some View {
        ScrollViewReader { scroller in
            whole
                .id(wholeId)
                .onChange(of: focused.wrappedValue) { _, now in
                    guard now else { return }
                    Task { @MainActor in
                        try? await Task.sleep(for: .seconds(Motion.long))
                        bringIntoSight(scroller)
                    }
                }
                .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardDidShowNotification)) { _ in
                    bringIntoSight(scroller)
                }
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { _ in bringIntoSight(scroller) }
        }
    }

    /// What the whole field is known by, to be brought into sight.
    private var wholeId: String { "field \(id)" }

    /// Scrolls to the whole of the field, while it has the keyboard.
    private func bringIntoSight(_ scroller: ScrollViewProxy) {
        guard focused.wrappedValue else { return }
        withAnimation(reduced ? nil : Motion.standard()) { scroller.scrollTo(wholeId) }
    }

    private var whole: some View {
        let focused = focused.wrappedValue
        let wrong = error != nil
        let tone = wrong ? Theme.error : focused ? Theme.primary : nil
        return VStack(alignment: .leading, spacing: Space.xs) {
            // (The field says its label itself.)
            Text(label)
                .font(.bodySmall)
                .foregroundStyle(tone ?? Theme.onSurfaceVariant)
                .accessibilityHidden(true)
            withEye
                .font(font)
                .foregroundStyle(Theme.onSurface)
                .frame(minHeight: line)
                .padding(Space.m)
                .frame(minHeight: Touch.least)
                .background {
                    // A touch beside the words, inside the edge, gives the field the keyboard too.
                    Rectangle().fill(.clear).contentShape(.rect).onTapGesture { self.focused.wrappedValue = true }
                }
                .overlay {
                    RoundedRectangle(cornerRadius: Radius.xs)
                        .strokeBorder(tone ?? Theme.outline, lineWidth: focused ? 2 : 1)
                }
            Supporting(id: id, supporting: supporting, error: error, errorId: errorId,
                       count: limit.flatMap { FieldCount.shown(text, of: $0) })
        }
        .motion(Motion.standard(Motion.short), value: focused)
        .motion(Motion.standard(Motion.short), value: wrong)
        .opacity(enabled ? 1 : Pressing.faded)
    }
}

/// A field's supporting line, or none: its words of help or its error at the start, its count
/// at the end, `Space.xs` under the field and `Space.m` in, where its words begin. An error
/// takes the help's place in a cross-fade (`short`); where there was no line, the line opens
/// out (`medium`) as it fades in, and folds away again as it fades out.
private struct Supporting: View {
    let id: String
    let supporting: String?
    let error: String?
    let errorId: String?
    let count: (typed: Int, limit: Int)?

    var body: some View {
        let shown = error != nil || supporting != nil || count != nil
        VStack(spacing: 0) {
            if shown {
                HStack(alignment: .firstTextBaseline, spacing: Space.l) {
                    ZStack(alignment: .topLeading) {
                        if let error {
                            ErrorText(error, kind: .field, id: errorId)
                                .transition(.opacity, taking: Motion.short)
                        } else if let supporting {
                            Text(supporting)
                                .font(.bodySmall)
                                .foregroundStyle(Theme.onSurfaceVariant)
                                .fixedSize(horizontal: false, vertical: true)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .accessibilityIdentifier("\(id)-supporting")
                                .transition(.opacity, taking: Motion.short)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if let count {
                        FieldCount(typed: count.typed, limit: count.limit)
                            .transition(.opacity, taking: Motion.short)
                    }
                }
                .padding(.horizontal, Space.m)
                .transition(.opacity, taking: Motion.short)
            }
        }
        .motion(Motion.standard(), value: shown)
        .motion(Motion.standard(Motion.short), value: error)
        .motion(Motion.standard(Motion.short), value: count == nil)
    }
}

/// How much of a field's limit is typed, from 80% of it: "64/80", heard as "64 of 80
/// characters". Under a field (`Field`), or at the end of the footer of a form's section
/// whose row has a limit.
struct FieldCount: View {
    let typed: Int
    let limit: Int

    /// The count for `text` against `limit`, where it is shown: from 80% of the limit.
    static func shown(_ text: String, of limit: Int) -> (typed: Int, limit: Int)? {
        text.count * 5 >= limit * 4 ? (text.count, limit) : nil
    }

    var body: some View {
        Text(verbatim: "\(typed)/\(limit)")
            .font(.bodySmall.monospacedDigit())
            .foregroundStyle(Theme.onSurfaceVariant)
            .accessibilityLabel(t("{n} of {limit} characters", ["n": typed, "limit": limit]))
            .accessibilityIdentifier("field-count")
    }
}

/// A field that something is sought in: a capsule on surface-container-high (black's own
/// raised surface where black was chosen), a step higher while it has the keyboard, a
/// magnifier at its start, and at its end, while there are words, a cross that empties it
/// and keeps the keyboard up (`<id>-clear`). 44 high, 36 in a picker (`compact`), touched over
/// 44 all the same. What it finds stands under it, in the view it belongs to.
struct SearchField: View {
    enum Size { case regular, compact }

    /// What is sought in it: also its name to VoiceOver ("Search", "Search emoji").
    let placeholder: String
    @Binding var text: String
    /// How the tests find it.
    let id: String
    var size: Size = .regular
    /// Whose focus it is, where what holds it gives or takes the keyboard; else its own.
    var focus: FocusState<Bool>.Binding?
    /// Called after the cross emptied it.
    var onClear: (() -> Void)?

    @FocusState private var own: Bool

    /// How high a search is drawn in a picker.
    static let compactHeight: CGFloat = 36

    init(_ placeholder: String, text: Binding<String>, id: String, size: Size = .regular,
         focus: FocusState<Bool>.Binding? = nil, onClear: (() -> Void)? = nil) {
        self.placeholder = placeholder
        _text = text
        self.id = id
        self.size = size
        self.focus = focus
        self.onClear = onClear
    }

    private var focused: FocusState<Bool>.Binding { focus ?? $own }

    var body: some View {
        let focused = focused.wrappedValue
        HStack(spacing: Space.s) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(Theme.onSurfaceVariant)
                .accessibilityHidden(true)
            TextField(placeholder, text: $text, prompt: .quiet(placeholder))
                .font(.bodyLarge)
                .foregroundStyle(Theme.onSurface)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                // (No `.submitLabel(.search)`: on iOS 27 a field with that key gives the
                // keyboard up again at the next touch on it, and XCTest cannot type in it.)
                .focused(self.focused)
                .accessibilityIdentifier(id)
            if !text.isEmpty {
                Button {
                    text = ""
                    self.focused.wrappedValue = true
                    onClear?()
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .touchArea()
                }
                .buttonStyle(.pressed)
                .accessibilityLabel(t("Clear"))
                .accessibilityIdentifier("\(id)-clear")
                .transition(.grow, taking: Motion.short)
            }
        }
        .padding(.horizontal, Space.m)
        .frame(height: size == .compact ? Self.compactHeight : Touch.least)
        .background {
            // A touch on its ground, beside the words, gives it the keyboard too.
            Capsule()
                .fill(Self.ground(focused: focused))
                .contentShape(.interaction, TouchArea())
                .onTapGesture { self.focused.wrappedValue = true }
        }
        .motion(Motion.standard(Motion.short), value: focused)
        .motion(Motion.standard(Motion.short), value: text.isEmpty)
    }

    /// Its ground: surface-container-high, highest while it has the keyboard; where black was
    /// chosen, black's own (Android's and the web's black surface containers).
    static func ground(focused: Bool) -> Color {
        if Look.shared.black { return focused ? Palette.raisedHighest : Palette.raisedHigh }
        return focused ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh
    }
}

extension View {
    /// For the field of a sheet, or a screen, that is opened to write in it: the field has the
    /// keyboard as soon as it is there, without a touch on it first, as on Android
    /// (`focusedAtOnce`) and the web (a dialog's field with autoFocus). `focus` is the field's
    /// own (`.focused`); only when `wanted` (not a field that cannot be written in).
    func focusedAtOnce(_ focus: FocusState<Bool>.Binding, _ wanted: Bool = true) -> some View {
        onAppear { if wanted { focus.wrappedValue = true } }
    }
}
