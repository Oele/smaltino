import Observation
import SwiftUI
import UIKit
import UniformTypeIdentifiers

// The box a message is written in. It is iOS's own text view rather than SwiftUI's field,
// which cannot say where the cursor stands, cannot colour a part of what it holds, and is
// handed no pictures: an emoji from the picker goes where the cursor is, the formatting bar
// puts its marks around what is selected, someone named stands as a pill, and a picture that
// is pasted in or that the keyboard hands over (a GIF, a sticker) is taken like a file.
//
// The view is as high as the box about its words: at least as high as the buttons beside it
// (48 points), its words 12 inside it over and under, a line of them in the middle (`hold`).
// So a touch anywhere in the box between the plus and the emoji is a touch on it, as on
// Android, and puts the cursor where it lands, or nearest to it on the words: beside the end
// of a line, at its end. (A view only a line high left the room about it to the conversation
// under the box: a touch there did nothing, and a drag that began there moved the
// conversation.)

/// A hold on the box for what stands around it: where the cursor is, and the ways to write
/// into it from outside.
@Observable @MainActor
final class ComposerHand {
    /// What is selected in the box (a cursor is a selection of nothing), counted as UIKit
    /// counts: in UTF-16 units.
    private(set) var selection = NSRange(location: 0, length: 0)
    @ObservationIgnored fileprivate weak var view: ComposerTextView?
    @ObservationIgnored fileprivate var wrote: (() -> Void)?

    fileprivate func note(_ range: NSRange) {
        if range != selection { selection = range }
    }

    /// How far under the top of the box's view its first line of words stands (`hold`): where
    /// what the box says while it is empty stands too.
    private(set) var wordsTop: CGFloat = Space.m

    /// Has `wordsTop` be `top`, once SwiftUI is through with the layout it was found in.
    fileprivate func place(_ top: CGFloat) {
        guard top != wordsTop else { return }
        DispatchQueue.main.async { [weak self] in
            if let self, self.wordsTop != top { self.wordsTop = top }
        }
    }

    /// Writes `text` where the cursor stands, in place of what is selected; the cursor then
    /// stands behind it. The box need not have the keyboard for it.
    func insert(_ text: String) {
        guard let view else { return }
        let all = (view.text ?? "") as NSString
        let chosen = selected
        let from = min(chosen.location, all.length)
        let place = NSRange(location: from, length: min(chosen.length, all.length - from))
        set(all.replacingCharacters(in: place, with: text),
            selected: NSRange(location: from + (text as NSString).length, length: 0))
    }

    /// Takes away what is selected, or the character before the cursor (an emoji whole, however
    /// many it is made of), as the keyboard's key does.
    func erase() {
        guard let view else { return }
        let all = (view.text ?? "") as NSString
        let end = min(selected.location, all.length)
        let chosen = NSRange(location: end, length: min(selected.length, all.length - end))
        let gone = chosen.length > 0 || end == 0 ? chosen : all.rangeOfComposedCharacterSequence(at: end - 1)
        set(all.replacingCharacters(in: gone, with: ""), selected: NSRange(location: gone.location, length: 0))
    }

    /// Puts `text` in the box, with `selected` selected in it.
    func set(_ text: String, selected: NSRange) {
        guard let view else { return }
        view.text = text
        let length = (text as NSString).length
        let from = min(selected.location, length)
        let range = NSRange(location: from, length: min(selected.length, length - from))
        view.selectedRange = range
        selection = range
        wrote?()
    }

    /// What the box holds, as the box itself has it now.
    var written: String { view?.text ?? "" }

    /// What is selected in it. A box without the keyboard forgets where its cursor stood:
    /// then it is where it was last seen, which is where an emoji from the picker goes.
    var selected: NSRange {
        guard let view, view.isFirstResponder else { return selection }
        return view.selectedRange
    }

    /// Asks for the keyboard, or sends it away. Asked for while the box is not on the screen
    /// (it comes in the banner's place, for an answer in an older part of the room), the box
    /// takes it as soon as it is.
    func focus() {
        guard let view, view.window != nil else {
            focusing = true
            return
        }
        _ = view.becomeFirstResponder()
    }
    /// Whether the keyboard was asked for while the box was not on the screen.
    @ObservationIgnored fileprivate var focusing = false
    /// Sends the keyboard away.
    func blur() { view?.resignFirstResponder() }
}

