import CoreText
import Observation
import SwiftUI
import UIKit

/// The typefaces to choose from, one for the interface and one for conversations (the
/// messages and the box they are written in): the list Android and the web offer
/// (ui/Fonts.kt, web/src/fonts.ts), under the same names and from the same files (`fonts` here
/// is a link to Android's res/font; their terms are in font-licences.txt beside it, as NOTICE
/// says). Without a choice the interface is in Roboto and conversations in Inter, set as
/// Element sets it.
///
/// Roboto, which Android has of its own and the web fetches, comes here from Roboto Flex's
/// file, as that file is (its axes where they stand, which is Roboto's design): an Apple
/// device has no Roboto.
enum Typeface: String, CaseIterable, Identifiable {
    case roboto
    case robotoFlex = "roboto-flex"
    case robotoSerif = "roboto-serif"
    case robotoMono = "roboto-mono"
    case inter
    case vt323
    case fixedsys

    var id: String { rawValue }

    /// What it is called, the same in every language.
    var title: String {
        switch self {
        case .roboto: "Roboto"
        case .robotoFlex: "Roboto Flex"
        case .robotoSerif: "Roboto Serif"
        case .robotoMono: "Roboto Mono"
        case .inter: "Inter"
        case .vt323: "VT323"
        case .fixedsys: "Fixedsys Excelsior"
        }
    }

    /// The family its file holds, as iOS knows it once the file is taken in (`Typefaces`).
    var family: String {
        switch self {
        case .roboto, .robotoFlex: "Roboto Flex"
        case .robotoSerif: "Roboto Serif"
        case .robotoMono: "Roboto Mono"
        case .inter: "Inter"
        case .vt323: "VT323"
        case .fixedsys: "Fixedsys Excelsior"
        }
    }

    /// How what is said in a conversation is set where the typeface has measures of its own:
    /// its size and the height of its lines at the device's usual size of text, and the room
    /// between its letters, in parts of its size. Inter as Element sets it, which is what one
    /// who chooses it knows it from: 15 on lines of 22, its letters a trace closer together.
    /// The others are set as iOS sets its own body of text.
    var measures: (size: CGFloat, line: CGFloat, spacing: CGFloat)? {
        self == .inter ? (15, 22, -0.0088) : nil
    }

    /// One of iOS's styles of text, in this typeface: the size iOS gives that style, growing
    /// and shrinking with the device's size of text as iOS's own does, and its weight.
    func font(_ style: Font.TextStyle) -> Font {
        let (size, weight) = style.standard
        let font = Font.custom(family, size: size, relativeTo: style)
        return weight == .regular ? font : font.weight(weight)
    }

    /// The same for UIKit, at `size` points as they are (grown already where they are to be).
    func uiFont(size: CGFloat, weight: UIFont.Weight = .regular) -> UIFont {
        let descriptor = UIFontDescriptor(fontAttributes: [.family: family])
            .addingAttributes([.traits: [UIFontDescriptor.TraitKey.weight: weight]])
        return UIFont(descriptor: descriptor, size: size)
    }
}

private extension Font.TextStyle {
    /// The size iOS gives the style where the device's size of text is as it comes, and its
    /// weight: iOS's own type scale, in whichever typeface.
    var standard: (size: CGFloat, weight: Font.Weight) {
        switch self {
        case .largeTitle: (34, .regular)
        case .title: (28, .regular)
        case .title2: (22, .regular)
        case .title3: (20, .regular)
        case .headline: (17, .semibold)
        case .subheadline: (15, .regular)
        case .body: (17, .regular)
        case .callout: (16, .regular)
        case .footnote: (13, .regular)
        case .caption: (12, .regular)
        case .caption2: (11, .regular)
        default: (17, .regular)
        }
    }
}

/// The two choices, kept on this device, and read by whatever draws text, which is drawn
/// again when one changes. As on Android (`Fonts`).
@Observable
final class Typefaces: @unchecked Sendable {
    static let shared = Typefaces()

    private(set) var interface: Typeface
    /// Conversations come in Inter, unless something else was chosen.
    private(set) var chat: Typeface

    private static let interfaceKey = "font-interface"
    private static let chatKey = "font-chat"

    private init() {
        Self.takeIn()
        let kept = UserDefaults.standard
        interface = kept.string(forKey: Self.interfaceKey).flatMap(Typeface.init) ?? .roboto
        chat = kept.string(forKey: Self.chatKey).flatMap(Typeface.init) ?? .inter
        bars()
    }

    func chooseInterface(_ face: Typeface) {
        interface = face
        UserDefaults.standard.set(face.rawValue, forKey: Self.interfaceKey)
        bars()
    }

