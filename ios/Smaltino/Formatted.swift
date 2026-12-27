import SwiftUI

/// Someone a mention names, as the room knows them now.
struct Named {
    let name: String
    let avatarUrl: String?
}

/// The made-up address that stands for something its writer hid, before its number in the
/// message: a touch on it shows what is hidden.
let hiddenScheme = "smaltino-hidden"

/// The address that shows what is hidden, by its number in the message, when touched.
func hiddenAddress(_ number: Int) -> URL? { URL(string: "\(hiddenScheme):\(number)") }

/// Marks each run of what the writer hid and is still covered with its number in the message,
/// the first 0: its words are drawn in the colour of their cover, as long as they are, and are
/// not read out (`heard`); a touch shows them (`hiddenScheme`), and so does an action that
/// VoiceOver offers (MessageWords.swift). As on the web (MessageText.tsx, `COVERED`) and
/// Android (Formatted.kt, `COVERED`).
enum CoveredKey: AttributedStringKey {
    typealias Value = Int
    static let name = "smaltino.covered"
}

/// How words are read out: with "hidden text" in place of each thing in them that is still
/// covered (`CoveredKey`), and without the room inside the ends of a piece of code.
func heard(_ words: AttributedString) -> String {
    var said = ""
    var last: Int?
    for run in words.runs {
        if let number = run[CoveredKey.self] {
            // (Once for each, however many runs its words are in.)
            if number != last { said += t("hidden text") }
            last = number
        } else if run[InlineCodeKey.self]?.edge != true {
            said += String(words[run.range].characters)
        }
    }
    return said
}

/// What is still covered in a message's words (in quotes, code and tables too), each by its
/// number, in order (`CoveredKey`).
func covered(_ parts: [SpacedPart]) -> [Int] {
    func numbers(_ words: AttributedString) -> [Int] { words.runs.compactMap { $0[CoveredKey.self] } }
    return parts.flatMap { spaced -> [Int] in
        switch spaced.part {
        case let .words(said), let .code(said): numbers(said)
        case let .quote(inner): covered(inner)
        case let .table(table): table.rows.flatMap { row in row.flatMap { cell in numbers(cell.words) } }
        }
    }.uniqued()
}

/// The made-up address of a piece of code among words, before its words (percent-encoded): a
/// touch on it copies them (MessageWords.swift). Code among words copies itself: a button beside each piece would not fit in a sentence. A long press on it is
/// the message's, as anywhere on it; one in a link stays a link. As on the web
/// (MessageText.tsx, `INLINE_CODE`) and Android (Formatted.kt, `INLINE`). Only from iOS 18
/// on, where the app draws the words itself (`InlineCodeGrounds`): iOS draws a link in the
/// accent colour, and the app draws this one in the words' own. Before that the piece is
/// copied by its action alone, which VoiceOver offers on every version (`CodeCopiesKey`).
let codeScheme = "smaltino-code"

/// The address that copies `code` when touched (`codeScheme`).
func codeAddress(_ code: String) -> URL? {
    code.addingPercentEncoding(withAllowedCharacters: .alphanumerics).flatMap { URL(string: "\(codeScheme):\($0)") }
}

/// The words a touch on `url` copies, if it is the address of a piece of code (`codeAddress`).
func codeCopied(by url: URL) -> String? {
    guard url.scheme == codeScheme else { return nil }
    return String(url.absoluteString.dropFirst(codeScheme.count + 1)).removingPercentEncoding
}

/// Marks each run of a piece of code among words that copies itself with the words it copies,
/// as its writer wrote them: by a touch (`codeScheme`), and by an action that VoiceOver offers
/// (MessageWords.swift). None on a piece in a link, which stays a link.
enum CodeCopiesKey: AttributedStringKey {
    typealias Value = String
    static let name = "smaltino.copies"
}

/// The pieces of code among a message's words (in quotes and tables too) that copy
/// themselves, each by the words it copies, in order (`CodeCopiesKey`).
func copiedCode(_ parts: [SpacedPart]) -> [String] {
    func pieces(_ words: AttributedString) -> [String] {
        var found: [(span: Int, words: String)] = []
        for run in words.runs {
            guard let copies = run[CodeCopiesKey.self], let span = run[InlineCodeKey.self]?.span else { continue }
            if found.last?.span != span { found.append((span, copies)) }
        }
        return found.map(\.words)
    }
    return parts.flatMap { spaced -> [String] in
        switch spaced.part {
        case let .words(said): pieces(said)
        case .code: []
        case let .quote(inner): copiedCode(inner)
        case let .table(table): table.rows.flatMap { row in row.flatMap { cell in pieces(cell.words) } }
        }
    }
}

/// Whether a message's words hold a block of code (in a quote too).
func holdsCodeBlock(_ parts: [SpacedPart]) -> Bool {
    parts.contains { spaced in
        switch spaced.part {
        case .code: true
        case let .quote(inner): holdsCodeBlock(inner)
        case .words, .table: false
        }
    }
}

/// A link that names someone rather than leading somewhere.
private let mentionPrefix = "https://matrix.to/#/@"

/// Who a mention's address names: what follows "#/", up to anything after the ID. (Split before
/// it is decoded: an escaped slash is part of the ID.)
func personIn(_ address: String) -> String {
    let id = String(address.dropFirst("https://matrix.to/#/".count).prefix { $0 != "?" && $0 != "/" })
    return id.removingPercentEncoding ?? id
}

