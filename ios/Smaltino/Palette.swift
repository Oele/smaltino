import SwiftUI

/// What the app draws in that is none of Material's roles: those are the theme's (`Theme`,
/// Theme.swift) and, in the conversation, its own (`InChat`), by the names Android and the
/// web give them. Here: black's raised surfaces, a person's or room's colour, the grounds of
/// one's own messages and of one that names the user, and the green of what is trusted, the
/// same as the web's and Android's. The grounds outside the conversation are iOS's own (its
/// grouped greys, its sheets) in smaltino's own theme, but where black was chosen, and a known
/// colour scheme's where one is (Looks.swift).
enum Palette {
    /// A page's or sheet's ground where something must hide what lies under it: iOS's own
    /// (white, or black by night) in smaltino's own theme, as Q1 of design step 9 keeps the
    /// system's grounds; black where black was chosen; a known scheme's surface (`Look.page`).
    /// The lock's cover, a banner over the room list, the labs of the tests.
    static var page: Color { Look.shared.page ?? Color(.systemBackground) }
    /// A card's ground that is iOS's own grey, or black's raised surface where black was
    /// chosen, or a known scheme's surface container: who ask to join, over the conversation;
    /// the security screen's card that starts over, and a recovery key shown.
    static var others: Color { Look.shared.cards ?? Color(.secondarySystemBackground) }
    /// A form's row in a sheet (`Asked`, Looks.swift's `solidRows`): iOS's own row, solid,
    /// in smaltino's own theme, where at half height iOS would draw it on glass; black's
    /// raised surface or a known scheme's surface container otherwise (`Look.cards`).
    static var formRow: Color { Look.shared.cards ?? Color(.secondarySystemGroupedBackground) }
    /// A raised surface where black was chosen (Looks.swift): only just lighter than the
    /// black it lies on, as on Android (Theme.kt, `BlackColors`) and the web.
    static let raised = Color(red: 0x11 / 255, green: 0x11 / 255, blue: 0x11 / 255)
    /// Raised higher where black was chosen: a banner's info tone, as Android's
    /// `surfaceContainerHigh` and the web's are in black.
    static let raisedHigh = Color(red: 0x1A / 255, green: 0x1A / 255, blue: 0x1A / 255)
    /// Higher still where black was chosen: a search with the keyboard (SearchField), as
    /// Android's `surfaceContainerHighest` and the web's are in black.
    static let raisedHighest = Color(red: 0x22 / 255, green: 0x22 / 255, blue: 0x22 / 255)

    /// The colour of a person or room by its ID (its `Hue`'s ink): their name is written in
    /// it. The same everywhere it is shown, and on the web and Android.
    static func of(_ id: String) -> Color { Hue.of(id).ink }

    /// Behind one's own messages: a step beyond everyone else's, in smaltino's own in grey. The
    /// theme's (Theme.swift), as Android's `ownGround` (Room.kt) and the web's.
    static var ownGround: Color { ThemeRoles.chosen.inChatOwn }
    /// Behind a message that names the user: the theme's container colour
    /// (`Theme.primaryContainer`); in smaltino's own by night 60% of it over the black, where
    /// at full strength it glared. The theme's, as on the web and Android (`mentionColour`).
    static var mentionGround: Color { ThemeRoles.chosen.inChatMention }
    /// Green, for what the account vouches for: a device verified, a code set, a sign-in
    /// done. Readable on the surface, light or dark; Android's `goodColour` (Account.kt).
    static let good = Color(light: 0x1D6B33, dark: 0x8FD6A0)
    /// The accent on iOS's glass: a bar's buttons (a sheet's Cancel and Done, `onGlass()`),
    /// on a capsule of glass from iOS 26 on, by night a grey lighter than any of the theme's
    /// grounds (up to #6F6F6F), on which the theme's accent fell to 3:1. The theme's accent
    /// where it holds 4.5:1 on that glass (by day, and on the web and Android, which have no
    /// glass); else that accent made lighter in its own hue until it does: by night a pale
    /// tint of it (Theme.swift, made by scripts/make-theme.sh from pairs.json's `glass`).
    static var glassAccent: Color { ThemeRoles.chosen.glassAccent }
    /// The accent under iOS's own white words: iOS's calendar fills today, when it is the day
    /// chosen, with the accent and writes its digits over it in white whatever the accent is
    /// (on the gold by night that was 1.7:1). The theme's accent where white holds 4.6:1 on
    /// it (by day, in smaltino's own); else that accent made darker in its own hue until it
    /// does, the lightest such tone (Theme.swift, made by scripts/make-theme.sh from
    /// pairs.json's `white`). Android's calendar has onPrimary on primary instead, and the
    /// web's is the browser's own.
    static var accentUnderWhite: Color { ThemeRoles.chosen.accentUnderWhite }
}

