import CoreText
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

// Every emoji there is, to pick from: for a reaction, and for what is being written. As on
// Android (ui/Emoji.kt) and the web: all of them in one list, group after group under its
// name, those picked most often first and before them the room's own; a row of signs above
// goes to each group; a search in their names shows only what it finds.

/// One emoji with the name Unicode gives it, in the app's language, and what a search finds
/// it by (`Emojis.folded`): that name, the words it is known by, and its English name and words.
struct EmojiEntry: Hashable {
    let symbol: String
    let name: String
    let sought: String

    init(symbol: String, name: String, sought: String? = nil) {
        self.symbol = symbol
        self.name = name
        self.sought = sought ?? Emojis.folded(name)
    }
}

/// The emoji's names in the app's language (`Emojis.names`), and what a search finds each by,
/// by the emoji without its variation selectors.
struct EmojiNames: Sendable {
    fileprivate var names: [String: String] = [:]
    fileprivate var words: [String: String] = [:]

    /// An emoji's name in the app's language (Unicode's English where it has none); one in a
    /// skin tone (or two, as people holding hands) by its emoji's and its tones', as CLDR
    /// names them: "thumbs up: medium skin tone".
    func name(_ emoji: String) -> String? {
        let key = Emojis.plain(emoji)
        if let named = names[key] { return named }
        let scalars = key.unicodeScalars
        let tones = scalars.filter(Self.isTone)
        guard !tones.isEmpty else { return nil }
        var bare = String.UnicodeScalarView()
        bare.append(contentsOf: scalars.filter { !Self.isTone($0) })
        guard let named = names[String(bare)] else { return nil }
        return "\(named): " + tones.map { names[String($0)] ?? String($0) }.joined(separator: ", ")
    }

    /// What a search finds the emoji by (`Emojis.folded`): its name and words, in the app's language and in English.
    func sought(_ emoji: String) -> String? { words[Emojis.plain(emoji)] }

    /// One of the five skin tones, U+1F3FB to U+1F3FF.
    static func isTone(_ scalar: Unicode.Scalar) -> Bool { (0x1F3FB...0x1F3FF).contains(scalar.value) }
}

/// The emoji of one of Unicode's groups, in Unicode's order.
struct EmojiGroup {
    let name: String
    let emoji: [EmojiEntry]
}

/// Every emoji this device can draw, by Unicode's groups, and the ones picked most often. The
/// list comes with the app (the one scripts/make-emoji.py makes for Android) and is read once.
enum Emojis {
    /// The name of the group of those picked before.
    static let mostOften = "Picked most often"
    private static let keptAtMost = 24

    /// One emoji standing for each group, on its tab.
    static let signs = [
        mostOften: "🕒", "Smileys & Emotion": "😀", "People & Body": "👋", "Animals & Nature": "🐻",
        "Food & Drink": "🍔", "Travel & Places": "🚗", "Activities": "⚽", "Objects": "💡",
        "Symbols": "🔣", "Flags": "🏁",
    ]

    /// The groups and the names as they were read, and in which language: another language
    /// chosen reads them again.
    @MainActor private static var read: (language: String, groups: [EmojiGroup])?
    @MainActor private static var named: (language: String, names: EmojiNames)?

    /// An emoji with and without its variation selectors is the same emoji: the key of `names`.
    static func plain(_ emoji: String) -> String {
        emoji.replacingOccurrences(of: "\u{FE0F}", with: "")
    }

    /// Words as a search compares them: in small letters, without accents ("corazón" is found by "corazon").
    static func folded(_ words: String) -> String {
        words.lowercased().folding(options: .diacriticInsensitive, locale: nil)
    }

    /// Every emoji's name in the app's language and what a search finds it by, from the lists
    /// that come with the app: Unicode's English names (emoji.txt, scripts/make-emoji.py), and
    /// from Unicode's CLDR (scripts/make-emoji-names.py) each one's name in the app's language
    /// and the words it is known by, in that language and in English (emoji-LANG.txt). By the
    /// emoji without its variation selectors (`plain`), whether this device draws it or not:
    /// what a reaction is called, in who reacted. Read once for each language. As on Android
    /// (Emoji.kt) and the web (emojiNames.ts).
    @MainActor static func names() async -> EmojiNames {
        let language = Language.current
        if let named, named.language == language { return named.names }
        let made = await Task.detached(priority: .userInitiated) { readNames(language) }.value
        named = (language, made)
        return made
    }