/// The colour a pill is drawn in, behind the words of someone named.
private let pillKey = NSAttributedString.Key("smaltino.pill")

/// How many lines the box grows to before what is in it scrolls.
private let mostLines: CGFloat = 6

struct ComposerBox: UIViewRepresentable {
    @Binding var text: String
    let hand: ComposerHand
    /// The people named in what is written: their words stand as pills, as in a message.
    var mentions: [Mention] = []
    /// The room's people, as far as they are known: a name of one of them typed out in full
    /// stands as a pill too (`typedNames`).
    var members: [Member] = []
    /// Told what the box holds after the user's own hand changed it (typing, or a touch in
    /// the picker or on the formatting bar): not when words are put there from outside.
    var typed: (String) -> Void = { _ in }
    /// Told when the box takes the keyboard, and when it lets go of it.
    var focused: (Bool) -> Void = { _ in }
    /// Pictures that were pasted in or that the keyboard handed over.
    var handed: ([NSItemProvider]) -> Void = { _ in }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> ComposerTextView {
        // Laid out by a layout manager of our own, which draws the pills.
        let storage = NSTextStorage()
        let layout = PillLayoutManager()
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: CGSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        container.lineFragmentPadding = 4
        layout.addTextContainer(container)
        let view = ComposerTextView(frame: .zero, textContainer: container)
        view.backgroundColor = .clear
        view.font = .preferredFont(forTextStyle: .body)
        view.textColor = UIColor(InChat.onSurface)
        view.adjustsFontForContentSizeCategory = true
        view.textContainerInset = .zero
        view.isScrollEnabled = false
        view.delegate = context.coordinator
        view.accessibilityIdentifier = "composer"
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        view.setContentHuggingPriority(.defaultHigh, for: .vertical)
        // A picture is taken as well as words: a keyboard then offers its stickers.
        view.pasteConfiguration = UIPasteConfiguration(acceptableTypeIdentifiers: [UTType.image.identifier, UTType.text.identifier])
        // (Not as a glyph among the words, which only iOS's own apps can read: as a picture.)
        if #available(iOS 18.0, *) { view.supportsAdaptiveImageGlyph = false }
        view.handed = { [coordinator = context.coordinator] in coordinator.parent.handed($0) }
        // Another size of text, or light for dark: what is written is drawn anew.
        view.registerForTraitChanges([UITraitPreferredContentSizeCategory.self, UITraitUserInterfaceStyle.self]) {
            [coordinator = context.coordinator] (view: ComposerTextView, _: UITraitCollection) in
            coordinator.style(view, again: true)
            view.invalidateIntrinsicContentSize()
            view.follow()
        }
        view.text = text
        hand.view = view
        view.hand = hand
        hand.wrote = { [coordinator = context.coordinator, weak view] in
            guard let view else { return }
            coordinator.textViewDidChange(view)
        }
        context.coordinator.style(view)
        return view
    }