/// The formatting a message has, if any.
func formattedOf(_ body: EventBody) -> String? {
    switch body {
    case let .text(_, html), let .notice(_, html), let .emote(_, html), let .gallery(_, html, _),
         let .media(_, _, html, _, _, _, _, _, _, _, _, _, _): html
    default: nil
    }
}

/// The words of a message as they are to be shown: with the sender's formatting, if there is
/// any, and with addresses that can be followed. The core has cleaned the formatting of
/// anything that does more than format. A mention of someone in the room (`people`) names them
/// as they go by there now, as in Element, and stands out, the more so when it names `me`.
/// What the writer hid is covered, unless its number is among `shown`. In parts: words, and
/// the blocks of code and quotes among them, which are drawn each in a look of its own
/// (MessageWords.swift). `size` is how large the words are drawn, in points: code is 0.9 of it.
/// Where the message is for everyone in the room (the core says so, `namesRoom`), "@room" in it
/// is a mention, as a person's name is.
func formatted(_ body: EventBody, people: [String: Named], me: String, shown: Set<Int>, size: CGFloat, namesRoom: Bool = false) -> [SpacedPart] {
    let parts = wordsOf(body, people: people, me: me, shown: shown, size: size)
    return namesRoom ? parts.map(withRoom) : parts
}

/// "@room" by itself among words, as the core knows a name written there (`stands_alone`,
/// timeline.rs).
private let roomAmongWords = try? NSRegularExpression(
    pattern: #"(?<![^\s(\[{"'“‘«¿])@room(?=[,.;:!?)\]}"'’”»…]*(?:\s|$))"#)

/// A part with "@room" in its words as the mention it is, drawn as a pill (`drawnWords`).
private func withRoom(_ spaced: SpacedPart) -> SpacedPart {
    let part: WordsPart = switch spaced.part {
    case let .words(words): .words(withRoom(words))
    case .code: spaced.part
    case let .quote(inner): .quote(inner.map(withRoom))
    case let .table(table):
        .table(MessageTable(rows: table.rows.map { $0.map { TableCell(words: withRoom($0.words), heading: $0.heading, align: $0.align) } }))
    }
    return SpacedPart(above: spaced.above, part: part)
}

/// (Not in a link, in code, in someone's name, or under a cover.)
private func withRoom(_ words: AttributedString) -> AttributedString {
    let text = String(words.characters)
    guard text.contains("@room"), let roomAmongWords else { return words }
    var named = words
    for match in roomAmongWords.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
        guard let range = Range(match.range, in: text),
              let from = AttributedString.Index(range.lowerBound, within: named),
              let to = AttributedString.Index(range.upperBound, within: named) else { continue }
        let plain = named[from..<to].runs.allSatisfy {
            $0.link == nil && $0[InlineCodeKey.self] == nil && $0[CoveredKey.self] == nil && $0[InlinePictureKey.self] == nil
        }
        guard plain else { continue }
        var looks = AttributeContainer()
        looks.backgroundColor = Theme.primary
        looks.foregroundColor = Theme.onPrimary
        looks.inlinePresentationIntent = .stronglyEmphasized
        looks[InlinePictureKey.self] = .room
        named[from..<to].mergeAttributes(looks)
    }
    return named
}

/// `formatted`, but for a mention of the whole room.
private func wordsOf(_ body: EventBody, people: [String: Named], me: String, shown: Set<Int>, size: CGFloat) -> [SpacedPart] {
    // (The words under a file are drawn as a message's are: a name in them is a pill.)
    let (text, html) = (messageText(body).text, formattedOf(body))
    let plain = [SpacedPart(above: 0, part: .words(linked(text)))]
    guard let html else { return plain }
    var reading = Formatting(people: people, me: me, shown: shown, size: size)
    reading.read(html)
    let parts = reading.finished()
    // Formatting that came to nothing leaves the plain words.
    return parts.isEmpty ? plain : parts
}

/// The words of a block of code, to be copied: as its writer wrote them, without the line
/// breaks before and after them. As on the web (MessageText.tsx, `codeOf`) and Android
/// (Formatted.kt, `codeOf`).
func codeText(_ code: AttributedString) -> String {
    String(code.characters).trimmingCharacters(in: .newlines)
}

/// The blocks of code in a message's words (in quotes too), each as `codeText` has it.
func codeBlocks(_ body: EventBody) -> [String] {
    func blocks(_ parts: [SpacedPart]) -> [String] {
        parts.flatMap { spaced -> [String] in
            switch spaced.part {
            case .words: []
            case let .code(code): [codeText(code)]
            case let .quote(inner): blocks(inner)
            // (Code in a table's cell is code in each of its lines, as on Android.)
            case .table: []
            }
        }
    }
    return blocks(formatted(body, people: [:], me: "", shown: [], size: 17))
}

/// A part of a message's words that stands by itself in a look of its own, as on the web
/// (styles.css, `.formatted`): words (paragraphs, lists, headings: what one Text lays out),
/// a block of code on a rounded ground, a quote behind a bar, which holds parts of its own,
/// or a table, drawn as a grid (MessageTable.swift).
indirect enum WordsPart {
    case words(AttributedString)
    case code(AttributedString)
    case quote([SpacedPart])
    case table(MessageTable)
}

/// A table among a message's words: its rows of cells, as its writer wrote them.
struct MessageTable {
    let rows: [[TableCell]]
}

/// A cell of a table: its words with their formatting (a heading's in bold, as on the web),
/// whether it is a heading, and how its words stand: as its writer aligned them, else at
/// the start, a heading's in the middle, as a browser has them.
struct TableCell {
    let words: AttributedString
    let heading: Bool
    let align: TextAlignment
}

