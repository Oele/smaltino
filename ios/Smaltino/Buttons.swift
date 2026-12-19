import SwiftUI

// The buttons, one kind for each kind of action (design step 6), as Android's ui/Buttons.kt
// and the web's Button.tsx have the same set, each drawn as iOS draws its own:
//
//   .borderedProminent   filled: the one thing a view, or a row of a list, is for (Join,
//                        Accept, Let in, Create). One per view. Never one of an alert's
//                        answers, nor in a sheet's bar.
//   .filledPrimary       the same button with the theme's label colour for Sign in, Let in,
//                        Scan a code, They match, I have saved it and Link.
//   .borderedPrimary     what matters beside or under the main thing, or what a page offers
//                        that is not why one is there (Verify a device, Send this place):
//                        iOS's bordered button, the accent's words on a quiet ground of the
//                        theme's (`BorderedPrimary`); iOS's own `.bordered` only on the
//                        viewer's black, outside the theme (a video's Try again).
//   a plain Button       the way out (Cancel, Not now, Decline, Back), every answer of an
//                        alert or a sheet's bar, the small actions in rows, cards and bars,
//                        and the ways to more: `.borderless` outside a form, as it is in one.
//   role: .destructive   what takes away what cannot be had back, takes it from someone, or
//                        tells on someone (Delete, Leave, Remove, Ban, Report, Refuse,
//                        Forget, Sign out): red words, in an alert, a menu, a form's row, or
//                        `.borderless` outside a form; in the theme's error colour where the
//                        app draws them (`DangerWords`), iOS's red where iOS does (an alert,
//                        a menu). Never filled or bordered in red. A row of what can be done
//                        is `ListRow(danger:)`.
//   a drawing            an action that is one: an SF Symbol, with its words as its
//                        accessibility label, touched over `Touch.least` (`touchArea()`).
//
// Answers on one line (`Answers`): the way out first, the main answer last, at the line's end,
// as an alert's are. A sheet that asks for something has its way out at its bar's start
// (`.cancellationAction`: Cancel, or Close where nothing is lost) and its main answer at its
// end (`.confirmationAction`: `SheetAnswer`); one whose answer cannot be undone keeps
// it as a red row at its form's end, as iOS's own settings do (Delete account, Sign out).
// Words in a bar are on glass, and take the accent made for it (`onGlass()`).

/// Keep the native filled button and give its label the ink for the theme's primary colour.
/// The default white is too close to the gold used by night. Leave disabled labels to iOS.
struct FilledPrimary: PrimitiveButtonStyle {
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        Button(role: configuration.role) {
            configuration.trigger()
        } label: {
            if enabled {
                configuration.label.foregroundStyle(Theme.onPrimary)
            } else {
                configuration.label
            }
        }
        .buttonStyle(.borderedProminent)
    }
}

extension PrimitiveButtonStyle where Self == FilledPrimary {
    static var filledPrimary: FilledPrimary { FilledPrimary() }
}

/// iOS's bordered button with the accent's words, on a quiet grey of the theme's own that each
/// theme holds the accent to at 4.5:1 or more (scripts/theme/pairs.json): what matters beside
/// or under the main thing. iOS's own `.bordered` tints its ground with the accent, faintly,
/// over whatever lies under it, which left the accent's words 4.0 to 4.5:1 in dark themes;
/// here the ground is solid, as iOS's quieter buttons have theirs, and the same wherever the
/// button stands. Which grey goes by where it stands (`Place`), so that the button keeps an
/// edge against what lies around it. Out of reach, iOS's own look, as `.filledPrimary`'s.
struct BorderedPrimary: PrimitiveButtonStyle {
    /// Where the button stands, which gives its ground.
    enum Place {
        /// A page, a sheet, a row of a list, a card, the viewer's black: the theme's
        /// surface-container-high.
        case page
        /// The conversation's own ground (a conversation that does not open): its
        /// surface-container-high (`InChat`).
        case conversation
        /// A message, on its ground (someone's, one's own): the conversation's own ground.
        case message
    }

    let place: Place

    @Environment(\.isEnabled) private var enabled

    init(place: Place = .page) {
        self.place = place
    }

    private var ground: Color {
        switch place {
        case .page: Theme.surfaceContainerHigh
        case .conversation: InChat.surfaceContainerHigh
        case .message: InChat.surface
        }
    }

    func makeBody(configuration: Configuration) -> some View {
        Button(role: configuration.role) {
            configuration.trigger()
        } label: {
            if enabled {
                configuration.label.foregroundStyle(Theme.primary)
            } else {
                configuration.label
            }
        }
        .buttonStyle(.borderedProminent)
        .tint(ground)
    }
}

extension PrimitiveButtonStyle where Self == BorderedPrimary {
    /// Bordered, on a page, a sheet, a row or a card (`BorderedPrimary`).
    static var borderedPrimary: BorderedPrimary { BorderedPrimary() }

    /// Bordered, where it stands: in the conversation, or on a message (`BorderedPrimary`).
    static func borderedPrimary(on place: BorderedPrimary.Place) -> BorderedPrimary { BorderedPrimary(place: place) }
}

/// The words of an action that cannot be undone (`role: .destructive`) where the app draws
/// them, as the button's label: a form's row, a `.borderless` button outside a form. In the
/// theme's error colour, as a danger row's (`ListRow(danger:)`), Android's `DangerTextButton`
/// and the web's `.danger` are, where iOS's own red was 3.6:1 on white (#FF3B30) and 4.1:1 on
/// a sheet's rows by night (#FF453A); faded where the button is out of reach. (An alert's and
/// a menu's are iOS's to draw, in its red.)
struct DangerWords: View {
    let words: String

    @Environment(\.isEnabled) private var enabled

    init(_ words: String) {
        self.words = words
    }

    var body: some View {
        Text(words)
            .foregroundStyle(Theme.error)
            .opacity(enabled ? 1 : ListRow.outOfReach)
    }
}

extension View {
    /// For a button of words in a bar (`ToolbarItem`: a sheet's Cancel, Close and answer):
    /// tinted in the accent made for iOS's glass under it (`Palette.glassAccent`). Up to iOS 18
    /// a bar has no glass, and its words keep the theme's accent; so does a drawing in a bar,
    /// which needs 3:1, as the usual glass leaves it.
    @ViewBuilder func onGlass() -> some View {
        if #available(iOS 26, *) {
            tint(Palette.glassAccent)
        } else {
            self
        }
    }
}

/// Answers on one line, on a page or in a row (a question asked in place, a verification's
/// step, an invitation): the way out first and the main answer last, at the line's end, as an
/// alert has them, `Space.s` apart.
struct Answers<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        HStack(spacing: Space.s) {
            Spacer(minLength: 0)
            content
        }
    }
}

/// The main answer of a sheet that asks for something, for its bar's end
/// (`ToolbarItem(placement: .confirmationAction)`, as iOS has it: in bold up to iOS 18, a
/// capsule of glass like Cancel's from iOS 26 on): what it says,
/// what the tests know it by, and whether it can be given yet.
struct SheetAnswer: View {
    let title: String
    let id: String
    var enabled = true
    let action: () -> Void

    var body: some View {
        Button(title, action: action)
            .disabled(!enabled)
            .onGlass()
            .accessibilityIdentifier(id)
    }
}