    func updateUIView(_ view: ComposerTextView, context: Context) {
        let coordinator = context.coordinator
        coordinator.parent = self
        if hand.view !== view { hand.view = view }
        if view.hand !== hand { view.hand = hand }
        // What it is for, to who cannot see it (in the language spoken now).
        view.accessibilityLabel = t("Message…")
        if view.text != text {
            // Words from outside: a draft, a message to correct, or none once they were sent.
            coordinator.quiet = true
            view.text = text
            view.selectedRange = NSRange(location: (text as NSString).length, length: 0)
            coordinator.quiet = false
            view.invalidateIntrinsicContentSize()
            view.follow()
            let range = view.selectedRange
            DispatchQueue.main.async { [hand] in hand.note(range) }
        }
        coordinator.style(view)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView view: ComposerTextView, context: Context) -> CGSize? {
        let coordinator = context.coordinator
        let line = (view.font ?? .preferredFont(forTextStyle: .body)).lineHeight
        // Short of room, as under the people offered for a name with the keyboard up
        // (`OffersOverBox`, ComposerRow.swift), it is lower: fewer lines, scrolled to the
        // cursor, never fewer than one. (Asked how little it can do with: a line.)
        let oneLine = ComposerTextView.height(of: ceil(line))
        let room = proposal.height.flatMap { $0.isFinite ? max($0, oneLine) : nil } ?? .infinity
        // Not measured while what it holds is being changed: then the size it had stands, and
        // SwiftUI is asked to ask again once the change is through. SwiftUI may draw an
        // animation on a thread of its own (the send button cross-fading in as the first
        // letter is typed); a UIKit view in it is then measured on the main thread, and the
        // main thread does that wherever it waits for SwiftUI, which can be in the middle of
        // a keystroke: the text view tells SwiftUI its size changed while its text storage is
        // still processing the edit. Measuring there lays out a layout manager its storage is
        // not done with, and UIKit raises "attempted layout while textStorage is editing"
        // (twice in the UI tests, 27 Nov 2026). (Not nil either: SwiftUI would then measure
        // the view itself, in the same place.)
        if !view.textStorage.editedMask.isEmpty {
            coordinator.measureAgain(view)
            let had = coordinator.measured
            let width = proposal.width.flatMap { $0.isFinite && $0 > 0 ? $0 : nil } ?? had?.width ?? view.bounds.width
            return CGSize(width: width, height: min(had?.height ?? oneLine, room))
        }
        guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
        let most = ceil(line * mostLines)
        // (What the words need, without the room the view keeps about them.)
        let inset = view.textContainerInset
        let wanted = view.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height - inset.top - inset.bottom
        // Higher than that, it scrolls. (Where it scrolls, and the room about its words, are
        // the view's to keep at the height it is given (`layoutSubviews`): SwiftUI asks here
        // what it would be at other heights too, as a stack does to share out its room.)
        let words = max(ceil(line), min(ceil(wanted), most))
        view.words = (wanted, words)
        let whole = CGSize(width: width, height: ComposerTextView.height(of: words))
        coordinator.measured = whole
        return CGSize(width: width, height: min(whole.height, room))
    }

    @MainActor
    final class Coordinator: NSObject, UITextViewDelegate {
        var parent: ComposerBox
        /// While words are put in from outside: nobody is told of it.
        var quiet = false
        /// What the pills were last drawn for, where, and in which typeface.
        private var styled: (text: String, pills: [NSRange], face: Typeface)?
        /// What was selected when the box began to let go of the keyboard.
        private var leaving: NSRange?
        /// The size the box was last measured at, for while it cannot be measured.
        var measured: CGSize?
        /// Whether SwiftUI is to ask for the box's size again in a moment.
        private var remeasuring = false

        init(_ parent: ComposerBox) { self.parent = parent }

        /// Has SwiftUI ask for the box's size again, once the change it was asked in the
        /// middle of is through.
        func measureAgain(_ view: UITextView) {
            guard !remeasuring else { return }
            remeasuring = true
            DispatchQueue.main.async { [weak self, weak view] in
                self?.remeasuring = false
                view?.invalidateIntrinsicContentSize()
            }
        }

        func textViewDidChange(_ view: UITextView) {
            guard !quiet else { return }
            let now = view.text ?? ""
            if parent.text != now { parent.text = now }
            style(view)
            if view.isFirstResponder { parent.hand.note(view.selectedRange) }
            parent.typed(now)
            view.invalidateIntrinsicContentSize()
            (view as? ComposerTextView)?.follow()
        }

        func textViewDidChangeSelection(_ view: UITextView) {
            // (Only while it has the keyboard: without, its cursor is not where the user left it.)
            guard !quiet, view.isFirstResponder else { return }
            parent.hand.note(view.selectedRange)
            // A name typed out is a pill once the cursor has left its end.
            style(view)
            // (A cursor, not what is selected: a hand drawing out a selection is not pulled
            // to its end.)
            if view.selectedRange.length == 0 { (view as? ComposerTextView)?.follow() }
        }

        func textViewDidBeginEditing(_ view: UITextView) { parent.focused(true) }

        func textViewShouldEndEditing(_ view: UITextView) -> Bool {
            leaving = view.selectedRange
            return true
        }

        func textViewDidEndEditing(_ view: UITextView) {
            // Where the cursor stood as the keyboard went, whatever became of it in going.
            if let leaving { parent.hand.note(leaving) }
            leaving = nil
            parent.focused(false)
        }