/// A part, and the room above it: the distance it keeps from the part before it, in points
/// (none above the first).
struct SpacedPart {
    let above: CGFloat
    let part: WordsPart
}

/// Marks a piece of code among words (HTML's `code` outside a block of code), which is drawn
/// on a rounded ground of its own: which piece of the message it is (`span`), and whether
/// this is the room at either end of it (`edge`), inside its ground, before and after it.
struct InlineCode: Hashable {
    let span: Int
    let edge: Bool
}

enum InlineCodeKey: AttributedStringKey {
    typealias Value = InlineCode
    static let name = "smaltino.code"
}

/// A picture that stands among the words of a message: an emoji of the sender's own, by its
/// address, or the pill of someone a mention names (their picture and the words it names
/// them by; whether it names the reader), or that of everyone in the room.
enum InlinePicture: Hashable {
    case room
    case emoji(String)
    case pill(String, words: String, mine: Bool)
}

/// Marks the words a picture is to be drawn in place of.
enum InlinePictureKey: AttributedStringKey {
    typealias Value = InlinePicture
    static let name = "smaltino.picture"
}

/// The pictures that stand among words, each made ready at the size of the words it stands
/// among, once: whatever drew words without one is drawn again when it is there.
@Observable @MainActor
final class InlinePictures {
    static let shared = InlinePictures()

    private var ready: [String: UIImage] = [:]
    @ObservationIgnored private var asked: Set<String> = []

    /// The picture for `key`, if it is ready; else `make` is set to making it.
    fileprivate func picture(_ key: String, make: @escaping @MainActor () async -> UIImage?) -> UIImage? {
        if let made = ready[key] { return made }
        if asked.insert(key).inserted {
            Task {
                if let made = await make() {
                    ready[key] = made
                } else {
                    // Asked for again another time: it may only have failed to come.
                    asked.remove(key)
                }
            }
        }
        return nil
    }
}

/// An emoji of someone's own as it stands among words `size` points large: 1.4 times as
/// high, as on Android and the web. Its picture is decoded no larger than it can be drawn
/// (three times as wide as high, at most): whoever sent it chose its picture.
@MainActor private func emojiPicture(_ address: String, session: Session, size: CGFloat) -> (image: UIImage, drop: CGFloat)? {
    let font = UIFont.systemFont(ofSize: size)
    let high = (size * 1.4).rounded()
    let pixels = Int((high * 3 * UIScreen.main.scale).rounded(.up))
    let made = InlinePictures.shared.picture("emoji \(address) \(Int(high))") {
        guard let whole = await session.picture(mediaSource(address), atMost: pixels), whole.size.height > 0 else { return nil }
        #if DEBUG
        ToldForTests.emojiPixels = max(ToldForTests.emojiPixels, Int(max(whole.size.width * whole.scale, whole.size.height * whole.scale)))
        #endif
        let wide = min(high * whole.size.width / whole.size.height, high * 3)
        return UIGraphicsImageRenderer(size: CGSize(width: wide, height: high)).image { _ in
            whole.draw(in: CGRect(x: 0, y: 0, width: wide, height: high))
        }
    }
    // Its middle level with the middle of the letters.
    return made.map { ($0, (font.capHeight - high) / 2) }
}