    func chooseChat(_ face: Typeface) {
        chat = face
        UserDefaults.standard.set(face.rawValue, forKey: Self.chatKey)
    }

    /// Takes the typefaces the app carries in, for this process: from then on they are
    /// asked for by their family's name, as the system's own are. No word of them in the
    /// app's Info.plist is needed for that.
    private static func takeIn() {
        guard let folder = Bundle.main.url(forResource: "fonts", withExtension: nil),
              let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil) else {
            NSLog("smaltino: the typefaces are not in the app")
            return
        }
        for file in files where file.pathExtension == "ttf" {
            var problem: Unmanaged<CFError>?
            if !CTFontManagerRegisterFontsForURL(file as CFURL, .process, &problem) {
                NSLog("smaltino: the typeface \(file.lastPathComponent) was not taken in: \(String(describing: problem?.takeRetainedValue()))")
            }
        }
        #if DEBUG
        // (A family asked for by a name iOS does not know comes in the system's typeface,
        // without a word: said here.)
        for face in Typeface.allCases where UIFont.fontNames(forFamilyName: face.family).isEmpty {
            NSLog("smaltino: the typeface \(face.title) is not known as \(face.family)")
        }
        #endif
    }

    /// What UIKit draws of the interface itself, over SwiftUI's pages: the titles in the
    /// bars over them, and the segments of a choice of a few. Told the interface's typeface,
    /// which a bar or a choice drawn from then on has. (Those on screen keep what they had
    /// until they are drawn anew: the settings' own title, until the settings are opened again.)
    private func bars() {
        let face = interface
        let title = UIFontMetrics(forTextStyle: .headline).scaledFont(for: face.uiFont(size: 17, weight: .semibold))
        let large = UIFontMetrics(forTextStyle: .largeTitle).scaledFont(for: face.uiFont(size: 34, weight: .bold))
        let segment = UIFontMetrics(forTextStyle: .footnote).scaledFont(for: face.uiFont(size: 13, weight: .medium))
        DispatchQueue.main.async {
            let bar = UINavigationBar.appearance()
            bar.titleTextAttributes = [.font: title]
            bar.largeTitleTextAttributes = [.font: large]
            UISegmentedControl.appearance().setTitleTextAttributes([.font: segment], for: .normal)
        }
    }
}

// The styles of text of this app's own views, in the typeface chosen for the interface.
// These stand in for SwiftUI's of the same names: a view of this app that asks for
// `.footnote` or `.headline` gets the one here, so that the whole interface follows the
// choice, as Material's type scale does on Android, without each view saying so. (SwiftUI's
// own, in the system's typeface, are still there as `Font.system(.footnote)` and the like.)
// What asks for no style at all has the body, from the top of the app (`Chosen`).
extension Font {
    static var largeTitle: Font { Typefaces.shared.interface.font(.largeTitle) }
    static var title: Font { Typefaces.shared.interface.font(.title) }
    static var title2: Font { Typefaces.shared.interface.font(.title2) }
    static var title3: Font { Typefaces.shared.interface.font(.title3) }
    static var headline: Font { Typefaces.shared.interface.font(.headline) }
    static var subheadline: Font { Typefaces.shared.interface.font(.subheadline) }
    static var body: Font { Typefaces.shared.interface.font(.body) }
    static var callout: Font { Typefaces.shared.interface.font(.callout) }
    static var footnote: Font { Typefaces.shared.interface.font(.footnote) }
    static var caption: Font { Typefaces.shared.interface.font(.caption) }
    static var caption2: Font { Typefaces.shared.interface.font(.caption2) }
}

// Material 3's roles of type (the design inventory's 6.1), by the names the web and Android
// give them, each said here once in one of iOS's styles above. iOS keeps its own sizes (a
// row's headline is 17 where Material's is 16), which grow with the device's size of text;
// what the roles take away is the mixing, a row's second line in one style here and another
// there. A view that has a role asks for it by its name.
extension Font {
    /// The wordmark on the sign-in page and the app's cover.
    static var headlineMedium: Font { Font.title }
    /// The lock's title, a call's name.
    static var headlineSmall: Font { Font.title2 }
    /// Page titles, full-screen headers.
    static var titleLarge: Font { Font.title3 }
    /// The bar of a room; sheet and dialog titles.
    static var titleMedium: Font { Font.headline }
    /// Section headers (SectionHeader.swift).
    static var titleSmall: Font { Font.subheadline.weight(.semibold) }
    /// A row's headline (ListRow.swift), messages, fields.
    static var bodyLarge: Font { Font.body }
    /// A row's supporting line, dialog text, banners.
    static var bodyMedium: Font { Font.subheadline }
    /// Help text, quiet lines.
    static var bodySmall: Font { Font.footnote }
    /// Buttons, chips, reactions.
    static var labelLarge: Font { Font.subheadline.weight(.medium) }
    /// Small headings in pickers; the time beside a hit.
    static var labelMedium: Font { Font.caption.weight(.medium) }
    /// Badges; what is known of a row at its end ("Admin").
    static var labelSmall: Font { Font.caption2.weight(.medium) }