        /// Colours the people named as pills, and everything else as plain writing. Left
        /// alone while a keyboard is still composing a word.
        func style(_ view: UITextView, again: Bool = false) {
            guard view.markedTextRange == nil else { return }
            let text = view.text ?? ""
            // Those chosen, and the names typed out in full that the core will make mentions
            // of when the message goes: a pill as soon as the space or the stop after one is
            // typed, the first time too.
            let caret = view.isFirstResponder && view.selectedRange.length == 0 ? view.selectedRange.location : nil
            let pills = pillsIn(text, parent.mentions, parent.members, typing: caret)
            // In the typeface chosen for conversations, in its own measures (Typefaces.swift).
            let face = Typefaces.shared.chat
            if !again, let styled, styled.text == text, styled.pills == pills, styled.face == face { return }
            styled = (text, pills, face)
            let body = UIFont.preferredFont(forTextStyle: .body, compatibleWith: view.traitCollection).pointSize
            var plain = ChatSet(face, body: body).attributes
            // In the conversation's words' colour (Palette.swift, `InChat`).
            plain[.foregroundColor] = UIColor(InChat.onSurface)
            // (What the box's height is worked out from, while it is empty too.)
            if let font = plain[.font] as? UIFont, view.font?.fontName != font.fontName || view.font?.pointSize != font.pointSize {
                view.font = font
            }
            let storage = view.textStorage
            let whole = NSRange(location: 0, length: storage.length)
            storage.beginEditing()
            storage.setAttributes(plain, range: whole)
            for range in pills where NSMaxRange(range) <= storage.length {
                storage.addAttributes([pillKey: UIColor(Theme.primary), .foregroundColor: UIColor(Theme.onPrimary)], range: range)
            }
            storage.endEditing()
            // What is typed next is plain, also right behind a pill.
            view.typingAttributes = plain
        }
    }
}

/// Where the people named in `text` are written: every place of each one's words, the longer
/// words first, as the core makes them into links when the message goes (so "@Ann Lee" is not
/// taken for "@Ann"). In the order they stand in, counted in UTF-16 units. As on Android and
/// the web (`namedIn`).
func namedIn(_ text: String, _ mentions: [Mention]) -> [NSRange] {
    let all = text as NSString
    var taken: [NSRange] = []
    for words in mentions.map(\.text).filter({ !$0.isEmpty }).uniqued().sorted(by: { $0.count > $1.count }) {
        var from = 0
        while from < all.length {
            let found = all.range(of: words, options: [], range: NSRange(location: from, length: all.length - from))
            guard found.location != NSNotFound else { break }
            if !taken.contains(where: { NSIntersectionRange($0, found).length > 0 }) { taken.append(found) }
            from = NSMaxRange(found)
        }
    }
    return taken.sorted { $0.location < $1.location }
}

/// What may stand right before a name typed out, and after it (before a space or the end).
private let openingAName: Set<Character> = ["(", "[", "{", "\"", "'", "“", "‘", "«", "¿", "<", "*", "_", "~"]
private let closingAName: Set<Character> = [",", ".", ";", ":", "!", "?", ")", "]", "}", "\"", "'", "’", "”", "»", "…", ">", "*", "_", "~"]

/// Code in what is written: blocks between ``` and words between `.
private let codeInWriting = try? NSRegularExpression(pattern: "```[\\s\\S]*?(?:```|$)|`[^`\\n]*`")

/// A name typed out in what is written that stands for someone in the room, and where it
/// stands (in UTF-16 units).
struct TypedName {
    let mention: Mention
    let range: NSRange
}