extension View {
    /// The accent of an iOS calendar that holds `day`. iOS marks today in its accent (its
    /// digits, a faint disk) and fills the day chosen with it, but writes white over that fill
    /// when today is the day chosen, whatever the accent: on a light accent (the gold by night)
    /// the digits went (1.7:1). So `Palette.accentUnderWhite` while today is the day held, and
    /// the theme's own accent while another day is, which marks today's digits readably on the
    /// calendar's ground. For every calendar of the app: the conversation's, of a day to go to,
    /// and those the forms' date fields open (`DateField`), whose own words are not in it.
    /// (iOS's own today: the device's date, as iOS marks it, not `Days.now`.)
    func calendarAccent(holding day: Date) -> some View {
        tint(Calendar.current.isDateInToday(day) ? Palette.accentUnderWhite : Theme.primary)
    }
}

/// The conversation's own colours, and those of the box it is written in and of what opens in
/// the box's place (the picker, commands, the formatting bar, drafts), the theme's for it
/// (Theme.swift): in smaltino's own black on white, white on black in the dark (and in black),
/// starker than its greys; in a known colour scheme the scheme's own
/// (the design lead, 2026-11-28). Material's neutral roles by their names, the same as
/// Android's `InChatColours` (Theme.kt) and the web's (styles.css, the block for `.messages`).
/// Its accents (links, marks, buttons) are the theme's; so is a sheet opened from the
/// conversation, as on Android.
enum InChat {
    /// The conversation's ground, the box's, a link card's.
    static var surface: Color { ThemeRoles.chosen.inChatSurface }
    /// Typed words, the box's drawings, and its edge while it is written in.
    static var onSurface: Color { ThemeRoles.chosen.inChatOnSurface }
    /// A picture's ground while it loads.
    static var surfaceVariant: Color { ThemeRoles.chosen.inChatSurfaceVariant }
    /// Behind other people's messages, and the drafts above the box.
    static var surfaceContainerHigh: Color { ThemeRoles.chosen.inChatSurfaceContainerHigh }
    /// A place without its map.
    static var surfaceContainerHighest: Color { ThemeRoles.chosen.inChatSurfaceContainerHighest }
    /// What is said of a message rather than in it: its time, a day's line, who is typing.
    static var onSurfaceVariant: Color { ThemeRoles.chosen.inChatOnSurfaceVariant }
    /// The edge of the box a message is written in.
    static var outline: Color { ThemeRoles.chosen.inChatOutline }
    /// The thin edge of what lies on a message or by it (a reaction, a thread's summary,
    /// code, a poll's answer).
    static var outlineVariant: Color { ThemeRoles.chosen.inChatOutlineVariant }
}

private struct InChatKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// Whether what is drawn here takes the conversation's own colours (`InChat`) rather than
    /// the theme's: true in the box and what opens in its place (RoomView), not in a sheet
    /// opened from a message. Read by what is drawn both there and in a sheet (the picker's
    /// emoji, GIFs and stickers).
    var inChat: Bool {
        get { self[InChatKey.self] }
        set { self[InChatKey.self] = newValue }
    }
}