    /// An emoji drawn as a picture `size` points across: a reaction where a picture stands (in
    /// who reacted), one to pick in the picker and the sign on its group's tab, those two
    /// devices compare, the hearts of an effect. In letters of that size, which the emoji font
    /// draws about as wide and high. Fixed, as a picture is, whatever the size of text: a
    /// picture, not words, so none of the roles above.
    static func emoji(drawnAt size: CGFloat) -> Font { .system(size: size) }
}

/// What is said in a conversation, and what is written in its box: in the typeface chosen
/// for that, in the measures it has of its own (Inter's 15 on 22, at the device's usual size
/// of text, and growing with it). A message of emoji and nothing else stays three times the
/// size of words, as Element shows one.
struct InChatWords: ViewModifier {
    var emojiOnly = false
    @ScaledMetric(relativeTo: .body) private var body17: CGFloat = 17

    @ViewBuilder func body(content: Content) -> some View {
        let face = Typefaces.shared.chat
        if emojiOnly {
            content.font(.system(size: body17 * 3))
        } else {
            let set = ChatSet(face, body: body17)
            content
                .font(.custom(face.family, fixedSize: set.size))
                .lineSpacing(set.between)
                .tracking(set.tracking)
        }
    }
}

/// The measures of what is said, worked out for the size the device's text is at: the
/// typeface's size, the room to leave between its lines, and between its letters.
struct ChatSet {
    let face: Typeface
    let size: CGFloat
    let between: CGFloat
    let tracking: CGFloat

    /// For a body of text that is `body` points where iOS sets its own.
    init(_ face: Typeface, body: CGFloat) {
        self.face = face
        guard let measures = face.measures else {
            size = body
            between = 0
            tracking = 0
            return
        }
        let grown = body / 17
        size = measures.size * grown
        // A line as high as the typeface's measures say: what the font's own lines lack of it.
        between = max(0, measures.line * grown - face.uiFont(size: size).lineHeight)
        tracking = measures.spacing * size
    }

    /// The same for UIKit's text (the box a message is written in): its font, the room
    /// between its letters, and a paragraph style that gives its lines their height.
    var attributes: [NSAttributedString.Key: Any] {
        var said: [NSAttributedString.Key: Any] = [.font: face.uiFont(size: size)]
        if tracking != 0 { said[.kern] = tracking }
        if between > 0 {
            let paragraph = NSMutableParagraphStyle()
            paragraph.lineSpacing = between
            said[.paragraphStyle] = paragraph
        }
        return said
    }
}

/// In the settings: the typeface of the interface and that of conversations, each from a
/// list that drops down, the one chosen shown in itself (the name of a typeface is its own
/// sample). As on Android (ui/Account.kt, `FontChoice`).
struct TypefaceSettings: View {
    var body: some View {
        let faces = Typefaces.shared
        Section {
            TypefaceChoice(title: t("Typeface of the interface"), id: "font-interface", chosen: faces.interface) {
                faces.chooseInterface($0)
            }
            TypefaceChoice(title: t("Typeface of conversations"), id: "font-chat", chosen: faces.chat) {
                faces.chooseChat($0)
            }
        }
    }
}

/// One of the two: its title, the one chosen, and the list of all of them.
private struct TypefaceChoice: View {
    let title: String
    /// How the tests know it; each typeface in its list is known as this and the typeface's id.
    let id: String
    let chosen: Typeface
    let choose: (Typeface) -> Void

    var body: some View {
        Menu {
            ForEach(Typeface.allCases) { face in
                Button { choose(face) } label: {
                    if face == chosen {
                        Label(face.title, systemImage: "checkmark")
                    } else {
                        Text(face.title)
                    }
                }
                .accessibilityIdentifier("\(id)-\(face.id)")
            }
        } label: {
            HStack(spacing: Space.s) {
                Text(title)
                    .foregroundStyle(Theme.onSurface)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(chosen.title)
                    .font(chosen.font(.body))
                    .lineLimit(1)
                    .fixedSize()
                    .accessibilityIdentifier("\(id)-chosen")
                Image(systemName: "chevron.up.chevron.down")
                    .font(.footnote.weight(.semibold))
                    .accessibilityHidden(true)
            }
            .contentShape(Rectangle())
        }
        .accessibilityIdentifier(id)
    }
}