/// The names typed out with an "@" in `text` that stand for someone in the room, where they
/// stand, as the core makes them mentions when the message goes (`named_html` in the core's
/// timeline.rs): the name someone goes by ("@Tess Ray"), the first part of their ID ("@tess"),
/// both in any case where that still says who, or their whole ID. Only where it stands for
/// exactly one of the joined members and not for the user; as a word of its own; not in code.
/// Not one that ends at `typing` (where the cursor is): that is still being written, and
/// becomes a pill with the space or the stop after it. The longer ones first, as the core
/// has it ("@Ann Lee" is not "@Ann"). As on Android and the web (`typedNames`).
func typedNames(_ text: String, _ members: [Member], typing: Int? = nil) -> [TypedName] {
    guard text.contains("@"), !members.isEmpty else { return [] }
    var exact: [String: Set<String>] = [:]
    var anyCase: [String: Set<String>] = [:]
    var own: Set<String> = []
    for member in members where member.membership == .joined {
        if member.isOwn { own.insert(member.userId) }
        var ways = ["@" + localpart(member.userId)]
        if let name = member.displayName?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty {
            ways.append("@" + name)
        }
        for way in ways { anyCase[way.lowercased(), default: []].insert(member.userId) }
        for way in ways + [member.userId] { exact[way, default: []].insert(member.userId) }
    }
    // (Only those written somewhere in it: a room can have thousands of people.)
    let lower = text.lowercased()
    var ways: [(words: String, length: Int, anyCase: Bool, userId: String)] = []
    for (whose, folded) in [(exact, false), (anyCase, true)] {
        for (words, meant) in whose {
            guard meant.count == 1, let userId = meant.first, !own.contains(userId), words != "@room" else { continue }
            if (folded ? lower : text).contains(words) {
                ways.append((words, (words as NSString).length, folded, userId))
            }
        }
    }
    ways.sort { $0.length != $1.length ? $0.length > $1.length : (!$0.anyCase && $1.anyCase) }
    let all = text as NSString
    // Code is left as written, as the core leaves it.
    let code = codeInWriting?.matches(in: text, range: NSRange(location: 0, length: all.length)).map(\.range) ?? []
    var found: [TypedName] = []
    for way in ways {
        var from = 0
        while from < all.length {
            let at = all.range(of: "@", options: [], range: NSRange(location: from, length: all.length - from)).location
            guard at != NSNotFound else { break }
            from = at + 1
            guard at + way.length <= all.length else { continue }
            let range = NSRange(location: at, length: way.length)
            let written = all.substring(with: range)
            guard (way.anyCase ? written.lowercased() : written) == way.words,
                  NSMaxRange(range) != typing,
                  standsAlone(all, range),
                  !code.contains(where: { $0.location <= at && NSMaxRange(range) <= NSMaxRange($0) }),
                  !found.contains(where: { NSIntersectionRange($0.range, range).length > 0 })
            else { continue }
            found.append(TypedName(mention: Mention(userId: way.userId, text: written), range: range))
        }
    }
    return found.sorted { $0.range.location < $1.range.location }
}

/// Whether what stands at `range` in `all` is a word of its own (`stands_alone` in the core).
private func standsAlone(_ all: NSString, _ range: NSRange) -> Bool {
    let letter = { (at: Int) in all.substring(with: NSRange(location: at, length: 1)).first }
    if range.location > 0 {
        guard let before = letter(range.location - 1), before.isWhitespace || openingAName.contains(before) else { return false }
    }
    var after = NSMaxRange(range)
    while after < all.length, let next = letter(after), closingAName.contains(next) { after += 1 }
    return after == all.length || letter(after)?.isWhitespace == true
}

/// Where the people named in what is written stand, for their pills: those chosen (`namedIn`),
/// and the names typed out in full (`typedNames`) where no chosen one is.
func pillsIn(_ text: String, _ mentions: [Mention], _ members: [Member], typing: Int?) -> [NSRange] {
    let chosen = namedIn(text, mentions)
    let typed = typedNames(text, members, typing: typing).map(\.range)
        .filter { one in !chosen.contains { NSIntersectionRange($0, one).length > 0 } }
    return (chosen + typed).sorted { $0.location < $1.location }
}

/// Draws a pill's ground behind whatever is marked as one: a rounded shape for each line a
/// name stands on, reaching a little past its words.
private final class PillLayoutManager: NSLayoutManager {
    override func drawBackground(forGlyphRange glyphsToShow: NSRange, at origin: CGPoint) {
        super.drawBackground(forGlyphRange: glyphsToShow, at: origin)
        guard let storage = textStorage else { return }
        let shown = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)
        storage.enumerateAttribute(pillKey, in: shown) { value, range, _ in
            guard let colour = value as? UIColor else { return }
            let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            enumerateLineFragments(forGlyphRange: glyphs) { _, _, container, lineGlyphs, _ in
                let part = NSIntersectionRange(glyphs, lineGlyphs)
                guard part.length > 0 else { return }
                let box = self.boundingRect(forGlyphRange: part, in: container)
                    .offsetBy(dx: origin.x, dy: origin.y).insetBy(dx: -3, dy: 1)
                colour.setFill()
                UIBezierPath(roundedRect: box, cornerRadius: box.height / 2).fill()
            }
        }
    }
}