    private static func readNames(_ language: String) -> EmojiNames {
        func lines(_ name: String) -> [Substring] {
            guard let url = Bundle.main.url(forResource: name, withExtension: "txt"),
                  let listed = try? String(contentsOf: url, encoding: .utf8) else { return [] }
            return listed.split(separator: "\n")
        }
        /// Lines of `emoji<TAB>name<TAB>words|words`.
        func table(_ name: String) -> [String: (name: String, words: String)] {
            var read: [String: (name: String, words: String)] = [:]
            for line in lines(name) {
                let parts = line.split(separator: "\t", omittingEmptySubsequences: false)
                guard parts.count >= 3, !parts[0].isEmpty else { continue }
                read[plain(String(parts[0]))] = (String(parts[1]), String(parts[2]))
            }
            return read
        }
        let english = table("emoji-en")
        let own = language == "en" ? [:] : table("emoji-\(language)")
        var made = EmojiNames()
        for line in lines("emoji") where !line.hasPrefix("# ") {
            guard let tab = line.firstIndex(of: "\t") else { continue }
            let key = plain(String(line[..<tab]))
            guard made.names[key] == nil else { continue }
            let unicode = String(line[line.index(after: tab)...])
            let mine = own[key] ?? ("", "")
            made.names[key] = mine.name.isEmpty ? unicode : mine.name
            made.words[key] = folded([mine.name, mine.words, unicode, english[key]?.words ?? ""].joined(separator: "\n"))
        }
        // The tones, by their names in the app's language (English's in its own table).
        for (key, value) in english where key.unicodeScalars.count == 1 && EmojiNames.isTone(key.unicodeScalars.first!) {
            made.names[key] = own[key].flatMap { $0.name.isEmpty ? nil : $0.name } ?? value.name
        }
        return made
    }

    @MainActor static func groups() async -> [EmojiGroup] {
        let language = Language.current
        if let read, read.language == language { return read.groups }
        let named = await names()
        let made = await Task.detached(priority: .userInitiated) { parsed(named) }.value
        read = (language, made)
        return made
    }

    private static func parsed(_ named: EmojiNames) -> [EmojiGroup] {
        guard let url = Bundle.main.url(forResource: "emoji", withExtension: "txt"),
              let listed = try? String(contentsOf: url, encoding: .utf8) else { return [] }
        let font = CTFontCreateWithName("AppleColorEmoji" as CFString, 20, nil)
        var groups: [(String, [EmojiEntry])] = []
        for line in listed.split(separator: "\n") {
            if line.hasPrefix("# ") {
                groups.append((String(line.dropFirst(2)), []))
            } else if let tab = line.firstIndex(of: "\t"), !groups.isEmpty {
                let symbol = String(line[..<tab])
                // An emoji newer than this device's font would show as an empty box, or in parts.
                if drawn(symbol, font) {
                    let unicode = String(line[line.index(after: tab)...])
                    groups[groups.count - 1].1.append(EmojiEntry(symbol: symbol, name: named.name(symbol) ?? unicode, sought: named.sought(symbol)))
                }
            }
        }
        return groups.filter { !$0.1.isEmpty }.map { EmojiGroup(name: $0.0, emoji: $0.1) }
    }

    /// Whether the device's emoji font draws `symbol` as one picture.
    private static func drawn(_ symbol: String, _ font: CTFont) -> Bool {
        let written = NSAttributedString(string: symbol, attributes: [NSAttributedString.Key(kCTFontAttributeName as String): font])
        let runs = CTLineGetGlyphRuns(CTLineCreateWithAttributedString(written)) as? [CTRun] ?? []
        guard runs.count == 1, CTRunGetGlyphCount(runs[0]) == 1 else { return false }
        let used = (CTRunGetAttributes(runs[0]) as NSDictionary)[kCTFontAttributeName as String]
        guard let used, CFGetTypeID(used as CFTypeRef) == CTFontGetTypeID() else { return true }
        return (CTFontCopyPostScriptName(used as! CTFont) as String) != "LastResort"
    }

    /// Where this device keeps its own list of the emoji picked for an account: one for each,
    /// by its Matrix ID, so that another account here does not start from this one's.
    private static func key(_ userId: String) -> String { "emoji-lately:\(userId)" }
    /// Where one list for every account was kept before; whose it was is not known, so it goes.
    private static let deviceWide = "emoji-lately"

    /// This device's own list of the emoji picked by the account of `session`: the account's
    /// as it was last read here, with what was picked here since put first. It stands in for
    /// the account's until that is read, a moment after what offers them opens, and where the
    /// account has none. Without an account, none.
    @MainActor static func ownList(of session: Session?) -> [String] {
        guard let session else { return [] }
        return defaults().stringArray(forKey: key(session.userId)) ?? []
    }