/// A mention as a pill, as on the web and Android: the person's picture at its start, near
/// its edge, then the words it names them by, in bold, on the theme's colour at full strength
/// (its error colour when it names the reader), with round ends. Drawn whole as one picture
/// among the words, as high as a line of them reaches from its lowest letters to its highest, and
/// lowered by as much as they go below the line, so that the line keeps its height. Of the whole
/// room (no `userId`), the words alone. (SwiftUI draws the text background as a rectangle and leaves out inline images) `dark` is the look it is drawn for: its colours are in it.
@MainActor private func pillPicture(_ userId: String?, words: String, mine: Bool, who: Named?, session: Session,
                                    size: CGFloat, dark: Bool) -> (image: UIImage, drop: CGFloat)? {
    // In the typeface chosen for conversations, at the size its words are drawn (Typefaces.swift).
    let typeface = Typefaces.shared.chat
    let set = ChatSet(typeface, body: size)
    let plain = typeface.uiFont(size: set.size)
    let bold = plain.fontDescriptor.withSymbolicTraits(.traitBold).map { UIFont(descriptor: $0, size: set.size) }
        ?? UIFont.boldSystemFont(ofSize: set.size)
    let high = ceil(plain.ascender - plain.descender)
    let address = who?.avatarUrl
    let key = "pill \(userId ?? "@room") \(address ?? "") \(words) \(mine) \(Int(high)) \(dark) \(plain.fontName)"
    let made = InlinePictures.shared.picture(key) {
        let looks = UITraitCollection(userInterfaceStyle: dark ? .dark : .light)
        // On the theme's error colour where it names the reader, else on its primary; the
        // words in the colour that goes on each (Android's Formatted.kt).
        let ground = UIColor(mine ? Theme.error : Theme.primary).resolvedColor(with: looks)
        let ink = UIColor(mine ? Theme.onError : Theme.onPrimary).resolvedColor(with: looks)
        // The picture a point inside the pill's edge, round; the words after a third of a
        // letter's width, and as much again after them as before the picture (the web's
        // 0.45 em on each side, less the picture's 0.3 em into it).
        let round = userId == nil ? 0 : high - 2
        let edge = (high - round) / 2
        let gap = (set.size * 0.3).rounded()
        let after = (set.size * 0.45).rounded()
        let before = userId == nil ? after : edge + round + gap
        let drawn = NSAttributedString(string: words, attributes: [.font: bold, .foregroundColor: ink])
        // A very long name is cut short rather than running past the message.
        let wide = min(ceil(drawn.size().width), 260)
        var face: UIImage?
        if let address { face = await session.avatar(address, size: round) }
        let bounds = CGSize(width: before + wide + after, height: high)
        let format = UIGraphicsImageRendererFormat.preferred()
        format.opaque = false
        return UIGraphicsImageRenderer(size: bounds, format: format).image { context in
            ground.setFill()
            UIBezierPath(roundedRect: CGRect(origin: .zero, size: bounds), cornerRadius: high / 2).fill()
            let circle = CGRect(x: edge, y: edge, width: round, height: round)
            context.cgContext.saveGState()
            UIBezierPath(ovalIn: circle).addClip()
            if let face {
                // Filled by the picture, whatever its shape.
                let scale = max(round / max(face.size.width, 1), round / max(face.size.height, 1))
                let (across, tall) = (face.size.width * scale, face.size.height * scale)
                face.draw(in: CGRect(x: circle.midX - across / 2, y: circle.midY - tall / 2, width: across, height: tall))
            } else if let userId {
                // No picture: their initial in their colour, on a lighter ground of it, as everywhere.
                let hue = Hue.of(userId)
                UIColor(hue.ground).resolvedColor(with: looks).setFill()
                context.fill(circle)
                let letter = NSAttributedString(string: initial(of: who?.name ?? localpart(userId)), attributes: [
                    .font: UIFont.systemFont(ofSize: round * 0.55, weight: .semibold),
                    .foregroundColor: UIColor(hue.ink).resolvedColor(with: looks),
                ])
                let room = letter.size()
                letter.draw(at: CGPoint(x: circle.midX - room.width / 2, y: circle.midY - room.height / 2))
            }
            context.cgContext.restoreGState()
            // The words on the line the message's words stand on: as far below the top as
            // the letters reach above it.
            let line = CGRect(x: before, y: plain.ascender - bold.ascender, width: wide, height: high)
            drawn.draw(with: line, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], context: nil)
        }
    }
    // Its foot where the lowest letters reach.
    return made.map { ($0, plain.descender) }
}


/// Words of a message as they are drawn (a part of them: `formatted`, MessageWords.swift):
/// with the pictures that stand among them, each in the place of the words that stand for it
/// until it is there (an emoji of the sender's own, and the picture of someone named), and
/// code among them marked for the ground drawn behind it (`InlineCodeGrounds`). `size` is how
/// large the words are, in points. `before` stands before them (the sender's name, for
/// "/me"), `after` after them (the room for a message's time, MessageView): in the one Text,
/// which is read out as the words alone. (A Text that says how it is read out loses that when
/// another is added to it: the words of a pill went unsaid.)
@MainActor func drawnWords(_ words: AttributedString, session: Session, people: RoomPeople, size: CGFloat,
                           dark: Bool, before: String = "", after: Text? = nil) -> Text {
    let marked = words.runs.contains { $0[InlinePictureKey.self] != nil || $0[InlineCodeKey.self] != nil }
    // What is read out: not what is covered, nor the room inside the ends of a piece of code.
    let said = before + heard(words)
    guard marked else {
        let drawn = Text(before) + Text(words)
        guard after != nil || words.runs.contains(where: { $0[CoveredKey.self] != nil }) else { return drawn }
        // (Read out without the room after them, which is no words.)
        return (drawn + (after ?? Text(""))).accessibilityLabel(Text(said))
    }
    var drawn = Text(before)
    // What stands between two pictures goes in whole: a run is not a word.
    var pending = AttributedString()
    for run in words.runs {
        var part = AttributedString(words[run.range])
        let code = run[InlineCodeKey.self]
        let picture: (image: UIImage, drop: CGFloat)? = switch run[InlinePictureKey.self] {
        case let .emoji(address): emojiPicture(address, session: session, size: size)
        case .room: pillPicture(nil, words: "@room", mine: false, who: nil, session: session, size: size, dark: dark)
        case let .pill(userId, named, mine):
            pillPicture(userId, words: named, mine: mine, who: people.byId[userId], session: session, size: size, dark: dark)
        case nil: nil
        }
        if let picture {
            drawn = drawn + Text(pending)
            pending = AttributedString()
            drawn = drawn + Text(Image(uiImage: picture.image)).baselineOffset(picture.drop)
            continue
        }
        if let code {
            if #available(iOS 18, *) {
                drawn = drawn + Text(pending)
                pending = AttributedString()
                // (One that copies itself is a link, which is drawn in the words' colour, or
                // the one its writer gave it, rather than iOS's accent: `InlineCodeRenderer`.)
                let ink: Color? = run.foregroundColor
                let mark = InlineCodeMark(code: code, copies: run.link?.scheme == codeScheme, ink: ink)
                drawn = drawn + Text(part).customAttribute(mark)
                continue
            }
            // (Before iOS 18 a Text cannot be drawn by the app: the ground is square there.)
            part.backgroundColor = InChat.outlineVariant
        }
        pending.append(part)
    }
    // Read out as the words are without their pictures: an emoji of someone's own by its
    // name, and a pill by the words it names the person by. (What comes after them is room
    // for the time, which is read out by itself.)
    return (drawn + Text(pending) + (after ?? Text(""))).accessibilityLabel(Text(said))
}