/// iOS's text view, which also takes pictures: one that is pasted in, and what a keyboard
/// hands over that is not writing (a GIF, a sticker, a picture from its clipboard).
final class ComposerTextView: UITextView {
    var handed: (([NSItemProvider]) -> Void)?
    /// The hold on it, which may have asked for the keyboard before the box was on the screen.
    fileprivate weak var hand: ComposerHand?

    /// Whether the box is coming back into view, the way back to its conversation not over yet.
    private var returning = false

    /// Whether it has been on the screen before.
    private var shown = false

    /// Keeps the room about words `words` high that the box has about them: 12 points over and
    /// under, or more, to be as high as the buttons beside it (`composerButtonSide`), its words
    /// in the middle; on the screen's pixels, where SwiftUI put a view only as high as the
    /// words. Says how high the view is then.
    func hold(_ words: CGFloat) -> CGFloat {
        let height = Self.height(of: words)
        let scale = traitCollection.displayScale
        let top = scale > 0 ? ((height - words) / 2 * scale).rounded() / scale : (height - words) / 2
        let room = UIEdgeInsets(top: top, left: 0, bottom: height - words - top, right: 0)
        if textContainerInset != room {
            textContainerInset = room
            verticalScrollIndicatorInsets = room
        }
        hand?.place(top)
        return height
    }

    /// How high the view is about words `words` high (`hold`).
    static func height(of words: CGFloat) -> CGFloat {
        max(composerButtonSide, words + 2 * Space.m)
    }

    /// How high its words are at its width (`wanted`), and how high it lets them be before
    /// they scroll (`shown`: up to the box's most lines), without the room about them. Told
    /// by ComposerBox's `sizeThatFits`.
    var words: (wanted: CGFloat, shown: CGFloat) = (0, 0) {
        didSet { if words != oldValue { setNeedsLayout() } }
    }

    /// Whether the cursor is to be brought into view at the next layout (`showCursor`).
    private var following = false

    /// How high it was laid out last.
    private var laidHigh: CGFloat = 0

    /// Has the cursor brought into view once the box is laid out again: what is written
    /// changed, the cursor moved, or the box began to scroll.
    func follow() {
        following = true
        setNeedsLayout()
    }

    /// Scrolls words that scroll so that the line the cursor stands on is whole in the room
    /// they are drawn in, not under the room kept over and under them (`hold`), where they
    /// are cut off. UIKit's own scrolling to the cursor brings it no further than the view's
    /// edge: as a long message wrapped onto a new line, from the seventh on, that line stood
    /// under the room at the box's foot, only the top of its letters showing (a report from
    /// a tester, December 2026; ComposerTests).
    private func showCursor() {
        guard isScrollEnabled, let end = selectedTextRange?.end else { return }
        let cursor = caretRect(for: end)
        guard cursor.height > 0, cursor.minY.isFinite, cursor.maxY.isFinite else { return }
        let room = textContainerInset
        // (Down to it where it stands under the room at the foot, up to it over the top's.)
        var top = max(contentOffset.y, cursor.maxY + room.bottom - bounds.height)
        top = max(0, min(top, cursor.minY - room.top))
        if top != contentOffset.y { setContentOffset(CGPoint(x: contentOffset.x, y: top), animated: false) }
    }

    override func layoutSubviews() {
        // The room about its words, kept at the height it was given: lower than its words,
        // under the people offered for a name, fewer of them show. Words past what shows
        // scroll, the line being written kept in view as they begin to and as the room changes.
        // (Not while its words are being changed, as below: once that is through.)
        if bounds.height > 0, words.shown > 0, !textStorage.editedMask.isEmpty {
            DispatchQueue.main.async { [weak self] in self?.setNeedsLayout() }
        } else if bounds.height > 0, words.shown > 0 {
            let shown = min(words.shown, bounds.height - 2 * Space.m)
            _ = hold(shown)
            let scrolls = words.wanted > shown + 0.5
            if isScrollEnabled != scrolls {
                isScrollEnabled = scrolls
                // (The line that made it scroll, in view: it was typed before the view scrolled.)
                if scrolls { following = true }
            } else if scrolls, abs(bounds.height - laidHigh) > 0.5 {
                following = true
            }
            laidHigh = bounds.height
        }
        super.layoutSubviews()
        if following {
            // (Not while its words are being changed: they are laid out once that is through.)
            if textStorage.editedMask.isEmpty {
                following = false
                showCursor()
            } else {
                DispatchQueue.main.async { [weak self] in self?.setNeedsLayout() }
            }
        }
        // Words that scroll are cut off where the room about them begins: never drawn nearer
        // the box's edge than words that stand still, as when the view was only as high as
        // its words.
        guard isScrollEnabled else {
            if layer.mask != nil { layer.mask = nil }
            return
        }
        let mask = layer.mask ?? CALayer()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        mask.backgroundColor = UIColor.black.cgColor
        mask.frame = bounds.inset(by: UIEdgeInsets(top: textContainerInset.top, left: 0, bottom: textContainerInset.bottom, right: 0))
        CATransaction.commit()
        if layer.mask !== mask { layer.mask = mask }
    }