    /// Makes `emoji` this device's own list for the account `userId`.
    private static func keep(_ emoji: [String], for userId: String) {
        defaults().set(Array(emoji.prefix(keptAtMost)), forKey: key(userId))
    }

    /// Forgets this device's own list for the account `userId`, which signed out.
    static func forget(_ userId: String) { defaults().removeObject(forKey: key(userId)) }

    /// Where they are kept, without the list once kept for every account.
    private static func defaults() -> UserDefaults {
        let defaults = UserDefaults.standard
        if defaults.object(forKey: deviceWide) != nil { defaults.removeObject(forKey: deviceWide) }
        return defaults
    }

    /// Tells this device and the account of `session` that `emoji` was picked, from the picker
    /// or from the reactions one touch away: it counts once more, here and on every device.
    @MainActor static func pick(_ emoji: String, by session: Session?) {
        guard let session else { return }
        let userId = session.userId
        let account = session.client
        keep([emoji] + ownList(of: session).filter { $0 != emoji }, for: userId)
        // With the account too, for every device; nothing is lost where that fails. (The
        // core counts it here at once, before the account's list comes back.) Then this
        // device's own list is the account's again, in its order (the core's: the most often
        // picked first), so that what opens next starts as it will stay; unless the account
        // signed out meanwhile, and its list went with it.
        Task {
            try? await account.emojiPicked(emoji: emoji)
            if let kept = try? await account.recentEmoji(),
               defaults().stringArray(forKey: key(userId))?.isEmpty == false {
                keep(kept, for: userId)
            }
        }
    }

    /// The emoji picked, the most often picked first (of those picked as often, the latest),
    /// as the account of `session` keeps them for every device (and Element); nil where it
    /// has none, or they could not be read. Until they are read, and where it has none, this
    /// device's own list (`ownList(of:)`) stands in for them: read once, when what offers them
    /// opens, so that they do not shift while one picks.
    @MainActor static func kept(by session: Session?) async -> [String]? {
        // An explicit clear on another device also clears this device's list.
        guard let session, let kept = try? await session.client.recentEmoji(), !Task.isCancelled else { return nil }
        keep(kept, for: session.userId)
        return kept
    }

    /// The reactions one touch away before any emoji was picked, in this order.
    static let usualReactions = ["👍", "❤️", "😂", "🎉", "😮", "😢"]

    /// The reactions one touch away, from the emoji picked most often: those first, in that
    /// order, then the usual ones, six in all and each once. With none picked yet, the usual
    /// ones. (The same rule on the web and Android.)
    static func quickReactions(_ often: [String]) -> [String] {
        Array((often + usualReactions).uniqued().prefix(usualReactions.count))
    }
}

/// Where a picker's emoji come from besides Unicode: the room whose own emoji it offers
/// (custom emoji, from its packs and those the user takes along), and the account that
/// keeps what was picked for all its devices.
struct EmojiHome {
    let session: Session
    let roomId: String
}

private struct EmojiHomeKey: EnvironmentKey {
    static let defaultValue: EmojiHome? = nil
}

extension EnvironmentValues {
    /// The room being shown, for a picker of emoji opened anywhere in it.
    var emojiHome: EmojiHome? {
        get { self[EmojiHomeKey.self] }
        set { self[EmojiHomeKey.self] = newValue }
    }
}

/// What a media call of the core takes for a picture known by its address alone.
func mediaSource(_ mxc: String) -> String {
    let made = try? JSONSerialization.data(withJSONObject: ["url": mxc])
    return made.map { String(decoding: $0, as: UTF8.self) } ?? "{}"
}

/// A picture of a pack by itself, whole (a sticker has its own shape), in the room given it.
struct PackPicture: View {
    let session: Session
    let image: PackImage
    /// Under the box, the conversation's colours; in a sheet, the theme's.
    @Environment(\.inChat) private var inChat
    @State private var picture: UIImage?

    var body: some View {
        Group {
            if let picture {
                Image(uiImage: picture).resizable().scaledToFit()
            } else {
                RoundedRectangle(cornerRadius: Radius.s).fill(inChat ? InChat.surfaceVariant : Theme.surfaceVariant)
            }
        }
        .accessibilityLabel(image.body)
        // (Never decoded larger than a sheet could show it: whoever made the pack chose it.)
        .task(id: image.url) { picture = await session.picture(mediaSource(image.url), atMost: 512) }
    }
}

