import SwiftUI

// Made by scripts/make-theme.sh: Material 3's colour roles, and the conversation's own, for
// every theme in light and dark, the same as the web client's (web/src/theme.css) and
// Android's (ui/Colors.kt). Not written by hand. What the app draws in is named from these
// in Palette.swift.

/// Material 3's colour roles, by the names Compose gives them, of the theme chosen
/// (Look.shared): each light by day and dark by night (and in black).
enum Theme {
    static var primary: Color { ThemeRoles.chosen.primary }
    static var onPrimary: Color { ThemeRoles.chosen.onPrimary }
    static var primaryContainer: Color { ThemeRoles.chosen.primaryContainer }
    static var onPrimaryContainer: Color { ThemeRoles.chosen.onPrimaryContainer }
    static var inversePrimary: Color { ThemeRoles.chosen.inversePrimary }
    static var secondary: Color { ThemeRoles.chosen.secondary }
    static var onSecondary: Color { ThemeRoles.chosen.onSecondary }
    static var secondaryContainer: Color { ThemeRoles.chosen.secondaryContainer }
    static var onSecondaryContainer: Color { ThemeRoles.chosen.onSecondaryContainer }
    static var tertiary: Color { ThemeRoles.chosen.tertiary }
    static var onTertiary: Color { ThemeRoles.chosen.onTertiary }
    static var tertiaryContainer: Color { ThemeRoles.chosen.tertiaryContainer }
    static var onTertiaryContainer: Color { ThemeRoles.chosen.onTertiaryContainer }
    static var background: Color { ThemeRoles.chosen.background }
    static var onBackground: Color { ThemeRoles.chosen.onBackground }
    static var surface: Color { ThemeRoles.chosen.surface }
    static var onSurface: Color { ThemeRoles.chosen.onSurface }
    static var surfaceVariant: Color { ThemeRoles.chosen.surfaceVariant }
    static var onSurfaceVariant: Color { ThemeRoles.chosen.onSurfaceVariant }
    static var surfaceTint: Color { ThemeRoles.chosen.surfaceTint }
    static var inverseSurface: Color { ThemeRoles.chosen.inverseSurface }
    static var inverseOnSurface: Color { ThemeRoles.chosen.inverseOnSurface }
    static var error: Color { ThemeRoles.chosen.error }
    static var onError: Color { ThemeRoles.chosen.onError }
    static var errorContainer: Color { ThemeRoles.chosen.errorContainer }
    static var onErrorContainer: Color { ThemeRoles.chosen.onErrorContainer }
    static var outline: Color { ThemeRoles.chosen.outline }
    static var outlineVariant: Color { ThemeRoles.chosen.outlineVariant }
    static var scrim: Color { ThemeRoles.chosen.scrim }
    static var surfaceBright: Color { ThemeRoles.chosen.surfaceBright }
    static var surfaceDim: Color { ThemeRoles.chosen.surfaceDim }
    static var surfaceContainer: Color { ThemeRoles.chosen.surfaceContainer }
    static var surfaceContainerHigh: Color { ThemeRoles.chosen.surfaceContainerHigh }
    static var surfaceContainerHighest: Color { ThemeRoles.chosen.surfaceContainerHighest }
    static var surfaceContainerLow: Color { ThemeRoles.chosen.surfaceContainerLow }
    static var surfaceContainerLowest: Color { ThemeRoles.chosen.surfaceContainerLowest }
}

/// One theme's colours: Material's roles, the conversation's own (`InChat`), the accent on
/// iOS's glass (`glassAccent`, Palette.swift) and the accent under iOS's own white words
/// (`accentUnderWhite`, Palette.swift), each light by day and dark by night; a theme
/// that is dark only has its dark ones in both. (A class: the chosen one is handed out at every
/// colour drawn, by reference.)
final class ThemeRoles: Sendable {
    let primary: Color
    let onPrimary: Color
    let primaryContainer: Color
    let onPrimaryContainer: Color
    let inversePrimary: Color
    let secondary: Color
    let onSecondary: Color
    let secondaryContainer: Color
    let onSecondaryContainer: Color
    let tertiary: Color
    let onTertiary: Color
    let tertiaryContainer: Color
    let onTertiaryContainer: Color
    let background: Color
    let onBackground: Color
    let surface: Color
    let onSurface: Color
    let surfaceVariant: Color
    let onSurfaceVariant: Color
    let surfaceTint: Color
    let inverseSurface: Color
    let inverseOnSurface: Color
    let error: Color
    let onError: Color
    let errorContainer: Color
    let onErrorContainer: Color
    let outline: Color
    let outlineVariant: Color
    let scrim: Color
    let surfaceBright: Color
    let surfaceDim: Color
    let surfaceContainer: Color
    let surfaceContainerHigh: Color
    let surfaceContainerHighest: Color
    let surfaceContainerLow: Color
    let surfaceContainerLowest: Color
    let inChatSurface: Color
    let inChatOnSurface: Color
    let inChatSurfaceVariant: Color
    let inChatOnSurfaceVariant: Color
    let inChatOutline: Color
    let inChatOutlineVariant: Color
    let inChatSurfaceContainerLowest: Color
    let inChatSurfaceContainerLow: Color
    let inChatSurfaceContainer: Color
    let inChatSurfaceContainerHigh: Color
    let inChatSurfaceContainerHighest: Color
    let inChatSurfaceBright: Color
    let inChatSurfaceDim: Color
    let inChatOwn: Color
    let inChatMention: Color
    let glassAccent: Color
    let accentUnderWhite: Color

    init(
        primary: Color,
        onPrimary: Color,
        primaryContainer: Color,
        onPrimaryContainer: Color,
        inversePrimary: Color,
        secondary: Color,
        onSecondary: Color,
        secondaryContainer: Color,
        onSecondaryContainer: Color,
        tertiary: Color,
        onTertiary: Color,
        tertiaryContainer: Color,
        onTertiaryContainer: Color,
        background: Color,
        onBackground: Color,
        surface: Color,
        onSurface: Color,
        surfaceVariant: Color,
        onSurfaceVariant: Color,
        surfaceTint: Color,
        inverseSurface: Color,
        inverseOnSurface: Color,
        error: Color,
        onError: Color,
        errorContainer: Color,
        onErrorContainer: Color,
        outline: Color,
        outlineVariant: Color,
        scrim: Color,
        surfaceBright: Color,
        surfaceDim: Color,
        surfaceContainer: Color,
        surfaceContainerHigh: Color,
        surfaceContainerHighest: Color,
        surfaceContainerLow: Color,
        surfaceContainerLowest: Color,
        inChatSurface: Color,
        inChatOnSurface: Color,
        inChatSurfaceVariant: Color,
        inChatOnSurfaceVariant: Color,
        inChatOutline: Color,
        inChatOutlineVariant: Color,
        inChatSurfaceContainerLowest: Color,
        inChatSurfaceContainerLow: Color,
        inChatSurfaceContainer: Color,
        inChatSurfaceContainerHigh: Color,
        inChatSurfaceContainerHighest: Color,
        inChatSurfaceBright: Color,
        inChatSurfaceDim: Color,
        inChatOwn: Color,
        inChatMention: Color,
        glassAccent: Color,
        accentUnderWhite: Color
    ) {
        self.primary = primary
        self.onPrimary = onPrimary
        self.primaryContainer = primaryContainer
        self.onPrimaryContainer = onPrimaryContainer
        self.inversePrimary = inversePrimary
        self.secondary = secondary
        self.onSecondary = onSecondary
        self.secondaryContainer = secondaryContainer
        self.onSecondaryContainer = onSecondaryContainer
        self.tertiary = tertiary
        self.onTertiary = onTertiary
        self.tertiaryContainer = tertiaryContainer
        self.onTertiaryContainer = onTertiaryContainer
        self.background = background
        self.onBackground = onBackground
        self.surface = surface
        self.onSurface = onSurface
        self.surfaceVariant = surfaceVariant
        self.onSurfaceVariant = onSurfaceVariant
        self.surfaceTint = surfaceTint
        self.inverseSurface = inverseSurface
        self.inverseOnSurface = inverseOnSurface
        self.error = error
        self.onError = onError
        self.errorContainer = errorContainer
        self.onErrorContainer = onErrorContainer
        self.outline = outline
        self.outlineVariant = outlineVariant
        self.scrim = scrim
        self.surfaceBright = surfaceBright
        self.surfaceDim = surfaceDim
        self.surfaceContainer = surfaceContainer
        self.surfaceContainerHigh = surfaceContainerHigh
        self.surfaceContainerHighest = surfaceContainerHighest
        self.surfaceContainerLow = surfaceContainerLow
        self.surfaceContainerLowest = surfaceContainerLowest
        self.inChatSurface = inChatSurface
        self.inChatOnSurface = inChatOnSurface
        self.inChatSurfaceVariant = inChatSurfaceVariant
        self.inChatOnSurfaceVariant = inChatOnSurfaceVariant
        self.inChatOutline = inChatOutline
        self.inChatOutlineVariant = inChatOutlineVariant
        self.inChatSurfaceContainerLowest = inChatSurfaceContainerLowest
        self.inChatSurfaceContainerLow = inChatSurfaceContainerLow
        self.inChatSurfaceContainer = inChatSurfaceContainer
        self.inChatSurfaceContainerHigh = inChatSurfaceContainerHigh
        self.inChatSurfaceContainerHighest = inChatSurfaceContainerHighest
        self.inChatSurfaceBright = inChatSurfaceBright
        self.inChatSurfaceDim = inChatSurfaceDim
        self.inChatOwn = inChatOwn
        self.inChatMention = inChatMention
        self.glassAccent = glassAccent
        self.accentUnderWhite = accentUnderWhite
    }