    // A box that had the keyboard when something was opened over its conversation is given
    // it back by iOS as the conversation comes back (UINavigationController restores it), and
    // SwiftUI does not make room for a keyboard that comes in the middle of that: it lay over
    // the box and whatever stood above it, the bar that tells of a changed identity too. As on
    // Android, and as the box was when it was SwiftUI's field, the keyboard comes back only
    // when the box is touched again.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard window != nil else { return }
        // Asked for the keyboard before it was on the screen: it takes it now (`ComposerHand.focus`).
        if let hand, hand.focusing {
            hand.focusing = false
            DispatchQueue.main.async { [weak self] in _ = self?.becomeFirstResponder() }
        }
        defer { shown = true }
        guard shown, let coming = hostingController?.transitionCoordinator else { return }
        // (Until it is over; where that cannot be heard of, not at all.)
        returning = true
        if !coming.animate(alongsideTransition: nil, completion: { [weak self] _ in self?.returning = false }) {
            returning = false
        }
    }

    override func becomeFirstResponder() -> Bool {
        returning ? false : super.becomeFirstResponder()
    }

    /// The view controller the box is shown in.
    private var hostingController: UIViewController? {
        var next = self.next
        while let responder = next {
            if let controller = responder as? UIViewController { return controller }
            next = responder.next
        }
        return nil
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        // (Any kind of picture: `hasImages` knows the older kinds only, and not HEIC. What
        // kinds there are can be asked without iOS asking the user.)
        if action == #selector(paste(_:)),
           UIPasteboard.general.types.contains(where: { UTType($0)?.conforms(to: .image) == true }) {
            return true
        }
        return super.canPerformAction(action, withSender: sender)
    }

    override func paste(_ sender: Any?) {
        if take(UIPasteboard.general.itemProviders) { return }
        super.paste(sender)
    }

    override func canPaste(_ itemProviders: [NSItemProvider]) -> Bool {
        itemProviders.contains(where: Self.isPicture) || super.canPaste(itemProviders)
    }

    override func paste(itemProviders: [NSItemProvider]) {
        if take(itemProviders) { return }
        super.paste(itemProviders: itemProviders)
    }

    /// Hands on the pictures among `providers`, and says whether there were any.
    private func take(_ providers: [NSItemProvider]) -> Bool {
        let pictures = providers.filter(Self.isPicture)
        guard !pictures.isEmpty else { return false }
        handed?(pictures)
        return true
    }

    /// A picture, and not writing that also comes as one (a table's cells, say).
    private static func isPicture(_ provider: NSItemProvider) -> Bool {
        provider.hasItemConformingToTypeIdentifier(UTType.image.identifier)
            && !provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier)
    }
}

/// Reads a picture that was pasted in or handed over by the keyboard, to go with the next
/// message: a GIF as the GIF it is, anything else as the first kind of picture it comes as.
@MainActor func readPicked(_ provider: NSItemProvider) async throws -> Picked {
    let kinds = provider.registeredTypeIdentifiers.compactMap { UTType($0) }.filter { $0.conforms(to: .image) }
    guard let kind = kinds.first(where: { $0.conforms(to: .gif) }) ?? kinds.first else { throw NotRead() }
    let data: Data? = await withCheckedContinuation { continuation in
        _ = provider.loadDataRepresentation(forTypeIdentifier: kind.identifier) { data, _ in
            continuation.resume(returning: data)
        }
    }
    guard let data, !data.isEmpty else { throw NotRead() }
    return try await attachment(named: pictureName(kind.preferredFilenameExtension ?? "png"), data: data, type: kind)
}