/// One group as the list has it: a pack of the room or its space, those picked most often, or one of Unicode's.
private struct EmojiSection: Identifiable {
    let id: Int
    let name: String
    /// What stands on its tab: an emoji, or the first picture of a pack.
    var sign = ""
    /// The space that a pack comes from, in words, where it does.
    var origin: String?
    /// The pack that `own` are of.
    var pack: ImagePack?
    var own: [PackImage] = []
    var emoji: [EmojiEntry] = []
}

/// The emoji themselves, without a window around them: for whatever picker shows them.
struct EmojiBody: View {
    /// The room and account they are picked in; without one, Unicode's only.
    let home: EmojiHome?
    let pick: (String) -> Void
    /// One of the room's own was picked.
    var pickOwn: (PackImage) -> Void = { _ in }
    /// Takes away what is before the cursor: where it stands in the keyboard's place.
    var erase: (() -> Void)?
    /// Told while the search has the keyboard.
    var searching: (Bool) -> Void = { _ in }

    @State private var groups: [EmojiGroup]?
    @State private var packs: [ImagePack] = []
    /// Those picked before this picker opened: the list does not shift while one picks.
    /// (This device's own for the account, read as it opens: `home` is not there before.)
    @State private var often: [String]?
    @State private var sought = ""
    /// The group at the top of what is shown.
    @State private var looking: Int?
    @State private var adding = false
    @State private var savingPack: String?
    @State private var leaving: StickerLeaving?
    @State private var problem: String?
    @FocusState private var seeking: Bool
    /// Under the box, the conversation's colours; in a sheet for a reaction, the theme's.
    @Environment(\.inChat) private var inChat

    private let columns = [GridItem(.adaptive(minimum: 44), spacing: 0)]

    private var sections: [EmojiSection] {
        var all: [EmojiSection] = packs.map { EmojiSection(id: 0, name: $0.name, origin: packOrigin($0), pack: $0, own: $0.images) }
        let names = Dictionary((groups ?? []).flatMap(\.emoji).map { ($0.symbol, $0.name) }, uniquingKeysWith: { first, _ in first })
        if let often, !often.isEmpty {
            all.append(EmojiSection(id: 0, name: t(Emojis.mostOften), sign: Emojis.signs[Emojis.mostOften] ?? "",
                                    emoji: often.map { EmojiEntry(symbol: $0, name: names[$0] ?? $0) }))
        }
        all += (groups ?? []).map { EmojiSection(id: 0, name: t($0.name), sign: Emojis.signs[$0.name] ?? "", emoji: $0.emoji) }
        return all.enumerated().map { index, section in
            EmojiSection(id: index, name: section.name, sign: section.sign, origin: section.origin, pack: section.pack, own: section.own, emoji: section.emoji)
        }
    }

    private var words: [String] { Emojis.folded(sought).split(separator: " ").map(String.init) }