    /// The colours of `theme` (smaltino's with `accent`); smaltino's own with the gold for a
    /// name not known.
    static func of(theme: String, accent: String) -> ThemeRoles {
        switch theme {
        case "solarized": solarized
        case "gruvbox": gruvbox
        case "catppuccin": catppuccin
        case "nord": nord
        case "dracula": dracula
        case "one-dark": oneDark
        case "tokyo-night": tokyoNight
        default:
            switch accent {
            case "orange": smaltinoOrange
            case "rose": smaltinoRose
            case "purple": smaltinoPurple
            case "blue": smaltinoBlue
            case "teal": smaltinoTeal
            case "green": smaltinoGreen
            default: smaltinoGold
            }
        }
    }

    /// A theme's ground and accent, for a sample of it in the settings.
    struct Sample {
        let ground: UInt32
        let accent: UInt32
    }

    /// A theme the settings offer: as the account keeps it, by its makers' name (not
    /// translated), whether it comes in light, and a sample of it in light (nil where it has
    /// none) and dark.
    struct Offered: Identifiable {
        let id: String
        let name: String
        let light: Bool
        let sampleLight: Sample?
        let sampleDark: Sample
    }

    /// One of smaltino's accents: as the account keeps it, in English for t(), and a sample in
    /// light and dark.
    struct Accent: Identifiable {
        let id: String
        let name: String
        let sampleLight: Sample
        let sampleDark: Sample
    }

    static let offered: [Offered] = [
        Offered(id: "smaltino", name: "Smaltino", light: true, sampleLight: Sample(ground: 0xF9F9F9, accent: 0x7E570F), sampleDark: Sample(ground: 0x131313, accent: 0xF3BD6E)),
        Offered(id: "solarized", name: "Solarized", light: true, sampleLight: Sample(ground: 0xFDF6E3, accent: 0x005F96), sampleDark: Sample(ground: 0x002B36, accent: 0x58B0FA)),
        Offered(id: "gruvbox", name: "Gruvbox", light: true, sampleLight: Sample(ground: 0xFBF1C7, accent: 0x9F3300), sampleDark: Sample(ground: 0x282828, accent: 0xFF9246)),
        Offered(id: "catppuccin", name: "Catppuccin", light: true, sampleLight: Sample(ground: 0xEFF1F5, accent: 0x761DDD), sampleDark: Sample(ground: 0x1E1E2E, accent: 0xCEA9FA)),
        Offered(id: "nord", name: "Nord", light: false, sampleLight: nil, sampleDark: Sample(ground: 0x2E3440, accent: 0x9BD3E4)),
        Offered(id: "dracula", name: "Dracula", light: false, sampleLight: nil, sampleDark: Sample(ground: 0x282A36, accent: 0xCBA6FF)),
        Offered(id: "one-dark", name: "One Dark", light: false, sampleLight: nil, sampleDark: Sample(ground: 0x282C34, accent: 0x8FC9FF)),
        Offered(id: "tokyo-night", name: "Tokyo Night", light: false, sampleLight: nil, sampleDark: Sample(ground: 0x1A1B26, accent: 0x7DA5FA)),
    ]

    static let accents: [Accent] = [
        Accent(id: "gold", name: "Gold", sampleLight: Sample(ground: 0xF9F9F9, accent: 0x7E570F), sampleDark: Sample(ground: 0x131313, accent: 0xF3BD6E)),
        Accent(id: "orange", name: "Orange", sampleLight: Sample(ground: 0xF9F9F9, accent: 0x8C4F26), sampleDark: Sample(ground: 0x131313, accent: 0xFFB68B)),
        Accent(id: "rose", name: "Rose", sampleLight: Sample(ground: 0xF9F9F9, accent: 0x8D4A5D), sampleDark: Sample(ground: 0x131313, accent: 0xFFB1C4)),
        Accent(id: "purple", name: "Purple", sampleLight: Sample(ground: 0xF9F9F9, accent: 0x6D538B), sampleDark: Sample(ground: 0x131313, accent: 0xD8BAFA)),
        Accent(id: "blue", name: "Blue", sampleLight: Sample(ground: 0xF9F9F9, accent: 0x475D92), sampleDark: Sample(ground: 0x131313, accent: 0xB0C6FF)),
        Accent(id: "teal", name: "Teal", sampleLight: Sample(ground: 0xF9F9F9, accent: 0x006A6A), sampleDark: Sample(ground: 0x131313, accent: 0x80D5D4)),
        Accent(id: "green", name: "Green", sampleLight: Sample(ground: 0xF9F9F9, accent: 0x3B6939), sampleDark: Sample(ground: 0x131313, accent: 0xA1D39A)),
    ]