/// Whether a message's formatting names someone: the room's people are wanted then.
func namesSomeone(_ body: EventBody) -> Bool {
    switch body {
    case let .text(_, html), let .notice(_, html), let .emote(_, html), let .gallery(_, html, _),
         let .media(_, _, html, _, _, _, _, _, _, _, _, _, _):
        html?.contains(mentionPrefix) == true
    default: false
    }
}

/// A reading of the formatting the core hands on (HTML as the Matrix specification allows it,
/// written out again by the core's cleaner: every tag closed, every attribute quoted) into
/// words with their looks.
private struct Formatting {
    let people: [String: Named]
    let me: String
    let shown: Set<Int>

    /// The part being written: words, or a block of code (`codeAt`).
    private var out = AttributedString()
    /// The room above the part being written, once something is written in it.
    private var outAbove: CGFloat?
    /// Where the block of code being written began among the open elements, if one is.
    private var codeAt: Int?
    /// The parts written of the message (the first), and of each quote open in it, innermost
    /// last: with where each quote began among the open elements, and the room above it.
    private var levels: [(parts: [SpacedPart], openAt: Int, above: CGFloat)] = [([], -1, 0)]
    /// How many pieces of code among words were begun; whether the room before the one open
    /// now was written.
    private var codeSpans = 0
    private var codeBegun = false
    /// The words of the piece of code among words open now, as its writer wrote them (white
    /// space and all), to be copied (`CodeCopiesKey`).
    private var codeWords = ""
    /// Code's letters: of a fixed width, 0.9 of the size of the words, as on the web.
    private let codeFont: Font
    /// The elements open now, innermost last, with their attributes.
    private var open: [(name: String, attributes: [String: String])] = []
    /// The lists open now: whether each is numbered, its next number, and whether it has a
    /// thing in it yet.
    private var lists: [(numbered: Bool, next: Int, begun: Bool)] = []
    /// The room to leave above what is written next, in points: what stands by itself (a
    /// paragraph, a list, a quote, a block of code, a table) keeps the distance from what
    /// follows it that Element has, 16 points at the usual size of text, and the things of
    /// a list a quarter of that from each other; as on the web (styles.css, `.formatted`).
    /// Left only once something does follow: there is none under the last.
    private var room = 0.0
    /// The distance under what stands by itself, for the size of text the device has.
    private let under = UIFont.preferredFont(forTextStyle: .body).pointSize * 16 / 17
    /// The room left between lines in the typeface chosen for conversations, at that size.
    private let between = ChatSet(Typefaces.shared.chat, body: UIFont.preferredFont(forTextStyle: .body).pointSize).between
    /// The table being written, if one is: where it began among the open elements, the room
    /// above it, and its rows so far. And the cell being written in it: where that began, and
    /// what it is. (A table in a cell is written out as lines in it, as before: a row's
    /// cells set apart by a dot.)
    private var table: (openAt: Int, above: CGFloat, rows: [[TableCell]])?
    private var cell: (openAt: Int, heading: Bool, align: TextAlignment)?
    /// Where the words over a table (its caption) began among the open elements, while they are written.
    private var captionAt: Int?
    /// How many hidden parts came before.
    private var hidden = 0
    /// The words of a mention, while its link is open.
    private var mention: (who: String, words: String)?

    init(people: [String: Named], me: String, shown: Set<Int>, size: CGFloat) {
        self.people = people
        self.me = me
        self.shown = shown
        codeFont = .system(size: size * 0.9, design: .monospaced)
    }

    mutating func read(_ html: String) {
        var rest = Substring(html)
        while !rest.isEmpty {
            if rest.first == "<", let end = rest.firstIndex(of: ">") {
                tag(rest[rest.index(after: rest.startIndex)..<end])
                rest = rest[rest.index(after: end)...]
            } else {
                let end = rest.dropFirst().firstIndex(of: "<") ?? rest.endIndex
                words(entitiesRead(String(rest[..<end])))
                rest = rest[end...]
            }
        }
    }

    /// The parts written, each without the empty lines at its end that paragraphs leave.
    mutating func finished() -> [SpacedPart] {
        endTable()
        flush()
        codeAt = nil
        while levels.count > 1 { endQuote() }
        return levels[0].parts
    }

    // MARK: Parts

    /// Puts what was written of the part being written with the parts before it, and begins
    /// another.
    private mutating func flush() {
        var done = out
        let above = outAbove ?? 0
        out = AttributedString()
        outAbove = nil
        // (The room inside the end of a piece of code is kept.)
        while let last = done.characters.last, last.isWhitespace, last != "\u{00A0}" {
            done.characters.removeLast()
        }
        guard !done.characters.isEmpty else { return }
        levels[levels.count - 1].parts.append(SpacedPart(above: above, part: codeAt != nil ? .code(done) : .words(done)))
    }

    /// A quote begins: the room asked for above it is between it and what came before.
    private mutating func beginQuote() {
        flush()
        let above = levels[levels.count - 1].parts.isEmpty ? 0 : room
        room = 0
        levels.append(([], open.count, above))
    }

    /// The innermost quote ends: it is one part of what holds it.
    private mutating func endQuote() {
        flush()
        let quote = levels.removeLast()
        if !quote.parts.isEmpty {
            levels[levels.count - 1].parts.append(SpacedPart(above: quote.above, part: .quote(quote.parts)))
        }
        room = max(room, under)
    }