    var body: some View {
        let words = words
        VStack(spacing: 0) {
            // The search, and beside it the way to add an emoji of one's own, where the
            // room's own are offered.
            HStack(spacing: Space.s) {
                SearchField(t("Search emoji"), text: $sought, id: "emoji-search", size: .compact, focus: $seeking)
                if home != nil {
                    Button { adding = true } label: {
                        keyDrawing("plus")
                    }
                    .accessibilityLabel(t("Add emoji"))
                    .accessibilityIdentifier("add-emoji")
                }
                if let erase {
                    Button(action: erase) {
                        keyDrawing("delete.left")
                    }
                    .accessibilityLabel(t("Erase"))
                    .accessibilityIdentifier("erase")
                }
            }
            if let problem { ErrorText(problem, id: "emoji-problem") }
            if groups == nil {
                LoadingInline(words: t("Fetching the emoji…"), inset: false).padding(.top, Space.m)
                Spacer(minLength: 0)
            } else if words.isEmpty {
                listed(sections)
            } else {
                found(words)
            }
        }
        .task {
            // (Before the groups, which the list waits for.)
            if often == nil { often = Emojis.ownList(of: home?.session) }
            groups = await Emojis.groups()
            // The account's, once they are read (Emojis.kept).
            if let kept = await Emojis.kept(by: home?.session) { often = kept }
        }
        .task(id: adding) { if !adding { await readPacks() } }
        .modifier(PackExport(session: home?.session, roomId: nil, key: $savingPack))
        .onChange(of: seeking) { searching(seeking) }
        .alert(t("Take this emoji out of the pack?"), isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } })) {
            Button(t("Take out"), role: .destructive) { if let leaving { takeOut(leaving) } }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("If the pack has it as a sticker too, that goes with it. Where it was sent before, it stays."))
        }
        .sheet(isPresented: $adding) {
            if let home {
                // A selection and the right to add it belong to this room and account alone.
                AddEmoji(session: home.session, roomId: home.roomId)
                    .id(home.roomId).id(ObjectIdentifier(home.session))
            }
        }
    }

    /// What a key beside the search shows. (A drawing, not words: kept outside the type roles.)
    private func keyDrawing(_ name: String) -> some View {
        Image(systemName: name).font(.title3).frame(width: 36, height: 36).touchArea()
    }

    /// The room's own emoji, pack by pack, where there are any; asked again once one was added.
    private func readPacks() async {
        guard let home else { return }
        packs = ((try? await home.session.client.emoticonPacks(roomId: home.roomId)) ?? []).filter { !$0.images.isEmpty }
        // The room's own come first once they have come: brought into sight, at the top.
        if !packs.isEmpty { looking = 0 }
    }

    private func takeOut(_ asked: StickerLeaving) {
        guard let client = home?.session.client else { return }
        problem = nil
        Task {
            do {
                if let room = asked.pack.roomId {
                    try await client.removeFromPack(roomId: room, key: asked.pack.key, name: asked.image.name)
                } else {
                    try await client.removeFromOwnPack(name: asked.image.name)
                }
                await readPacks()
            } catch {
                problem = said(error)
            }
        }
    }

    /// All of them, group after group, under a row of signs that goes to each.
    private func listed(_ sections: [EmojiSection]) -> some View {
        VStack(spacing: 0) {
            // Each 44 points wide, where it is touched, and as high (`SidewaysRow`); with more
            // of them than fit, the row moves sideways. (Drawn 40 by 34, the one shown on a
            // ground of that size.)
            SidewaysRow {
                HStack(spacing: 0) {
                    ForEach(sections) { section in
                        let here = section.id == (looking ?? 0)
                        Button { looking = section.id } label: {
                            Group {
                                if let first = section.own.first, let home {
                                    PackPicture(session: home.session, image: first).frame(width: 22, height: 22)
                                } else {
                                    Text(section.sign).font(.emoji(drawnAt: 18))
                                }
                            }
                            .frame(width: 40, height: 34)
                            .background(RoundedRectangle(cornerRadius: Radius.s).fill(here ? Theme.secondaryContainer : .clear))
                            .frame(width: Touch.least)
                            .touchArea()
                        }
                        .buttonStyle(.pressed)
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(section.name)
                        .accessibilityAddTraits(here ? [.isButton, .isSelected] : .isButton)
                        .accessibilityIdentifier("emoji-group")
                    }
                }
            }
            .padding(.top, Space.s)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(sections) { section in
                        VStack(alignment: .leading, spacing: 0) {
                            HStack {
                                Text(section.name)
                                    .font(.labelMedium)
                                    .foregroundStyle(inChat ? InChat.onSurfaceVariant : Theme.onSurfaceVariant)
                                    .padding(.top, Space.s)
                                    .padding(.bottom, Space.xxs)
                                    .padding(.leading, Space.xs)
                                    .accessibilityAddTraits(.isHeader)
                                if !section.own.isEmpty, packs.indices.contains(section.id), packs[section.id].roomId == nil {
                                    Spacer(minLength: 0)
                                    SaveOwnPack(key: $savingPack)
                                }
                            }
                            if let origin = section.origin {
                                PackOrigin(words: origin, colour: inChat ? InChat.onSurfaceVariant : Theme.onSurfaceVariant)
                                    .padding(.leading, Space.xs)
                                    .padding(.bottom, Space.xxs)
                            }
                            LazyVGrid(columns: columns, spacing: 0) {
                                ForEach(section.own, id: \.name) { ownTile($0, of: section.pack) }
                                ForEach(section.emoji, id: \.symbol) { tile($0) }
                            }
                        }
                        .id(section.id)
                    }
                }
                .scrollTargetLayout()
            }
            .scrollPosition(id: $looking, anchor: .top)
            .padding(.top, Space.xs)
        }
    }

    /// What the search found, the room's own first.
    @ViewBuilder private func found(_ words: [String]) -> some View {
        // (Each once: a space's pack can hold the picture that the room's holds.)
        var seen = Set<String>()
        let own = packs.flatMap(\.images).filter { image in
            words.allSatisfy { Emojis.folded(image.name).contains($0) } && seen.insert(image.found).inserted
        }
        let emoji = (groups ?? []).flatMap(\.emoji).filter { emoji in words.allSatisfy { emoji.sought.contains($0) } }.uniqued()
        if own.isEmpty && emoji.isEmpty {
            EmptyState(text: t("No emoji by that name."), inset: false)
            Spacer(minLength: 0)
        } else {
            ScrollView {
                LazyVGrid(columns: columns, spacing: 0) {
                    ForEach(own, id: \.found) { ownTile($0) }
                    ForEach(emoji, id: \.symbol) { tile($0) }
                }
            }
            .padding(.top, Space.xs)
        }
    }

    private func tile(_ emoji: EmojiEntry) -> some View {
        Button {
            Emojis.pick(emoji.symbol, by: home?.session)
            pick(emoji.symbol)
        } label: {
            Text(emoji.symbol).font(.emoji(drawnAt: 28)).frame(maxWidth: .infinity, minHeight: 44)
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(emoji.name)
        .accessibilityIdentifier("emoji")
    }

    /// One of the room's own, by its name as it is written; a long press takes it out of its
    /// `pack`, where the user may change that here.
    private func ownTile(_ image: PackImage, of pack: ImagePack? = nil) -> some View {
        Button { pickOwn(image) } label: {
            Group {
                if let home { PackPicture(session: home.session, image: image).frame(width: 30, height: 30) }
            }
            .frame(maxWidth: .infinity, minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        .contextMenu {
            if let pack, let home, pack.editable(in: home.roomId) {
                Button(role: .destructive) { leaving = StickerLeaving(pack: pack, image: image) } label: {
                    Label(t("Take out of the pack"), systemImage: "trash")
                }
                .accessibilityIdentifier("emoji-take-out")
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(":\(image.name):")
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("own-emoji")
    }
}

private extension PackImage {
    /// What it is told apart by among those that a search finds in several packs.
    var found: String { "\(name) \(url)" }
}

/// Every emoji there is, to pick one from, coming up from below: for a reaction.
struct EmojiPickerSheet: View {
    let home: EmojiHome?
    /// Only a picture chosen from a pack has a shortcode alongside its address.
    let pick: (String, String?) -> Void
    @State private var height = PresentationDetent.medium

    var body: some View {
        EmojiBody(home: home, pick: { pick($0, nil) }, pickOwn: { pick($0.url, $0.name) },
                  searching: { if $0 { height = .large } })
            .padding(.horizontal, Space.m)
            .padding(.top, Space.l)
            // (A sheet that is no list: its ground, out to the sheet's edges.)
            .surfaces()
            .accessibilityElement(children: .contain)
            .accessibilityLabel(t("Emoji"))
            .accessibilityIdentifier("emoji-picker")
            .presentationDetents([.medium, .large], selection: $height)
            .presentationDragIndicator(.visible)
    }
}

/// A name for an emoji as it is written between colons: letters, digits, `-` and `_`.
func emojiName(_ said: String) -> String {
    let made = said.trimmed.lowercased().replacing(#/[^a-z0-9_-]+/#, with: "_")
    return String(made.trimmingCharacters(in: CharacterSet(charactersIn: "_")).prefix(100))
}

/// Said wherever a picture is chosen for a pack: nothing in a pack is encrypted, not even in
/// an encrypted room.
var packPictureNotice: String { t("Pack pictures are not encrypted. The server can see them.") }

/// A picture made an emoji of one's own: the user's own, with them in every room, or the
/// room's, for everyone in it, where they may change the room's pack; an emoji only, or a
/// sticker as well. Its name is what is written between colons. As on Android and the web.
struct AddEmoji: View {
    let session: Session
    let roomId: String

    @Environment(\.dismiss) private var dismiss
    @State private var choosing = false
    @State private var choosingZip = false
    @State private var choosingPictures = false
    @State private var choosingFolder = false
    #if DEBUG && targetEnvironment(simulator)
    @State private var pasteStep = 0
    #endif
    @State private var source: EmojiImportSource?
    /// Whole packs of another room, by the link to it, are being looked for.
    @State private var linking = false
    /// The emoji of a Mastodon server are being looked through.
    @State private var asking = false
    @State private var chosen: [PhotosPickerItem] = []
    @State private var picture: Attachment?
    @State private var name = ""
    @State private var mine = true
    @State private var usage = PackUse.emoji
    @State private var busy = false
    @State private var problem: String?
    @State private var permissions: EmojiPermissions?

    private var written: String { emojiName(name) }
    private var mayImport: Bool { permissions?.mayImport == true }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Button(picture?.filename ?? t("Picture")) { choosing = true }
                        .accessibilityHint(packPictureNotice)
                        .accessibilityIdentifier("emoji-picture-pick")
                    TextField(t("Name"), text: $name, prompt: .quiet(t("Name")))
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.done)
                        .accessibilityLabel(t("Name"))
                        .accessibilityIdentifier("emoji-name")
                } header: {
                    // (Before the picture is chosen: words over the group, not its name.)
                    Text(packPictureNotice)
                        .formNote()
                        .textCase(nil)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("emoji-pack-notice")
                } footer: {
                    VStack(alignment: .leading, spacing: Space.xxs) {
                        if !written.isEmpty {
                            Text(t("Written as {name}", ["name": ":\(written):"])).accessibilityIdentifier("emoji-written")
                        }
                        if permissions?.mayImport == false {
                            Text(t("You need permission to manage this room’s emoji packs to import pictures or a ZIP."))
                                .accessibilityIdentifier("emoji-import-denied")
                        }
                    }
                    .formNote()
                    .lineLimit(nil)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityElement(children: .contain)
                }
                .raised()
                Section {
                    ChoiceRow(label: t("Me, in every room"), chosen: mine, id: "emoji-mine") { mine = true }
                    // (Out of reach, and faded so, where the room's pack is not the user's to change.)
                    ChoiceRow(label: permissions?.packKey != nil ? t("Everyone in this room") : t("Everyone in this room (only for who may change the room)"),
                              chosen: !mine, id: "emoji-room") { mine = false }
                        .disabled(permissions?.packKey == nil)
                } header: {
                    SettingsHeader(t("For whom"), id: "for-whom-head")
                }
                .raised()
                Section {
                    ChoiceRow(label: t("An emoji"), chosen: usage == .emoji, id: "emoji-only") { usage = .emoji }
                    ChoiceRow(label: t("An emoji and a sticker"), chosen: usage == .both, id: "emoji-both") { usage = .both }
                } header: {
                    SettingsHeader(t("As"), id: "as-head")
                }
                .raised()
                if mayImport {
                    Section {
                        Button(t("Import ZIP"), action: chooseZip)
                            .disabled(busy)
                            .accessibilityIdentifier("emoji-zip-pick")
                    } footer: {
                        Text(t("PNG, GIF, JPEG or WebP up to 1 MiB each. ZIP up to 16 MiB.")).formNote()
                    }
                    .raised()
                    Section {
                        Button(t("Import pictures"), action: choosePictures)
                            .disabled(busy)
                            .accessibilityIdentifier("emoji-pictures-pick")
                        Button(t("Import folder"), action: chooseFolder)
                            .disabled(busy)
                            .accessibilityHint(t("Includes pictures in subfolders."))
                            .accessibilityIdentifier("emoji-folder-pick")
                    } footer: {
                        VStack(alignment: .leading, spacing: Space.xxs) {
                            Text(t("Includes pictures in subfolders."))
                                .accessibilityIdentifier("emoji-folder-includes")
                            Text(t("PNG, GIF, JPEG or WebP up to 1 MiB each. Select up to 16 MiB in total."))
                        }
                        .formNote().lineLimit(nil).fixedSize(horizontal: false, vertical: true)
                        .accessibilityElement(children: .contain)
                    }
                    .raised()
                    Section {
                        HStack {
                            Text(t("Paste pictures")).fixedSize(horizontal: false, vertical: true)
                                .accessibilityHidden(true)
                            Spacer()
                            pasteControl
                                .labelStyle(.iconOnly)
                                .controlSize(.large)
                                .disabled(busy)
                                .accessibilityLabel(t("Paste pictures"))
                                .accessibilityHint(t("Paste pictures from the clipboard."))
                                .accessibilityIdentifier("emoji-paste-pick")
                        }
                    }
                    .raised()
                }
                // Whole packs of another room, for oneself: whoever may not add any here has this too.
                Section {
                    Button(t("Packs from a link")) { linking = true }
                        .disabled(busy)
                        .accessibilityIdentifier("packs-from-link")
                    Button(t("From a Mastodon server")) { asking = true }
                        .disabled(busy)
                        .accessibilityIdentifier("emoji-from-server")
                }
                .raised()
                if let problem {
                    Section { ErrorText(problem, id: "emoji-problem") }
                        .raised()
                }
            }
            .surfaces()
            .navigationTitle(t("Add emoji"))
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(item: $source) { selected in
                EmojiZipImport(session: session, roomId: roomId, source: selected, finished: { dismiss() })
                    .id(selected)
            }
            .navigationDestination(isPresented: $linking) { AddLinkedPacks(session: session, added: { dismiss() }) }
            .navigationDestination(isPresented: $asking) { AddServerEmoji(session: session, roomId: roomId, added: { dismiss() }) }
            .fileImporter(isPresented: $choosingFolder, allowedContentTypes: [.folder]) { result in
                guard mayImport, !busy else { return }
                do { source = .folder(try result.get()) }
                catch {
                    if (error as? CocoaError)?.code != .userCancelled { problem = emojiFolderReadError }
                }
            }
            .fileImporter(isPresented: $choosingPictures, allowedContentTypes: [.png, .gif, .jpeg, .webP],
                          allowsMultipleSelection: true) { result in
                guard mayImport, !busy else { return }
                do {
                    let urls = try result.get()
                    if !urls.isEmpty { source = .pictures(urls) }
                } catch {
                    if (error as? CocoaError)?.code != .userCancelled { problem = emojiPicturesReadError }
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("Cancel")) { dismiss() }.onGlass() }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Add"), action: add)
                        .disabled(picture == nil || written.isEmpty || busy)
                        .onGlass()
                        .accessibilityHint(packPictureNotice)
                        .accessibilityIdentifier("emoji-add")
                }
            }
        }
        .fileImporter(isPresented: $choosingZip, allowedContentTypes: [.zip]) { result in
            do { source = .zip(try result.get()) }
            catch { problem = emojiZipReadError }
        }
        .photosPicker(isPresented: $choosing, selection: $chosen, maxSelectionCount: 1, matching: .images)
        .onChange(of: chosen) {
            guard let item = chosen.first else { return }
            chosen = []
            problem = nil
            Task {
                guard let read = await readPicked(item) else {
                    problem = t("That picture could not be read.")
                    return
                }
                guard read.attachment.mime.hasPrefix("image/") else {
                    problem = t("{name} is not a picture.", ["name": read.attachment.filename])
                    return
                }
                picture = read.attachment
            }
        }
        .task {
            permissions = try? await session.client.emojiPermissions(roomId: roomId)
        }
    }

    @ViewBuilder private var pasteControl: some View {
        #if DEBUG && targetEnvironment(simulator)
        if let fixture = ProcessInfo.processInfo.environment["SMALTINO_EMOJI_PASTE"] {
            Button {
                paste(EmojiPaste.sample(fixture, step: pasteStep))
                pasteStep += 1
            } label: { Image(systemName: "doc.on.clipboard").touchArea() }
        } else {
            systemPaste
        }
        #else
        systemPaste
        #endif
    }

    private var systemPaste: some View {
        PasteButton(supportedContentTypes: EmojiPaste.types) { providers in
            paste(EmojiPaste(providers))
        }
    }

    private func paste(_ pictures: EmojiPaste) {
        guard !busy, mayImport, source == nil else { return }
        problem = nil
        source = .paste(pictures)
    }

    private func chooseZip() {
        guard !busy, mayImport else { return }
        problem = nil
        #if DEBUG && targetEnvironment(simulator)
        // The UI test supplies the file in place of the system Files picker.
        if let fixture = ProcessInfo.processInfo.environment["SMALTINO_EMOJI_ZIP"],
           let bytes = Data(base64Encoded: fixture) {
            let url = FileManager.default.temporaryDirectory.appendingPathComponent("Kiln emoji.zip")
            do {
                try bytes.write(to: url)
                source = .zip(url)
            } catch { problem = emojiZipReadError }
            return
        }
        #endif
        choosingZip = true
    }

    private func choosePictures() {
        guard !busy, mayImport else { return }
        problem = nil
        #if DEBUG && targetEnvironment(simulator)
        if let fixture = ProcessInfo.processInfo.environment["SMALTINO_EMOJI_PICTURES"] {
            source = .samplePictures(fixture)
            return
        }
        #endif
        choosingPictures = true
    }

    private func chooseFolder() {
        guard !busy, mayImport else { return }
        problem = nil
        #if DEBUG && targetEnvironment(simulator)
        if let fixture = ProcessInfo.processInfo.environment["SMALTINO_EMOJI_FOLDER"] {
            source = .sampleFolder(fixture)
            return
        }
        #endif
        choosingFolder = true
    }

    private func add() {
        guard let shown = picture else { return }
        busy = true
        problem = nil
        let written = written
        Task {
            do {
                if !mine, let key = permissions?.packKey {
                    _ = try await session.client.addToPack(roomId: roomId, key: key, name: written, mime: shown.mime, bytes: shown.bytes,
                                                           width: shown.width, height: shown.height, usage: usage)
                } else {
                    let url = try await session.client.uploadForPack(mime: shown.mime, bytes: shown.bytes)
                    try await session.client.putInOwnPack(
                        images: [PackImage(name: written, url: url, body: written, mime: shown.mime, width: shown.width,
                                           height: shown.height, size: UInt64(shown.bytes.count))],
                        attribution: nil, usage: usage)
                }
                dismiss()
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}