    static let smaltinoGold = ThemeRoles(
        primary: Color(light: 0x7E570F, dark: 0xF3BD6E),
        onPrimary: Color(light: 0xFFFFFF, dark: 0x442B00),
        primaryContainer: Color(light: 0xFFDDB1, dark: 0x614000),
        onPrimaryContainer: Color(light: 0x614000, dark: 0xFFDDB1),
        inversePrimary: Color(light: 0xF3BD6E, dark: 0x7E570F),
        secondary: Color(light: 0x6F5B40, dark: 0xDCC3A1),
        onSecondary: Color(light: 0xFFFFFF, dark: 0x3D2E16),
        secondaryContainer: Color(light: 0xFADEBC, dark: 0x56442A),
        onSecondaryContainer: Color(light: 0x56442A, dark: 0xFADEBC),
        tertiary: Color(light: 0x506441, dark: 0xB7CEA2),
        onTertiary: Color(light: 0xFFFFFF, dark: 0x233516),
        tertiaryContainer: Color(light: 0xD3EABD, dark: 0x374A29),
        onTertiaryContainer: Color(light: 0x394C2B, dark: 0xD3EABD),
        background: Color(light: 0xF9F9F9, dark: 0x131313),
        onBackground: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surface: Color(light: 0xF9F9F9, dark: 0x131313),
        onSurface: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surfaceVariant: Color(light: 0xE2E2E2, dark: 0x474747),
        onSurfaceVariant: Color(light: 0x474747, dark: 0xC6C6C6),
        surfaceTint: Color(light: 0x7E570F, dark: 0xF3BD6E),
        inverseSurface: Color(light: 0x303030, dark: 0xE2E2E2),
        inverseOnSurface: Color(light: 0xF1F1F1, dark: 0x303030),
        error: Color(light: 0xBA1A1A, dark: 0xFFB4AB),
        onError: Color(light: 0xFFFFFF, dark: 0x690005),
        errorContainer: Color(light: 0xFFDAD6, dark: 0x93000A),
        onErrorContainer: Color(light: 0x93000A, dark: 0xFFDAD6),
        outline: Color(light: 0x777777, dark: 0x919191),
        outlineVariant: Color(light: 0xC6C6C6, dark: 0x474747),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xF9F9F9, dark: 0x393939),
        surfaceDim: Color(light: 0xDADADA, dark: 0x131313),
        surfaceContainer: Color(light: 0xEEEEEE, dark: 0x1F1F1F),
        surfaceContainerHigh: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        surfaceContainerHighest: Color(light: 0xE2E2E2, dark: 0x353535),
        surfaceContainerLow: Color(light: 0xF3F3F3, dark: 0x1B1B1B),
        surfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x0E0E0E),
        inChatSurface: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatOnSurface: Color(light: 0x000000, dark: 0xFFFFFF),
        inChatSurfaceVariant: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        inChatOnSurfaceVariant: Color(light: 0x5E5E5E, dark: 0xB3B3B3),
        inChatOutline: Color(light: 0x8A8A8A, dark: 0x8A8A8A),
        inChatOutlineVariant: Color(light: 0xD4D4D4, dark: 0x3A3A3A),
        inChatSurfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatSurfaceContainerLow: Color(light: 0xF7F7F7, dark: 0x121212),
        inChatSurfaceContainer: Color(light: 0xF2F2F2, dark: 0x1A1A1A),
        inChatSurfaceContainerHigh: Color(light: 0xECECEC, dark: 0x242424),
        inChatSurfaceContainerHighest: Color(light: 0xE6E6E6, dark: 0x2E2E2E),
        inChatSurfaceBright: Color(light: 0xFFFFFF, dark: 0x2E2E2E),
        inChatSurfaceDim: Color(light: 0xDEDEDE, dark: 0x000000),
        inChatOwn: Color(light: 0xDFDFDF, dark: 0x313131),
        inChatMention: Color(light: 0xFFDDB1, dark: 0x3A2600),
        glassAccent: Color(light: 0x7E570F, dark: 0xFFF1E3),
        accentUnderWhite: Color(light: 0x7E570F, dark: 0x986C25)
    )

    static let smaltinoOrange = ThemeRoles(
        primary: Color(light: 0x8C4F26, dark: 0xFFB68B),
        onPrimary: Color(light: 0xFFFFFF, dark: 0x522300),
        primaryContainer: Color(light: 0xFFDBC8, dark: 0x6F3811),
        onPrimaryContainer: Color(light: 0x6F3811, dark: 0xFFDBC8),
        inversePrimary: Color(light: 0xFFB68B, dark: 0x8C4F26),
        secondary: Color(light: 0x765847, dark: 0xE5BFAA),
        onSecondary: Color(light: 0xFFFFFF, dark: 0x432B1C),
        secondaryContainer: Color(light: 0xFFDBC8, dark: 0x5C4131),
        onSecondaryContainer: Color(light: 0x5C4131, dark: 0xFFDBC8),
        tertiary: Color(light: 0x626033, dark: 0xCCC992),
        onTertiary: Color(light: 0xFFFFFF, dark: 0x333209),
        tertiaryContainer: Color(light: 0xE8E5AC, dark: 0x48471C),
        onTertiaryContainer: Color(light: 0x4A491E, dark: 0xE8E5AC),
        background: Color(light: 0xF9F9F9, dark: 0x131313),
        onBackground: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surface: Color(light: 0xF9F9F9, dark: 0x131313),
        onSurface: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surfaceVariant: Color(light: 0xE2E2E2, dark: 0x474747),
        onSurfaceVariant: Color(light: 0x474747, dark: 0xC6C6C6),
        surfaceTint: Color(light: 0x8C4F26, dark: 0xFFB68B),
        inverseSurface: Color(light: 0x303030, dark: 0xE2E2E2),
        inverseOnSurface: Color(light: 0xF1F1F1, dark: 0x303030),
        error: Color(light: 0xBA1A1A, dark: 0xFFB4AB),
        onError: Color(light: 0xFFFFFF, dark: 0x690005),
        errorContainer: Color(light: 0xFFDAD6, dark: 0x93000A),
        onErrorContainer: Color(light: 0x93000A, dark: 0xFFDAD6),
        outline: Color(light: 0x777777, dark: 0x919191),
        outlineVariant: Color(light: 0xC6C6C6, dark: 0x474747),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xF9F9F9, dark: 0x393939),
        surfaceDim: Color(light: 0xDADADA, dark: 0x131313),
        surfaceContainer: Color(light: 0xEEEEEE, dark: 0x1F1F1F),
        surfaceContainerHigh: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        surfaceContainerHighest: Color(light: 0xE2E2E2, dark: 0x353535),
        surfaceContainerLow: Color(light: 0xF3F3F3, dark: 0x1B1B1B),
        surfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x0E0E0E),
        inChatSurface: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatOnSurface: Color(light: 0x000000, dark: 0xFFFFFF),
        inChatSurfaceVariant: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        inChatOnSurfaceVariant: Color(light: 0x5E5E5E, dark: 0xB3B3B3),
        inChatOutline: Color(light: 0x8A8A8A, dark: 0x8A8A8A),
        inChatOutlineVariant: Color(light: 0xD4D4D4, dark: 0x3A3A3A),
        inChatSurfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatSurfaceContainerLow: Color(light: 0xF7F7F7, dark: 0x121212),
        inChatSurfaceContainer: Color(light: 0xF2F2F2, dark: 0x1A1A1A),
        inChatSurfaceContainerHigh: Color(light: 0xECECEC, dark: 0x242424),
        inChatSurfaceContainerHighest: Color(light: 0xE6E6E6, dark: 0x2E2E2E),
        inChatSurfaceBright: Color(light: 0xFFFFFF, dark: 0x2E2E2E),
        inChatSurfaceDim: Color(light: 0xDEDEDE, dark: 0x000000),
        inChatOwn: Color(light: 0xDFDFDF, dark: 0x313131),
        inChatMention: Color(light: 0xFFDBC8, dark: 0x43220A),
        glassAccent: Color(light: 0x8C4F26, dark: 0xFFF1EA),
        accentUnderWhite: Color(light: 0x8C4F26, dark: 0xA26641)
    )

    static let smaltinoRose = ThemeRoles(
        primary: Color(light: 0x8D4A5D, dark: 0xFFB1C4),
        onPrimary: Color(light: 0xFFFFFF, dark: 0x551D2F),
        primaryContainer: Color(light: 0xFFD9E1, dark: 0x703345),
        onPrimaryContainer: Color(light: 0x703345, dark: 0xFFD9E1),
        inversePrimary: Color(light: 0xFFB1C4, dark: 0x8D4A5D),
        secondary: Color(light: 0x75565D, dark: 0xE3BDC5),
        onSecondary: Color(light: 0xFFFFFF, dark: 0x422930),
        secondaryContainer: Color(light: 0xFFD9E1, dark: 0x5B3F46),
        onSecondaryContainer: Color(light: 0x5B3F46, dark: 0xFFD9E1),
        tertiary: Color(light: 0x7B5733, dark: 0xEDBD92),
        onTertiary: Color(light: 0xFFFFFF, dark: 0x472A0A),
        tertiaryContainer: Color(light: 0xFFDCBF, dark: 0x5E3E1C),
        onTertiaryContainer: Color(light: 0x61401E, dark: 0xFFDCBF),
        background: Color(light: 0xF9F9F9, dark: 0x131313),
        onBackground: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surface: Color(light: 0xF9F9F9, dark: 0x131313),
        onSurface: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surfaceVariant: Color(light: 0xE2E2E2, dark: 0x474747),
        onSurfaceVariant: Color(light: 0x474747, dark: 0xC6C6C6),
        surfaceTint: Color(light: 0x8D4A5D, dark: 0xFFB1C4),
        inverseSurface: Color(light: 0x303030, dark: 0xE2E2E2),
        inverseOnSurface: Color(light: 0xF1F1F1, dark: 0x303030),
        error: Color(light: 0xBA1A1A, dark: 0xFFB4AB),
        onError: Color(light: 0xFFFFFF, dark: 0x690005),
        errorContainer: Color(light: 0xFFDAD6, dark: 0x93000A),
        onErrorContainer: Color(light: 0x93000A, dark: 0xFFDAD6),
        outline: Color(light: 0x777777, dark: 0x919191),
        outlineVariant: Color(light: 0xC6C6C6, dark: 0x474747),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xF9F9F9, dark: 0x393939),
        surfaceDim: Color(light: 0xDADADA, dark: 0x131313),
        surfaceContainer: Color(light: 0xEEEEEE, dark: 0x1F1F1F),
        surfaceContainerHigh: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        surfaceContainerHighest: Color(light: 0xE2E2E2, dark: 0x353535),
        surfaceContainerLow: Color(light: 0xF3F3F3, dark: 0x1B1B1B),
        surfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x0E0E0E),
        inChatSurface: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatOnSurface: Color(light: 0x000000, dark: 0xFFFFFF),
        inChatSurfaceVariant: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        inChatOnSurfaceVariant: Color(light: 0x5E5E5E, dark: 0xB3B3B3),
        inChatOutline: Color(light: 0x8A8A8A, dark: 0x8A8A8A),
        inChatOutlineVariant: Color(light: 0xD4D4D4, dark: 0x3A3A3A),
        inChatSurfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatSurfaceContainerLow: Color(light: 0xF7F7F7, dark: 0x121212),
        inChatSurfaceContainer: Color(light: 0xF2F2F2, dark: 0x1A1A1A),
        inChatSurfaceContainerHigh: Color(light: 0xECECEC, dark: 0x242424),
        inChatSurfaceContainerHighest: Color(light: 0xE6E6E6, dark: 0x2E2E2E),
        inChatSurfaceBright: Color(light: 0xFFFFFF, dark: 0x2E2E2E),
        inChatSurfaceDim: Color(light: 0xDEDEDE, dark: 0x000000),
        inChatOwn: Color(light: 0xDFDFDF, dark: 0x313131),
        inChatMention: Color(light: 0xFFD9E1, dark: 0x431F29),
        glassAccent: Color(light: 0x8D4A5D, dark: 0xFFF0F2),
        accentUnderWhite: Color(light: 0x8D4A5D, dark: 0xA36173)
    )

    static let smaltinoPurple = ThemeRoles(
        primary: Color(light: 0x6D538B, dark: 0xD8BAFA),
        onPrimary: Color(light: 0xFFFFFF, dark: 0x3D245A),
        primaryContainer: Color(light: 0xEEDBFF, dark: 0x543B72),
        onPrimaryContainer: Color(light: 0x543B72, dark: 0xEEDBFF),
        inversePrimary: Color(light: 0xD8BAFA, dark: 0x6D538B),
        secondary: Color(light: 0x655A6F, dark: 0xCFC1DA),
        onSecondary: Color(light: 0xFFFFFF, dark: 0x362D40),
        secondaryContainer: Color(light: 0xECDDF7, dark: 0x4D4357),
        onSecondaryContainer: Color(light: 0x4D4357, dark: 0xECDDF7),
        tertiary: Color(light: 0x805159, dark: 0xF2B7C0),
        onTertiary: Color(light: 0xFFFFFF, dark: 0x4B252C),
        tertiaryContainer: Color(light: 0xFFD9DE, dark: 0x623940),
        onTertiaryContainer: Color(light: 0x653B42, dark: 0xFFD9DE),
        background: Color(light: 0xF9F9F9, dark: 0x131313),
        onBackground: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surface: Color(light: 0xF9F9F9, dark: 0x131313),
        onSurface: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surfaceVariant: Color(light: 0xE2E2E2, dark: 0x474747),
        onSurfaceVariant: Color(light: 0x474747, dark: 0xC6C6C6),
        surfaceTint: Color(light: 0x6D538B, dark: 0xD8BAFA),
        inverseSurface: Color(light: 0x303030, dark: 0xE2E2E2),
        inverseOnSurface: Color(light: 0xF1F1F1, dark: 0x303030),
        error: Color(light: 0xBA1A1A, dark: 0xFFB4AB),
        onError: Color(light: 0xFFFFFF, dark: 0x690005),
        errorContainer: Color(light: 0xFFDAD6, dark: 0x93000A),
        onErrorContainer: Color(light: 0x93000A, dark: 0xFFDAD6),
        outline: Color(light: 0x777777, dark: 0x919191),
        outlineVariant: Color(light: 0xC6C6C6, dark: 0x474747),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xF9F9F9, dark: 0x393939),
        surfaceDim: Color(light: 0xDADADA, dark: 0x131313),
        surfaceContainer: Color(light: 0xEEEEEE, dark: 0x1F1F1F),
        surfaceContainerHigh: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        surfaceContainerHighest: Color(light: 0xE2E2E2, dark: 0x353535),
        surfaceContainerLow: Color(light: 0xF3F3F3, dark: 0x1B1B1B),
        surfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x0E0E0E),
        inChatSurface: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatOnSurface: Color(light: 0x000000, dark: 0xFFFFFF),
        inChatSurfaceVariant: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        inChatOnSurfaceVariant: Color(light: 0x5E5E5E, dark: 0xB3B3B3),
        inChatOutline: Color(light: 0x8A8A8A, dark: 0x8A8A8A),
        inChatOutlineVariant: Color(light: 0xD4D4D4, dark: 0x3A3A3A),
        inChatSurfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatSurfaceContainerLow: Color(light: 0xF7F7F7, dark: 0x121212),
        inChatSurfaceContainer: Color(light: 0xF2F2F2, dark: 0x1A1A1A),
        inChatSurfaceContainerHigh: Color(light: 0xECECEC, dark: 0x242424),
        inChatSurfaceContainerHighest: Color(light: 0xE6E6E6, dark: 0x2E2E2E),
        inChatSurfaceBright: Color(light: 0xFFFFFF, dark: 0x2E2E2E),
        inChatSurfaceDim: Color(light: 0xDEDEDE, dark: 0x000000),
        inChatOwn: Color(light: 0xDFDFDF, dark: 0x313131),
        inChatMention: Color(light: 0xEEDBFF, dark: 0x322344),
        glassAccent: Color(light: 0x6D538B, dark: 0xFBF0FF),
        accentUnderWhite: Color(light: 0x6D538B, dark: 0x8369A3)
    )

    static let smaltinoBlue = ThemeRoles(
        primary: Color(light: 0x475D92, dark: 0xB0C6FF),
        onPrimary: Color(light: 0xFFFFFF, dark: 0x162E60),
        primaryContainer: Color(light: 0xD9E2FF, dark: 0x2F4578),
        onPrimaryContainer: Color(light: 0x2F4578, dark: 0xD9E2FF),
        inversePrimary: Color(light: 0xB0C6FF, dark: 0x475D92),
        secondary: Color(light: 0x585E71, dark: 0xC0C6DC),
        onSecondary: Color(light: 0xFFFFFF, dark: 0x2A3042),
        secondaryContainer: Color(light: 0xDCE2F9, dark: 0x404659),
        onSecondaryContainer: Color(light: 0x404659, dark: 0xDCE2F9),
        tertiary: Color(light: 0x725572, dark: 0xE0BBDD),
        onTertiary: Color(light: 0xFFFFFF, dark: 0x412742),
        tertiaryContainer: Color(light: 0xFDD7FA, dark: 0x573B57),
        onTertiaryContainer: Color(light: 0x593D59, dark: 0xFDD7FA),
        background: Color(light: 0xF9F9F9, dark: 0x131313),
        onBackground: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surface: Color(light: 0xF9F9F9, dark: 0x131313),
        onSurface: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surfaceVariant: Color(light: 0xE2E2E2, dark: 0x474747),
        onSurfaceVariant: Color(light: 0x474747, dark: 0xC6C6C6),
        surfaceTint: Color(light: 0x475D92, dark: 0xB0C6FF),
        inverseSurface: Color(light: 0x303030, dark: 0xE2E2E2),
        inverseOnSurface: Color(light: 0xF1F1F1, dark: 0x303030),
        error: Color(light: 0xBA1A1A, dark: 0xFFB4AB),
        onError: Color(light: 0xFFFFFF, dark: 0x690005),
        errorContainer: Color(light: 0xFFDAD6, dark: 0x93000A),
        onErrorContainer: Color(light: 0x93000A, dark: 0xFFDAD6),
        outline: Color(light: 0x777777, dark: 0x919191),
        outlineVariant: Color(light: 0xC6C6C6, dark: 0x474747),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xF9F9F9, dark: 0x393939),
        surfaceDim: Color(light: 0xDADADA, dark: 0x131313),
        surfaceContainer: Color(light: 0xEEEEEE, dark: 0x1F1F1F),
        surfaceContainerHigh: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        surfaceContainerHighest: Color(light: 0xE2E2E2, dark: 0x353535),
        surfaceContainerLow: Color(light: 0xF3F3F3, dark: 0x1B1B1B),
        surfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x0E0E0E),
        inChatSurface: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatOnSurface: Color(light: 0x000000, dark: 0xFFFFFF),
        inChatSurfaceVariant: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        inChatOnSurfaceVariant: Color(light: 0x5E5E5E, dark: 0xB3B3B3),
        inChatOutline: Color(light: 0x8A8A8A, dark: 0x8A8A8A),
        inChatOutlineVariant: Color(light: 0xD4D4D4, dark: 0x3A3A3A),
        inChatSurfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatSurfaceContainerLow: Color(light: 0xF7F7F7, dark: 0x121212),
        inChatSurfaceContainer: Color(light: 0xF2F2F2, dark: 0x1A1A1A),
        inChatSurfaceContainerHigh: Color(light: 0xECECEC, dark: 0x242424),
        inChatSurfaceContainerHighest: Color(light: 0xE6E6E6, dark: 0x2E2E2E),
        inChatSurfaceBright: Color(light: 0xFFFFFF, dark: 0x2E2E2E),
        inChatSurfaceDim: Color(light: 0xDEDEDE, dark: 0x000000),
        inChatOwn: Color(light: 0xDFDFDF, dark: 0x313131),
        inChatMention: Color(light: 0xD9E2FF, dark: 0x1C2948),
        glassAccent: Color(light: 0x475D92, dark: 0xF2F3FF),
        accentUnderWhite: Color(light: 0x475D92, dark: 0x5E74A8)
    )

    static let smaltinoTeal = ThemeRoles(
        primary: Color(light: 0x006A6A, dark: 0x80D5D4),
        onPrimary: Color(light: 0xFFFFFF, dark: 0x003737),
        primaryContainer: Color(light: 0x9CF1F0, dark: 0x004F50),
        onPrimaryContainer: Color(light: 0x004F50, dark: 0x9CF1F0),
        inversePrimary: Color(light: 0x80D5D4, dark: 0x006A6A),
        secondary: Color(light: 0x4A6363, dark: 0xB0CCCB),
        onSecondary: Color(light: 0xFFFFFF, dark: 0x1B3534),
        secondaryContainer: Color(light: 0xCCE8E7, dark: 0x324B4B),
        onSecondaryContainer: Color(light: 0x324B4B, dark: 0xCCE8E7),
        tertiary: Color(light: 0x4B607C, dark: 0xB3C8E8),
        onTertiary: Color(light: 0xFFFFFF, dark: 0x1C314B),
        tertiaryContainer: Color(light: 0xD3E4FF, dark: 0x314661),
        onTertiaryContainer: Color(light: 0x334863, dark: 0xD3E4FF),
        background: Color(light: 0xF9F9F9, dark: 0x131313),
        onBackground: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surface: Color(light: 0xF9F9F9, dark: 0x131313),
        onSurface: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surfaceVariant: Color(light: 0xE2E2E2, dark: 0x474747),
        onSurfaceVariant: Color(light: 0x474747, dark: 0xC6C6C6),
        surfaceTint: Color(light: 0x006A6A, dark: 0x80D5D4),
        inverseSurface: Color(light: 0x303030, dark: 0xE2E2E2),
        inverseOnSurface: Color(light: 0xF1F1F1, dark: 0x303030),
        error: Color(light: 0xBA1A1A, dark: 0xFFB4AB),
        onError: Color(light: 0xFFFFFF, dark: 0x690005),
        errorContainer: Color(light: 0xFFDAD6, dark: 0x93000A),
        onErrorContainer: Color(light: 0x93000A, dark: 0xFFDAD6),
        outline: Color(light: 0x777777, dark: 0x919191),
        outlineVariant: Color(light: 0xC6C6C6, dark: 0x474747),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xF9F9F9, dark: 0x393939),
        surfaceDim: Color(light: 0xDADADA, dark: 0x131313),
        surfaceContainer: Color(light: 0xEEEEEE, dark: 0x1F1F1F),
        surfaceContainerHigh: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        surfaceContainerHighest: Color(light: 0xE2E2E2, dark: 0x353535),
        surfaceContainerLow: Color(light: 0xF3F3F3, dark: 0x1B1B1B),
        surfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x0E0E0E),
        inChatSurface: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatOnSurface: Color(light: 0x000000, dark: 0xFFFFFF),
        inChatSurfaceVariant: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        inChatOnSurfaceVariant: Color(light: 0x5E5E5E, dark: 0xB3B3B3),
        inChatOutline: Color(light: 0x8A8A8A, dark: 0x8A8A8A),
        inChatOutlineVariant: Color(light: 0xD4D4D4, dark: 0x3A3A3A),
        inChatSurfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatSurfaceContainerLow: Color(light: 0xF7F7F7, dark: 0x121212),
        inChatSurfaceContainer: Color(light: 0xF2F2F2, dark: 0x1A1A1A),
        inChatSurfaceContainerHigh: Color(light: 0xECECEC, dark: 0x242424),
        inChatSurfaceContainerHighest: Color(light: 0xE6E6E6, dark: 0x2E2E2E),
        inChatSurfaceBright: Color(light: 0xFFFFFF, dark: 0x2E2E2E),
        inChatSurfaceDim: Color(light: 0xDEDEDE, dark: 0x000000),
        inChatOwn: Color(light: 0xDFDFDF, dark: 0x313131),
        inChatMention: Color(light: 0x9CF1F0, dark: 0x002F30),
        glassAccent: Color(light: 0x006A6A, dark: 0xC4FFFE),
        accentUnderWhite: Color(light: 0x006A6A, dark: 0x238181)
    )

    static let smaltinoGreen = ThemeRoles(
        primary: Color(light: 0x3B6939, dark: 0xA1D39A),
        onPrimary: Color(light: 0xFFFFFF, dark: 0x0A390F),
        primaryContainer: Color(light: 0xBCF0B4, dark: 0x235024),
        onPrimaryContainer: Color(light: 0x235024, dark: 0xBCF0B4),
        inversePrimary: Color(light: 0xA1D39A, dark: 0x3B6939),
        secondary: Color(light: 0x52634F, dark: 0xBACCB3),
        onSecondary: Color(light: 0xFFFFFF, dark: 0x253423),
        secondaryContainer: Color(light: 0xD5E8CF, dark: 0x3B4B38),
        onSecondaryContainer: Color(light: 0x3B4B38, dark: 0xD5E8CF),
        tertiary: Color(light: 0x38656A, dark: 0xA0CFD4),
        onTertiary: Color(light: 0xFFFFFF, dark: 0x00363B),
        tertiaryContainer: Color(light: 0xBCEBF0, dark: 0x1C4B50),
        onTertiaryContainer: Color(light: 0x1F4D52, dark: 0xBCEBF0),
        background: Color(light: 0xF9F9F9, dark: 0x131313),
        onBackground: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surface: Color(light: 0xF9F9F9, dark: 0x131313),
        onSurface: Color(light: 0x1B1B1B, dark: 0xE2E2E2),
        surfaceVariant: Color(light: 0xE2E2E2, dark: 0x474747),
        onSurfaceVariant: Color(light: 0x474747, dark: 0xC6C6C6),
        surfaceTint: Color(light: 0x3B6939, dark: 0xA1D39A),
        inverseSurface: Color(light: 0x303030, dark: 0xE2E2E2),
        inverseOnSurface: Color(light: 0xF1F1F1, dark: 0x303030),
        error: Color(light: 0xBA1A1A, dark: 0xFFB4AB),
        onError: Color(light: 0xFFFFFF, dark: 0x690005),
        errorContainer: Color(light: 0xFFDAD6, dark: 0x93000A),
        onErrorContainer: Color(light: 0x93000A, dark: 0xFFDAD6),
        outline: Color(light: 0x777777, dark: 0x919191),
        outlineVariant: Color(light: 0xC6C6C6, dark: 0x474747),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xF9F9F9, dark: 0x393939),
        surfaceDim: Color(light: 0xDADADA, dark: 0x131313),
        surfaceContainer: Color(light: 0xEEEEEE, dark: 0x1F1F1F),
        surfaceContainerHigh: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        surfaceContainerHighest: Color(light: 0xE2E2E2, dark: 0x353535),
        surfaceContainerLow: Color(light: 0xF3F3F3, dark: 0x1B1B1B),
        surfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x0E0E0E),
        inChatSurface: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatOnSurface: Color(light: 0x000000, dark: 0xFFFFFF),
        inChatSurfaceVariant: Color(light: 0xE8E8E8, dark: 0x2A2A2A),
        inChatOnSurfaceVariant: Color(light: 0x5E5E5E, dark: 0xB3B3B3),
        inChatOutline: Color(light: 0x8A8A8A, dark: 0x8A8A8A),
        inChatOutlineVariant: Color(light: 0xD4D4D4, dark: 0x3A3A3A),
        inChatSurfaceContainerLowest: Color(light: 0xFFFFFF, dark: 0x000000),
        inChatSurfaceContainerLow: Color(light: 0xF7F7F7, dark: 0x121212),
        inChatSurfaceContainer: Color(light: 0xF2F2F2, dark: 0x1A1A1A),
        inChatSurfaceContainerHigh: Color(light: 0xECECEC, dark: 0x242424),
        inChatSurfaceContainerHighest: Color(light: 0xE6E6E6, dark: 0x2E2E2E),
        inChatSurfaceBright: Color(light: 0xFFFFFF, dark: 0x2E2E2E),
        inChatSurfaceDim: Color(light: 0xDEDEDE, dark: 0x000000),
        inChatOwn: Color(light: 0xDFDFDF, dark: 0x313131),
        inChatMention: Color(light: 0xBCF0B4, dark: 0x153016),
        glassAccent: Color(light: 0x3B6939, dark: 0xD4FFCB),
        accentUnderWhite: Color(light: 0x3B6939, dark: 0x517F4E)
    )

    static let solarized = ThemeRoles(
        primary: Color(light: 0x005F96, dark: 0x58B0FA),
        onPrimary: Color(light: 0xFDF6E3, dark: 0x002B36),
        primaryContainer: Color(light: 0xCEDEDF, dark: 0x0C4A68),
        onPrimaryContainer: Color(light: 0x155C83, dark: 0x94BED4),
        inversePrimary: Color(light: 0xB7DAFF, dark: 0x004067),
        secondary: Color(light: 0x6B88A6, dark: 0x6B88A6),
        onSecondary: Color(light: 0x201E12, dark: 0x00222B),
        secondaryContainer: Color(light: 0xDFE7E1, dark: 0x083E55),
        onSecondaryContainer: Color(light: 0x073642, dark: 0xEEE8D5),
        tertiary: Color(light: 0x859900, dark: 0x859900),
        onTertiary: Color(light: 0x2A281C, dark: 0x002B36),
        tertiaryContainer: Color(light: 0xE3E2B1, dark: 0x22451D),
        onTertiaryContainer: Color(light: 0x406324, dark: 0xBFC475),
        background: Color(light: 0xFDF6E3, dark: 0x002B36),
        onBackground: Color(light: 0x073642, dark: 0xEEE8D5),
        surface: Color(light: 0xFDF6E3, dark: 0x002B36),
        onSurface: Color(light: 0x073642, dark: 0xEEE8D5),
        surfaceVariant: Color(light: 0xD7D6C8, dark: 0x1B444F),
        onSurfaceVariant: Color(light: 0x495F66, dark: 0x9EACAC),
        surfaceTint: Color(light: 0x005F96, dark: 0x58B0FA),
        inverseSurface: Color(light: 0x073642, dark: 0xEEE8D5),
        inverseOnSurface: Color(light: 0xEEE8D5, dark: 0x073642),
        error: Color(light: 0xCA2424, dark: 0xFF675C),
        onError: Color(light: 0xFDF6E3, dark: 0x002B36),
        errorContainer: Color(light: 0xF6CBBB, dark: 0x462D34),
        onErrorContainer: Color(light: 0x673439, dark: 0xE6968A),
        outline: Color(light: 0x657B83, dark: 0x698087),
        outlineVariant: Color(light: 0xC1C5BB, dark: 0x30525C),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xFDF6E3, dark: 0x1B444F),
        surfaceDim: Color(light: 0xD7D6C8, dark: 0x002B36),
        surfaceContainer: Color(light: 0xF3EDDA, dark: 0x05323E),
        surfaceContainerHigh: Color(light: 0xEEE8D5, dark: 0x073642),
        surfaceContainerHighest: Color(light: 0xD7D6C8, dark: 0x1B444F),
        surfaceContainerLow: Color(light: 0xF8F1DE, dark: 0x022F3A),
        surfaceContainerLowest: Color(light: 0xFDF6E3, dark: 0x002B36),
        inChatSurface: Color(light: 0xFDF6E3, dark: 0x002B36),
        inChatOnSurface: Color(light: 0x073642, dark: 0xEEE8D5),
        inChatSurfaceVariant: Color(light: 0xD7D6C8, dark: 0x1B444F),
        inChatOnSurfaceVariant: Color(light: 0x495F66, dark: 0x9EACAC),
        inChatOutline: Color(light: 0x657B83, dark: 0x698087),
        inChatOutlineVariant: Color(light: 0xC1C5BB, dark: 0x30525C),
        inChatSurfaceContainerLowest: Color(light: 0xFDF6E3, dark: 0x002B36),
        inChatSurfaceContainerLow: Color(light: 0xF8F1DE, dark: 0x022F3A),
        inChatSurfaceContainer: Color(light: 0xF3EDDA, dark: 0x05323E),
        inChatSurfaceContainerHigh: Color(light: 0xEEE8D5, dark: 0x073642),
        inChatSurfaceContainerHighest: Color(light: 0xD7D6C8, dark: 0x1B444F),
        inChatSurfaceBright: Color(light: 0xFDF6E3, dark: 0x1B444F),
        inChatSurfaceDim: Color(light: 0xD7D6C8, dark: 0x002B36),
        inChatOwn: Color(light: 0xD7D6C8, dark: 0x1B444F),
        inChatMention: Color(light: 0xCEDEDF, dark: 0x004360),
        glassAccent: Color(light: 0x005F96, dark: 0xF0F5FF),
        accentUnderWhite: Color(light: 0x005F96, dark: 0x0078BD)
    )

    static let gruvbox = ThemeRoles(
        primary: Color(light: 0x9F3300, dark: 0xFF9246),
        onPrimary: Color(light: 0xFBF1C7, dark: 0x282828),
        primaryContainer: Color(light: 0xEAC99C, dark: 0x6C4423),
        onPrimaryContainer: Color(light: 0x70391F, dark: 0xF4B26D),
        inversePrimary: Color(light: 0xFF926B, dark: 0x8D4200),
        secondary: Color(light: 0x91513A, dark: 0xD99367),
        onSecondary: Color(light: 0xFBF1C7, dark: 0x282828),
        secondaryContainer: Color(light: 0xF0D7AC, dark: 0x533A25),
        onSecondaryContainer: Color(light: 0x3C3836, dark: 0xEBDBB2),
        tertiary: Color(light: 0x79740E, dark: 0xB8BB26),
        onTertiary: Color(light: 0xFFF9EA, dark: 0x282828),
        tertiaryContainer: Color(light: 0xDED69E, dark: 0x434416),
        onTertiaryContainer: Color(light: 0x575324, dark: 0xD4CD73),
        background: Color(light: 0xFBF1C7, dark: 0x282828),
        onBackground: Color(light: 0x3C3836, dark: 0xEBDBB2),
        surface: Color(light: 0xFBF1C7, dark: 0x282828),
        onSurface: Color(light: 0x3C3836, dark: 0xEBDBB2),
        surfaceVariant: Color(light: 0xE0D0AA, dark: 0x46413E),
        onSurfaceVariant: Color(light: 0x61574F, dark: 0xBDAE93),
        surfaceTint: Color(light: 0x9F3300, dark: 0xFF9246),
        inverseSurface: Color(light: 0x3C3836, dark: 0xEBDBB2),
        inverseOnSurface: Color(light: 0xEBDBB2, dark: 0x3C3836),
        error: Color(light: 0x9D0006, dark: 0xFF7A66),
        onError: Color(light: 0xFBF1C7, dark: 0x282828),
        errorContainer: Color(light: 0xE6BC9D, dark: 0x6C332C),
        onErrorContainer: Color(light: 0x681F20, dark: 0xEBDBB2),
        outline: Color(light: 0x87796A, dark: 0x928374),
        outlineVariant: Color(light: 0xD5C4A1, dark: 0x504945),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xFBF1C7, dark: 0x46413E),
        surfaceDim: Color(light: 0xE0D0AA, dark: 0x282828),
        surfaceContainer: Color(light: 0xF2E5BC, dark: 0x32302F),
        surfaceContainerHigh: Color(light: 0xEBDBB2, dark: 0x3C3836),
        surfaceContainerHighest: Color(light: 0xE0D0AA, dark: 0x46413E),
        surfaceContainerLow: Color(light: 0xF7EBC2, dark: 0x2D2C2C),
        surfaceContainerLowest: Color(light: 0xF9F5D7, dark: 0x1D2021),
        inChatSurface: Color(light: 0xFBF1C7, dark: 0x282828),
        inChatOnSurface: Color(light: 0x3C3836, dark: 0xEBDBB2),
        inChatSurfaceVariant: Color(light: 0xE0D0AA, dark: 0x46413E),
        inChatOnSurfaceVariant: Color(light: 0x61574F, dark: 0xBDAE93),
        inChatOutline: Color(light: 0x87796A, dark: 0x928374),
        inChatOutlineVariant: Color(light: 0xD5C4A1, dark: 0x504945),
        inChatSurfaceContainerLowest: Color(light: 0xF9F5D7, dark: 0x1D2021),
        inChatSurfaceContainerLow: Color(light: 0xF7EBC2, dark: 0x2D2C2C),
        inChatSurfaceContainer: Color(light: 0xF2E5BC, dark: 0x32302F),
        inChatSurfaceContainerHigh: Color(light: 0xEBDBB2, dark: 0x3C3836),
        inChatSurfaceContainerHighest: Color(light: 0xE0D0AA, dark: 0x46413E),
        inChatSurfaceBright: Color(light: 0xFBF1C7, dark: 0x46413E),
        inChatSurfaceDim: Color(light: 0xE0D0AA, dark: 0x282828),
        inChatOwn: Color(light: 0xE0D0AA, dark: 0x46413E),
        inChatMention: Color(light: 0xEDCC9F, dark: 0x5F3919),
        glassAccent: Color(light: 0x9F3300, dark: 0xFFF1EB),
        accentUnderWhite: Color(light: 0x9F3300, dark: 0xB85B0F)
    )

    static let catppuccin = ThemeRoles(
        primary: Color(light: 0x761DDD, dark: 0xCEA9FA),
        onPrimary: Color(light: 0xEFF1F5, dark: 0x11111B),
        primaryContainer: Color(light: 0xD8C9F4, dark: 0x554A6E),
        onPrimaryContainer: Color(light: 0x6745A5, dark: 0xCCC0F5),
        inversePrimary: Color(light: 0xD4B6FF, dark: 0x6D4C96),
        secondary: Color(light: 0x785DA0, dark: 0xC1AFD2),
        onSecondary: Color(light: 0xEFF1F5, dark: 0x11111B),
        secondaryContainer: Color(light: 0xE1D7F4, dark: 0x413956),
        onSecondaryContainer: Color(light: 0x4C4F69, dark: 0xCDD6F4),
        tertiary: Color(light: 0x40A02B, dark: 0xA6E3A1),
        onTertiary: Color(light: 0x232629, dark: 0x11111B),
        tertiaryContainer: Color(light: 0xC9DFC9, dark: 0x3A4C43),
        onTertiaryContainer: Color(light: 0x4C4F69, dark: 0xBBDCCF),
        background: Color(light: 0xEFF1F5, dark: 0x1E1E2E),
        onBackground: Color(light: 0x4C4F69, dark: 0xCDD6F4),
        surface: Color(light: 0xEFF1F5, dark: 0x1E1E2E),
        onSurface: Color(light: 0x4C4F69, dark: 0xCDD6F4),
        surfaceVariant: Color(light: 0xCCD0DA, dark: 0x45475A),
        onSurfaceVariant: Color(light: 0x55586F, dark: 0xB1B8D3),
        surfaceTint: Color(light: 0x761DDD, dark: 0xCEA9FA),
        inverseSurface: Color(light: 0x4C4F69, dark: 0xCDD6F4),
        inverseOnSurface: Color(light: 0xEFF1F5, dark: 0x1E1E2E),
        error: Color(light: 0xC70033, dark: 0xF38BA8),
        onError: Color(light: 0xEFF1F5, dark: 0x11111B),
        errorContainer: Color(light: 0xE9BFCC, dark: 0x624155),
        onErrorContainer: Color(light: 0x883253, dark: 0xDEB4D2),
        outline: Color(light: 0x7A7D8F, dark: 0x797D93),
        outlineVariant: Color(light: 0xBCC0CC, dark: 0x45475A),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0xEFF1F5, dark: 0x45475A),
        surfaceDim: Color(light: 0xCCD0DA, dark: 0x1E1E2E),
        surfaceContainer: Color(light: 0xE6E9EF, dark: 0x2B2B3D),
        surfaceContainerHigh: Color(light: 0xDCE0E8, dark: 0x313244),
        surfaceContainerHighest: Color(light: 0xCCD0DA, dark: 0x45475A),
        surfaceContainerLow: Color(light: 0xEBEDF2, dark: 0x242535),
        surfaceContainerLowest: Color(light: 0xEFF1F5, dark: 0x11111B),
        inChatSurface: Color(light: 0xEFF1F5, dark: 0x1E1E2E),
        inChatOnSurface: Color(light: 0x4C4F69, dark: 0xCDD6F4),
        inChatSurfaceVariant: Color(light: 0xCCD0DA, dark: 0x45475A),
        inChatOnSurfaceVariant: Color(light: 0x55586F, dark: 0xB1B8D3),
        inChatOutline: Color(light: 0x7A7D8F, dark: 0x797D93),
        inChatOutlineVariant: Color(light: 0xBCC0CC, dark: 0x45475A),
        inChatSurfaceContainerLowest: Color(light: 0xEFF1F5, dark: 0x11111B),
        inChatSurfaceContainerLow: Color(light: 0xEBEDF2, dark: 0x242535),
        inChatSurfaceContainer: Color(light: 0xE6E9EF, dark: 0x2B2B3D),
        inChatSurfaceContainerHigh: Color(light: 0xDCE0E8, dark: 0x313244),
        inChatSurfaceContainerHighest: Color(light: 0xCCD0DA, dark: 0x45475A),
        inChatSurfaceBright: Color(light: 0xEFF1F5, dark: 0x45475A),
        inChatSurfaceDim: Color(light: 0xCCD0DA, dark: 0x1E1E2E),
        inChatOwn: Color(light: 0xCCD0DA, dark: 0x45475A),
        inChatMention: Color(light: 0xD8C9F4, dark: 0x4E4367),
        glassAccent: Color(light: 0x761DDD, dark: 0xFBF0FF),
        accentUnderWhite: Color(light: 0x761DDD, dark: 0x8765B0)
    )

    static let nord = ThemeRoles(
        primary: Color(light: 0x9BD3E4, dark: 0x9BD3E4),
        onPrimary: Color(light: 0x2E3440, dark: 0x2E3440),
        primaryContainer: Color(light: 0x4B616E, dark: 0x4B616E),
        onPrimaryContainer: Color(light: 0xECEFF4, dark: 0xECEFF4),
        inversePrimary: Color(light: 0x2D6776, dark: 0x2D6776),
        secondary: Color(light: 0xA6BBC2, dark: 0xA6BBC2),
        onSecondary: Color(light: 0x2E3440, dark: 0x2E3440),
        secondaryContainer: Color(light: 0x40505D, dark: 0x40505D),
        onSecondaryContainer: Color(light: 0xECEFF4, dark: 0xECEFF4),
        tertiary: Color(light: 0xA3BE8C, dark: 0xA3BE8C),
        onTertiary: Color(light: 0x2E3440, dark: 0x2E3440),
        tertiaryContainer: Color(light: 0x4A564F, dark: 0x4A564F),
        onTertiaryContainer: Color(light: 0xECEFF4, dark: 0xECEFF4),
        background: Color(light: 0x2E3440, dark: 0x2E3440),
        onBackground: Color(light: 0xECEFF4, dark: 0xECEFF4),
        surface: Color(light: 0x2E3440, dark: 0x2E3440),
        onSurface: Color(light: 0xECEFF4, dark: 0xECEFF4),
        surfaceVariant: Color(light: 0x4C566A, dark: 0x4C566A),
        onSurfaceVariant: Color(light: 0xD8DEE9, dark: 0xD8DEE9),
        surfaceTint: Color(light: 0x9BD3E4, dark: 0x9BD3E4),
        inverseSurface: Color(light: 0xD8DEE9, dark: 0xD8DEE9),
        inverseOnSurface: Color(light: 0x2E3440, dark: 0x2E3440),
        error: Color(light: 0xFFA4AB, dark: 0xFFA4AB),
        onError: Color(light: 0x2E3440, dark: 0x2E3440),
        errorContainer: Color(light: 0x5C424D, dark: 0x5C424D),
        onErrorContainer: Color(light: 0xD8AFB6, dark: 0xD8AFB6),
        outline: Color(light: 0x8C9AB5, dark: 0x8C9AB5),
        outlineVariant: Color(light: 0x4C566A, dark: 0x4C566A),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0x4C566A, dark: 0x4C566A),
        surfaceDim: Color(light: 0x2E3440, dark: 0x2E3440),
        surfaceContainer: Color(light: 0x3B4252, dark: 0x3B4252),
        surfaceContainerHigh: Color(light: 0x434C5E, dark: 0x434C5E),
        surfaceContainerHighest: Color(light: 0x4C566A, dark: 0x4C566A),
        surfaceContainerLow: Color(light: 0x353B49, dark: 0x353B49),
        surfaceContainerLowest: Color(light: 0x282E39, dark: 0x282E39),
        inChatSurface: Color(light: 0x2E3440, dark: 0x2E3440),
        inChatOnSurface: Color(light: 0xECEFF4, dark: 0xECEFF4),
        inChatSurfaceVariant: Color(light: 0x4C566A, dark: 0x4C566A),
        inChatOnSurfaceVariant: Color(light: 0xD8DEE9, dark: 0xD8DEE9),
        inChatOutline: Color(light: 0x8C9AB5, dark: 0x8C9AB5),
        inChatOutlineVariant: Color(light: 0x4C566A, dark: 0x4C566A),
        inChatSurfaceContainerLowest: Color(light: 0x282E39, dark: 0x282E39),
        inChatSurfaceContainerLow: Color(light: 0x353B49, dark: 0x353B49),
        inChatSurfaceContainer: Color(light: 0x3B4252, dark: 0x3B4252),
        inChatSurfaceContainerHigh: Color(light: 0x434C5E, dark: 0x434C5E),
        inChatSurfaceContainerHighest: Color(light: 0x4C566A, dark: 0x4C566A),
        inChatSurfaceBright: Color(light: 0x4C566A, dark: 0x4C566A),
        inChatSurfaceDim: Color(light: 0x2E3440, dark: 0x2E3440),
        inChatOwn: Color(light: 0x4C566A, dark: 0x4C566A),
        inChatMention: Color(light: 0x415764, dark: 0x415764),
        glassAccent: Color(light: 0xE4F8FF, dark: 0xE4F8FF),
        accentUnderWhite: Color(light: 0x437B8A, dark: 0x437B8A)
    )

    static let dracula = ThemeRoles(
        primary: Color(light: 0xCBA6FF, dark: 0xCBA6FF),
        onPrimary: Color(light: 0x282A36, dark: 0x282A36),
        primaryContainer: Color(light: 0x584C74, dark: 0x584C74),
        onPrimaryContainer: Color(light: 0xDDCBF5, dark: 0xDDCBF5),
        inversePrimary: Color(light: 0x6D46A5, dark: 0x6D46A5),
        secondary: Color(light: 0xB29FCA, dark: 0xB29FCA),
        onSecondary: Color(light: 0x282A36, dark: 0x282A36),
        secondaryContainer: Color(light: 0x463F5D, dark: 0x463F5D),
        onSecondaryContainer: Color(light: 0xF8F8F2, dark: 0xF8F8F2),
        tertiary: Color(light: 0x50FA7B, dark: 0x50FA7B),
        onTertiary: Color(light: 0x282A36, dark: 0x282A36),
        tertiaryContainer: Color(light: 0x185233, dark: 0x185233),
        onTertiaryContainer: Color(light: 0xACF9BC, dark: 0xACF9BC),
        background: Color(light: 0x282A36, dark: 0x282A36),
        onBackground: Color(light: 0xF8F8F2, dark: 0xF8F8F2),
        surface: Color(light: 0x282A36, dark: 0x282A36),
        onSurface: Color(light: 0xF8F8F2, dark: 0xF8F8F2),
        surfaceVariant: Color(light: 0x44475A, dark: 0x44475A),
        onSurfaceVariant: Color(light: 0xB5BCCF, dark: 0xB5BCCF),
        surfaceTint: Color(light: 0xCBA6FF, dark: 0xCBA6FF),
        inverseSurface: Color(light: 0xF8F8F2, dark: 0xF8F8F2),
        inverseOnSurface: Color(light: 0x282A36, dark: 0x282A36),
        error: Color(light: 0xFF938D, dark: 0xFF938D),
        onError: Color(light: 0x282A36, dark: 0x282A36),
        errorContainer: Color(light: 0x6D3840, dark: 0x6D3840),
        onErrorContainer: Color(light: 0xFBAFAB, dark: 0xFBAFAB),
        outline: Color(light: 0x7E8EC2, dark: 0x7E8EC2),
        outlineVariant: Color(light: 0x44475A, dark: 0x44475A),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0x44475A, dark: 0x44475A),
        surfaceDim: Color(light: 0x282A36, dark: 0x282A36),
        surfaceContainer: Color(light: 0x343746, dark: 0x343746),
        surfaceContainerHigh: Color(light: 0x424450, dark: 0x424450),
        surfaceContainerHighest: Color(light: 0x44475A, dark: 0x44475A),
        surfaceContainerLow: Color(light: 0x2E313E, dark: 0x2E313E),
        surfaceContainerLowest: Color(light: 0x21222C, dark: 0x21222C),
        inChatSurface: Color(light: 0x282A36, dark: 0x282A36),
        inChatOnSurface: Color(light: 0xF8F8F2, dark: 0xF8F8F2),
        inChatSurfaceVariant: Color(light: 0x44475A, dark: 0x44475A),
        inChatOnSurfaceVariant: Color(light: 0xB5BCCF, dark: 0xB5BCCF),
        inChatOutline: Color(light: 0x7E8EC2, dark: 0x7E8EC2),
        inChatOutlineVariant: Color(light: 0x44475A, dark: 0x44475A),
        inChatSurfaceContainerLowest: Color(light: 0x21222C, dark: 0x21222C),
        inChatSurfaceContainerLow: Color(light: 0x2E313E, dark: 0x2E313E),
        inChatSurfaceContainer: Color(light: 0x343746, dark: 0x343746),
        inChatSurfaceContainerHigh: Color(light: 0x424450, dark: 0x424450),
        inChatSurfaceContainerHighest: Color(light: 0x44475A, dark: 0x44475A),
        inChatSurfaceBright: Color(light: 0x44475A, dark: 0x44475A),
        inChatSurfaceDim: Color(light: 0x282A36, dark: 0x282A36),
        inChatOwn: Color(light: 0x44475A, dark: 0x44475A),
        inChatMention: Color(light: 0x4C4068, dark: 0x4C4068),
        glassAccent: Color(light: 0xFBF1FF, dark: 0xFBF1FF),
        accentUnderWhite: Color(light: 0x8462B5, dark: 0x8462B5)
    )

    static let oneDark = ThemeRoles(
        primary: Color(light: 0x8FC9FF, dark: 0x8FC9FF),
        onPrimary: Color(light: 0x282C34, dark: 0x282C34),
        primaryContainer: Color(light: 0x3A5670, dark: 0x3A5670),
        onPrimaryContainer: Color(light: 0xD7DAE0, dark: 0xD7DAE0),
        inversePrimary: Color(light: 0x004872, dark: 0x004872),
        secondary: Color(light: 0x91ACC7, dark: 0x91ACC7),
        onSecondary: Color(light: 0x282C34, dark: 0x282C34),
        secondaryContainer: Color(light: 0x334659, dark: 0x334659),
        onSecondaryContainer: Color(light: 0xD7DAE0, dark: 0xD7DAE0),
        tertiary: Color(light: 0x98C379, dark: 0x98C379),
        onTertiary: Color(light: 0x282C34, dark: 0x282C34),
        tertiaryContainer: Color(light: 0x435241, dark: 0x435241),
        onTertiaryContainer: Color(light: 0xD7DAE0, dark: 0xD7DAE0),
        background: Color(light: 0x282C34, dark: 0x282C34),
        onBackground: Color(light: 0xD7DAE0, dark: 0xD7DAE0),
        surface: Color(light: 0x282C34, dark: 0x282C34),
        onSurface: Color(light: 0xD7DAE0, dark: 0xD7DAE0),
        surfaceVariant: Color(light: 0x4A505D, dark: 0x4A505D),
        onSurfaceVariant: Color(light: 0xBBC3D2, dark: 0xBBC3D2),
        surfaceTint: Color(light: 0x8FC9FF, dark: 0x8FC9FF),
        inverseSurface: Color(light: 0xABB2BF, dark: 0xABB2BF),
        inverseOnSurface: Color(light: 0x282C34, dark: 0x282C34),
        error: Color(light: 0xFF9096, dark: 0xFF9096),
        onError: Color(light: 0x282C34, dark: 0x282C34),
        errorContainer: Color(light: 0x634049, dark: 0x634049),
        onErrorContainer: Color(light: 0xD7DAE0, dark: 0xD7DAE0),
        outline: Color(light: 0x8791A8, dark: 0x8791A8),
        outlineVariant: Color(light: 0x3B4048, dark: 0x3B4048),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0x4A505D, dark: 0x4A505D),
        surfaceDim: Color(light: 0x282C34, dark: 0x282C34),
        surfaceContainer: Color(light: 0x353B46, dark: 0x353B46),
        surfaceContainerHigh: Color(light: 0x3E4451, dark: 0x3E4451),
        surfaceContainerHighest: Color(light: 0x4A505D, dark: 0x4A505D),
        surfaceContainerLow: Color(light: 0x2C313A, dark: 0x2C313A),
        surfaceContainerLowest: Color(light: 0x21252B, dark: 0x21252B),
        inChatSurface: Color(light: 0x282C34, dark: 0x282C34),
        inChatOnSurface: Color(light: 0xD7DAE0, dark: 0xD7DAE0),
        inChatSurfaceVariant: Color(light: 0x4A505D, dark: 0x4A505D),
        inChatOnSurfaceVariant: Color(light: 0xBBC3D2, dark: 0xBBC3D2),
        inChatOutline: Color(light: 0x8791A8, dark: 0x8791A8),
        inChatOutlineVariant: Color(light: 0x3B4048, dark: 0x3B4048),
        inChatSurfaceContainerLowest: Color(light: 0x21252B, dark: 0x21252B),
        inChatSurfaceContainerLow: Color(light: 0x2C313A, dark: 0x2C313A),
        inChatSurfaceContainer: Color(light: 0x353B46, dark: 0x353B46),
        inChatSurfaceContainerHigh: Color(light: 0x3E4451, dark: 0x3E4451),
        inChatSurfaceContainerHighest: Color(light: 0x4A505D, dark: 0x4A505D),
        inChatSurfaceBright: Color(light: 0x4A505D, dark: 0x4A505D),
        inChatSurfaceDim: Color(light: 0x282C34, dark: 0x282C34),
        inChatOwn: Color(light: 0x4A505D, dark: 0x4A505D),
        inChatMention: Color(light: 0x35516B, dark: 0x35516B),
        glassAccent: Color(light: 0xEDF4FF, dark: 0xEDF4FF),
        accentUnderWhite: Color(light: 0x3C79AB, dark: 0x3C79AB)
    )

    static let tokyoNight = ThemeRoles(
        primary: Color(light: 0x7DA5FA, dark: 0x7DA5FA),
        onPrimary: Color(light: 0x1A1B26, dark: 0x1A1B26),
        primaryContainer: Color(light: 0x394669, dark: 0x394669),
        onPrimaryContainer: Color(light: 0xA1B8F6, dark: 0xA1B8F6),
        inversePrimary: Color(light: 0x2453A1, dark: 0x2453A1),
        secondary: Color(light: 0x95A3C7, dark: 0x95A3C7),
        onSecondary: Color(light: 0x1A1B26, dark: 0x1A1B26),
        secondaryContainer: Color(light: 0x2D3650, dark: 0x2D3650),
        onSecondaryContainer: Color(light: 0xC0CAF5, dark: 0xC0CAF5),
        tertiary: Color(light: 0x9ECE6A, dark: 0x9ECE6A),
        onTertiary: Color(light: 0x1A1B26, dark: 0x1A1B26),
        tertiaryContainer: Color(light: 0x303F29, dark: 0x303F29),
        onTertiaryContainer: Color(light: 0xB1CCB6, dark: 0xB1CCB6),
        background: Color(light: 0x1A1B26, dark: 0x1A1B26),
        onBackground: Color(light: 0xC0CAF5, dark: 0xC0CAF5),
        surface: Color(light: 0x1A1B26, dark: 0x1A1B26),
        onSurface: Color(light: 0xC0CAF5, dark: 0xC0CAF5),
        surfaceVariant: Color(light: 0x2D3249, dark: 0x2D3249),
        onSurfaceVariant: Color(light: 0x9AA5CE, dark: 0x9AA5CE),
        surfaceTint: Color(light: 0x7DA5FA, dark: 0x7DA5FA),
        inverseSurface: Color(light: 0xC0CAF5, dark: 0xC0CAF5),
        inverseOnSurface: Color(light: 0x1A1B26, dark: 0x1A1B26),
        error: Color(light: 0xFF7F96, dark: 0xFF7F96),
        onError: Color(light: 0x1A1B26, dark: 0x1A1B26),
        errorContainer: Color(light: 0x613847, dark: 0x613847),
        onErrorContainer: Color(light: 0xD9A4C7, dark: 0xD9A4C7),
        outline: Color(light: 0x7C85B1, dark: 0x7C85B1),
        outlineVariant: Color(light: 0x414868, dark: 0x414868),
        scrim: Color(light: 0x000000, dark: 0x000000),
        surfaceBright: Color(light: 0x2D3249, dark: 0x2D3249),
        surfaceDim: Color(light: 0x1A1B26, dark: 0x1A1B26),
        surfaceContainer: Color(light: 0x24283B, dark: 0x24283B),
        surfaceContainerHigh: Color(light: 0x353B56, dark: 0x353B56),
        surfaceContainerHighest: Color(light: 0x2D3249, dark: 0x2D3249),
        surfaceContainerLow: Color(light: 0x1F2231, dark: 0x1F2231),
        surfaceContainerLowest: Color(light: 0x16161E, dark: 0x16161E),
        inChatSurface: Color(light: 0x1A1B26, dark: 0x1A1B26),
        inChatOnSurface: Color(light: 0xC0CAF5, dark: 0xC0CAF5),
        inChatSurfaceVariant: Color(light: 0x2D3249, dark: 0x2D3249),
        inChatOnSurfaceVariant: Color(light: 0x9AA5CE, dark: 0x9AA5CE),
        inChatOutline: Color(light: 0x7C85B1, dark: 0x7C85B1),
        inChatOutlineVariant: Color(light: 0x414868, dark: 0x414868),
        inChatSurfaceContainerLowest: Color(light: 0x16161E, dark: 0x16161E),
        inChatSurfaceContainerLow: Color(light: 0x1F2231, dark: 0x1F2231),
        inChatSurfaceContainer: Color(light: 0x24283B, dark: 0x24283B),
        inChatSurfaceContainerHigh: Color(light: 0x353B56, dark: 0x353B56),
        inChatSurfaceContainerHighest: Color(light: 0x2D3249, dark: 0x2D3249),
        inChatSurfaceBright: Color(light: 0x2D3249, dark: 0x2D3249),
        inChatSurfaceDim: Color(light: 0x1A1B26, dark: 0x1A1B26),
        inChatOwn: Color(light: 0x2D3249, dark: 0x2D3249),
        inChatMention: Color(light: 0x2D3B5D, dark: 0x2D3B5D),
        glassAccent: Color(light: 0xF2F3FF, dark: 0xF2F3FF),
        accentUnderWhite: Color(light: 0x4973C4, dark: 0x4973C4)
    )
}