    /// A cell of the table begins: its words are written by themselves, without the room
    /// between parts.
    private mutating func beginCell(_ name: String, _ attributes: [String: String]) {
        if table!.rows.isEmpty { table!.rows.append([]) }
        let heading = name == "th" || open.contains { $0.name == "thead" }
        // As the core hands it on (`align`), or as a style says it.
        let said = attributes["align"] ?? attributes["style"]?.firstMatch(of: #/text-align:\s*(\w+)/#).map { String($0.1) }
        let align: TextAlignment = switch said?.lowercased() ?? "" {
        case "left": .leading
        case "center": .center
        case "right": .trailing
        default: heading ? .center : .leading
        }
        cell = (open.count, heading, align)
        out = AttributedString()
        outAbove = 0
        room = 0
    }

    /// The cell being written ends: its words, without the empty lines at their end, are
    /// the next of its row.
    private mutating func endCell() {
        guard let done = cell else { return }
        cell = nil
        var words = out
        while let last = words.characters.last, last.isWhitespace, last != "\u{00A0}" {
            words.characters.removeLast()
        }
        out = AttributedString()
        outAbove = nil
        room = 0
        guard let last = table?.rows.indices.last else { return }
        table?.rows[last].append(TableCell(words: words, heading: done.heading, align: done.align))
    }

    /// The table being written ends: it is a part of its own, a paragraph's room from what
    /// follows it.
    private mutating func endTable() {
        endCell()
        guard let done = table else { return }
        table = nil
        captionAt = nil
        // (Nothing written between the cells stays.)
        out = AttributedString()
        outAbove = nil
        let rows = done.rows.filter { !$0.isEmpty }
        if !rows.isEmpty {
            levels[levels.count - 1].parts.append(SpacedPart(above: done.above, part: .table(MessageTable(rows: rows))))
        }
        room = max(room, under)
    }

    /// Whether what is written now is between the cells of a table, where nothing is drawn.
    private var betweenCells: Bool { table != nil && cell == nil && captionAt == nil }

    /// The room inside either end of a piece of code among words, on its ground.
    private func codeEdge() -> AttributedString {
        var edge = AttributedString("\u{00A0}")
        edge[InlineCodeKey.self] = InlineCode(span: codeSpans, edge: true)
        return edge
    }

    /// The piece of code among words numbered `span`, just ended, copies its words (see
    /// `codeScheme`): marked with them on each of its runs, and from iOS 18 on a link to them.
    /// Unless it is in a link, which it stays, or a part of it is covered.
    private mutating func copying(_ span: Int) {
        let ranges = out.runs.filter { $0[InlineCodeKey.self]?.span == span }.map(\.range)
        guard let first = ranges.first, ranges.allSatisfy({ out[$0].link == nil }),
              !out[first.lowerBound...].runs.contains(where: { $0[CoveredKey.self] != nil }) else { return }
        let address = codeAddress(codeWords)
        for range in ranges {
            out[range][CodeCopiesKey.self] = codeWords
            if #available(iOS 18, *) { out[range].link = address }
        }
    }

    // MARK: Tags

    private mutating func tag(_ inside: Substring) {
        if inside.hasPrefix("/") {
            close(inside.dropFirst().trimmingCharacters(in: .whitespaces).lowercased())
            return
        }
        let selfClosing = inside.hasSuffix("/")
        let content = selfClosing ? inside.dropLast() : inside
        let name = String(content.prefix { !$0.isWhitespace }).lowercased()
        let attributes = attributesRead(content.dropFirst(name.count))
        switch name {
        case "br":
            newline()
        case "hr":
            block(leaving: under * 1.5)
            add("———", AttributeContainer())
            block(leaving: under * 1.5)
        case "img":
            // An emoji of the sender's own: what it stands for, marked with where its
            // picture is, which is drawn in its place once it is there (`drawnWords`).
            var looks = style()
            // (Not under a cover, where it is its name.)
            if let address = attributes["data-mxc"], address.hasPrefix("mxc://"), looks[CoveredKey.self] == nil {
                looks[InlinePictureKey.self] = .emoji(address)
            }
            add(attributes["alt"] ?? "", looks)
        case "table" where codeAt == nil && table == nil:
            // A part of its own, drawn as a grid (MessageTable.swift), the room asked for
            // above it between it and what came before.
            block()
            flush()
            table = (open.count, levels[levels.count - 1].parts.isEmpty ? 0 : room, [])
            room = 0
            open.append((name, attributes))
        case "caption" where betweenCells:
            // The words over a table: words before it, in the room above it, and the table
            // a paragraph's room under them, as on Android.
            room = table!.above
            table!.above = under
            captionAt = open.count
            open.append((name, attributes))
        case "tr" where betweenCells:
            table!.rows.append([])
            open.append((name, attributes))
        case "td" where betweenCells, "th" where betweenCells:
            beginCell(name, attributes)
            open.append((name, attributes))
        case "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "table", "caption", "details", "summary":
            // (A heading stands further from what is above it.)
            block(leaving: name.hasPrefix("h") ? under * 1.5 : 0)
            open.append((name, attributes))
        case "pre", "blockquote":
            // A part of its own (in a block of code, nothing is; nor in a table, where it
            // is lines of its cell).
            block()
            if codeAt == nil, table == nil {
                if name == "pre" {
                    flush()
                    codeAt = open.count
                } else {
                    beginQuote()
                }
            }
            open.append((name, attributes))
        case "code":
            if codeAt == nil {
                codeSpans += 1
                codeBegun = false
                codeWords = ""
            }
            open.append((name, attributes))
        case "ul", "ol":
            block()
            // (Within a billion of zero, as the core keeps it; one from elsewhere further off
            // starts at 1, and counting on never traps.)
            let start = attributes["start"].flatMap(Int.init).flatMap { (-1_000_000_000...1_000_000_000).contains($0) ? $0 : nil } ?? 1
            lists.append((name == "ol", start, false))
            open.append((name, attributes))
        case "li":
            let depth = max(lists.count, 1)
            var mark = "•"
            if let last = lists.indices.last {
                block(leaving: lists[last].begun ? under / 4 : 0)
                lists[last].begun = true
                if lists[last].numbered {
                    mark = "\(lists[last].next)."
                    lists[last].next &+= 1
                }
            } else {
                block()
            }
            add(String(repeating: "\u{2003}", count: depth) + mark + " ", style())
            open.append((name, attributes))
        case "tr":
            block()
            open.append((name, attributes))
        case "td", "th":
            if !atLineStart { add(" · ", style()) }
            open.append((name, attributes))
        case "a" where attributes["href"]?.hasPrefix(mentionPrefix) == true:
            mention = (personIn(attributes["href"]!), "")
            open.append((name, attributes))
        default:
            if !selfClosing { open.append((name, attributes)) }
        }
    }

    private mutating func close(_ name: String) {
        guard let at = open.lastIndex(where: { $0.name == name }) else { return }
        if name == "a", let named = mention {
            mention = nil
            let who = people[named.who]
            // The name they go by now, as on the web and Android (and in Element), whatever
            // words the writer's app put in the link; until that is known, those words.
            let words = who?.name ?? named.words
            var looks = style()
            // (Under a cover, words as the others there.)
            if looks[CoveredKey.self] == nil { looks.link = nil }
            if looks[CoveredKey.self] == nil, who != nil || named.words.hasPrefix("@") {
                // A pill, drawn whole with their picture in it once that is at hand
                // (`drawnWords`); until then, as near as words come to one: in the theme's
                // colour at full strength, its error colour when it names the reader (as on
                // Android and the web).
                looks.backgroundColor = named.who == me ? Theme.error : Theme.primary
                looks.foregroundColor = named.who == me ? Theme.onError : Theme.onPrimary
                looks.inlinePresentationIntent = .stronglyEmphasized
                looks[InlinePictureKey.self] = .pill(named.who, words: words, mine: named.who == me)
                add("\u{00A0}" + words + "\u{00A0}", looks)
            } else {
                add(words, looks)
            }
        }
        if name == "code", codeAt == nil, codeBegun {
            out.append(codeEdge())
            codeBegun = false
            copying(codeSpans)
        }
        open.removeSubrange(at...)
        // A table's cell, the words over it, or the table ended with this (or with what held it).
        if let began = cell?.openAt, began >= open.count { endCell() }
        if let began = captionAt, began >= open.count {
            captionAt = nil
            flush()
        }
        if let began = table?.openAt, began >= open.count { endTable() }
        // A block of code, or a quote, ended with this (or with what held it).
        if let began = codeAt, began >= open.count {
            flush()
            codeAt = nil
            room = max(room, under)
        }
        while levels.count > 1, levels[levels.count - 1].openAt >= open.count {
            endQuote()
        }
        switch name {
        case "ul", "ol":
            if !lists.isEmpty { lists.removeLast() }
            // (A list in a list is one with it.)
            block(leaving: lists.isEmpty ? under : 0)
        case "p", "h1", "h2", "h3", "h4", "h5", "h6", "table", "details":
            block(leaving: under)
        case "div", "caption", "li", "tr", "summary":
            block()
        default:
            break
        }
    }

    // MARK: Words

    private mutating func words(_ text: String) {
        if mention != nil {
            mention!.words += text
            return
        }
        // (Between a table's cells there is only the room the formatting leaves.)
        if betweenCells { return }
        if codeAt == nil, open.contains(where: { $0.name == "code" }) { codeWords += text }
        let inPre = open.contains { $0.name == "pre" }
        var said = text
        if !inPre {
            // Runs of white space are one space, and none at the start of a line.
            said = said.replacing(#/\s+/#, with: " ")
            if atLineStart { said = String(said.drop { $0 == " " }) }
            if said.isEmpty { return }
        }
        let looks = style()
        if looks.link == nil, !open.contains(where: { $0.name == "code" || $0.name == "pre" }) {
            // An address written out is a link too.
            var run = linked(said)
            run.mergeAttributes(looks, mergePolicy: .keepCurrent)
            leaveRoom()
            out.append(run)
        } else {
            add(said, looks)
        }
    }

    /// What the open elements make of words: their looks, their link.
    private func style() -> AttributeContainer {
        var looks = AttributeContainer()
        var intent: InlinePresentationIntent = []
        for (name, attributes) in open {
            switch name {
            // (A heading of a table: a `th`, or any cell of its `thead`.)
            case "b", "strong", "th", "thead": intent.insert(.stronglyEmphasized)
            // (A quote's words are upright, in a quieter colour behind its bar: MessageWords.swift.)
            case "i", "em": intent.insert(.emphasized)
            case "s", "del", "strike": intent.insert(.strikethrough)
            case "code", "pre": looks.font = codeFont
            case "u": looks.underlineStyle = .single
            case "h1", "h2", "h3", "h4", "h5", "h6":
                intent.insert(.stronglyEmphasized)
                looks.font = name == "h1" || name == "h2" ? .titleLarge : .titleMedium
            case "sup": looks.baselineOffset = 5; looks.font = .caption
            case "sub": looks.baselineOffset = -3; looks.font = .caption
            case "a":
                if let href = attributes["href"], let url = URL(string: href) { looks.link = url }
            default: break
            }
            if let colour = (attributes["data-mx-color"] ?? attributes["color"]).flatMap(Color.init(hex:)) {
                looks.foregroundColor = colour
            }
            if let ground = attributes["data-mx-bg-color"].flatMap(Color.init(hex:)) {
                looks.backgroundColor = ground
            }
        }
        if !intent.isEmpty { looks.inlinePresentationIntent = intent }
        // What the writer hid: covered by a block of the theme's colour until it is touched.
        if let number = spoiler, !shown.contains(number) {
            looks.link = hiddenAddress(number)
            looks.foregroundColor = Theme.primary
            looks.backgroundColor = Theme.primary
            looks[CoveredKey.self] = number
        } else if codeAt == nil, open.contains(where: { $0.name == "code" }) {
            // Code among words, on a ground of its own (MessageWords.swift).
            looks[InlineCodeKey.self] = InlineCode(span: codeSpans, edge: false)
        }
        return looks
    }

    /// The number of the hidden part being written, if one is.
    private var spoiler: Int? {
        let spoilers = open.filter { $0.name == "span" && $0.attributes["data-mx-spoiler"] != nil }
        return spoilers.isEmpty ? nil : hiddenCount(before: spoilers[0])
    }

    private func hiddenCount(before first: (name: String, attributes: [String: String])) -> Int {
        // Each hidden part is numbered by where it begins: kept on the attributes when opened.
        Int(first.attributes["smaltino-number"] ?? "") ?? 0
    }

    private mutating func add(_ text: String, _ looks: AttributeContainer) {
        guard !text.isEmpty, !betweenCells else { return }
        leaveRoom()
        // Code among words begins with room inside its ground.
        if looks[InlineCodeKey.self] != nil, !codeBegun {
            codeBegun = true
            out.append(codeEdge())
        }
        out.append(AttributedString(text, attributes: looks))
    }

    // MARK: Lines

    private var atLineStart: Bool { out.characters.last.map { $0 == "\n" } ?? true }

    private mutating func newline() {
        trimSpaces()
        out.append(AttributedString("\n"))
    }

    /// Ends the line, if anything is on it: and with `leaving`, asks for that much room
    /// (in points) between it and what is written next. Of several askings, the most holds.
    /// (Asked at the start of a part, it is room between it and the part before, if there
    /// is one: `leaveRoom`.)
    private mutating func block(leaving: Double = 0) {
        trimSpaces()
        if !out.characters.isEmpty, !atLineStart { out.append(AttributedString("\n")) }
        room = max(room, leaving)
    }

    /// Leaves the room that was asked for above what is written now: a line with nothing
    /// to see on it, as high as the room is. (Words in a `Text` have no distances between
    /// paragraphs to set; a line's height follows the size of what is written on it.)
    private mutating func leaveRoom() {
        if out.characters.isEmpty, outAbove == nil {
            // The first of a part: the room asked for is between it and the part before it.
            outAbove = levels[levels.count - 1].parts.isEmpty ? 0 : room
            room = 0
            return
        }
        guard room > 0 else { return }
        // (Less the room the typeface of conversations leaves under every line, this one too:
        // Typefaces.swift, `InChatWords`.)
        let high = max(room - between, 0.1)
        room = 0
        guard !out.characters.isEmpty else { return }
        var looks = AttributeContainer()
        // (A line of the system's letters is some 1.19 times their size high.)
        looks.font = .system(size: high * high / UIFont.systemFont(ofSize: high).lineHeight)
        out.append(AttributedString("\u{200B}\n", attributes: looks))
    }

    private mutating func trimSpaces() {
        while out.characters.last == " " { out.characters.removeLast() }
    }

    // MARK: Reading

    private mutating func attributesRead(_ text: Substring) -> [String: String] {
        var found: [String: String] = [:]
        for match in text.matches(of: #/([\w:-]+)(?:="([^"]*)")?/#) {
            found[String(match.1).lowercased()] = entitiesRead(String(match.2 ?? ""))
        }
        // (By the numbers the core counts them by, `MessageLink.hidden`: one inside another is
        // not one by itself.)
        if found["data-mx-spoiler"] != nil, spoiler == nil {
            found["smaltino-number"] = String(hidden)
            hidden += 1
        }
        return found
    }
}

/// HTML's character references, written out.
func entitiesRead(_ text: String) -> String {
    guard text.contains("&") else { return text }
    return text.replacing(#/&(#x[0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);/#) { match in
        let name = String(match.1)
        if name.hasPrefix("#x"), let code = UInt32(name.dropFirst(2), radix: 16), let scalar = Unicode.Scalar(code) {
            return String(Character(scalar))
        }
        if name.hasPrefix("#"), let code = UInt32(name.dropFirst()), let scalar = Unicode.Scalar(code) {
            return String(Character(scalar))
        }
        switch name {
        case "amp": return "&"
        case "lt": return "<"
        case "gt": return ">"
        case "quot": return "\""
        case "apos": return "'"
        case "nbsp": return "\u{00A0}"
        default: return String(match.0)
        }
    }
}

extension Color {
    /// A colour written as `#rrggbb`.
    init?(hex: String) {
        let digits = hex.hasPrefix("#") ? hex.dropFirst() : Substring(hex)
        guard digits.count == 6, let value = UInt32(digits, radix: 16) else { return nil }
        self.init(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255,
                  blue: Double(value & 0xFF) / 255)
    }
}