/// A colour for each person and room, as Element gives them: one of six, picked by their
/// Matrix ID, so that it is the same everywhere and on every device. A name is written in
/// `ink`, and a circle that stands in for a missing picture has its letter in `ink` on
/// `ground`, a lighter shade of the same (a darker one by night). The web picks the same way
/// with the same colours (hue.ts, styles.css `.hue-1` to `.hue-6`), and so does Android
/// (Hues.kt). Until 24 November 2026 iOS had eight colours of its own, the letter in white.
struct Hue {
    let ink: Color
    let ground: Color

    private static let all: [Hue] = [
        Hue(ink: Color(light: 0x005C45, dark: 0x6FE0B5), ground: Color(light: 0xD9F4E7, dark: 0x0F3D2E)),
        Hue(ink: Color(light: 0x0B55B3, dark: 0x8FBCFF), ground: Color(light: 0xDBE9FF, dark: 0x12305C)),
        Hue(ink: Color(light: 0x6B2FC5, dark: 0xC3A3FF), ground: Color(light: 0xEBE2FF, dark: 0x32205E)),
        Hue(ink: Color(light: 0xA80D55, dark: 0xFF9CC2), ground: Color(light: 0xFFE0EC, dark: 0x521230)),
        Hue(ink: Color(light: 0x8A3B00, dark: 0xFFB980), ground: Color(light: 0xFFE5CC, dark: 0x4A2508)),
        Hue(ink: Color(light: 0x00627A, dark: 0x7FD9EC), ground: Color(light: 0xD5F1F6, dark: 0x0D3A45)),
    ]

    /// The hue of `id`: of the number Java's `String.hashCode` makes of its UTF-16 letters
    /// (what Android works out; the web does the same sum), the size of it, modulo six.
    static func of(_ id: String) -> Hue {
        var hash: Int32 = 0
        for unit in id.utf16 { hash = hash &* 31 &+ Int32(unit) }
        return all[Int(abs(Int64(hash)) % 6)]
    }
}

extension RoomSummary {
    /// Whose colour the letter of the room's picture has (`Hue`): the other person's in a
    /// conversation of two (or who invites to one), so that they have one colour in the list,
    /// over the conversation, by their messages and on the page about them; else the room's own.
    var pictureId: String { directWith ?? (isDirect ? inviter?.userId : nil) ?? id }
}

extension Color {
    /// A colour that is `light` by day and `dark` by night (black too), each as 0xRRGGBB.
    init(light: UInt32, dark: UInt32) {
        func made(_ value: UInt32) -> UIColor {
            UIColor(red: CGFloat((value >> 16) & 0xFF) / 255, green: CGFloat((value >> 8) & 0xFF) / 255,
                    blue: CGFloat(value & 0xFF) / 255, alpha: 1)
        }
        self.init(UIColor { $0.userInterfaceStyle == .dark ? made(dark) : made(light) })
    }
}

/// The letter that stands for someone or something without a picture: the first of its
/// name, a leading "@", "#" or "!" left out, as a capital; "?" for no name. As on Android
/// (Words.kt, `initial`) and the web (format.ts).
func initial(of name: String) -> String {
    let plain = ["@", "#", "!"].contains(name.first.map(String.init) ?? "") ? name.dropFirst() : Substring(name)
    return plain.first.map { String($0).uppercased() } ?? "?"
}

/// A round picture for a room or person: theirs where there is one, else their initial
/// in their colour, on a lighter ground of it (`Hue`).
struct Avatar: View {
    let session: Session
    let id: String
    let name: String
    let mxc: String?
    var size: CGFloat = 40

    @State private var image: UIImage?

    var body: some View {
        ZStack {
            if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                let hue = Hue.of(id)
                hue.ground
                Text(initial(of: name)).font(.system(size: size * 0.44, weight: .semibold)).foregroundStyle(hue.ink)
                    // (Part of the picture, sized with it: the accessibility audit, which still
                    // measures it, knows it by this name: ios/SmaltinoUITests/Audit.swift.)
                    .accessibilityIdentifier("initial")
            }
        }
        .frame(width: size, height: size)
        .clipShape(Circle())
        .accessibilityHidden(true)
        .task(id: mxc) {
            guard let mxc else { image = nil; return }
            image = await session.avatar(mxc, size: size)
        }
    }
}
