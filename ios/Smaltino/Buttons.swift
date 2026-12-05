import SwiftUI

// The buttons, one kind for each kind of action (design step 6), as Android's ui/Buttons.kt
// and the web's Button.tsx have the same set, each drawn as iOS draws its own:
//
//   .borderedProminent   filled: the one thing a view, or a row of a list, is for (Join,
//                        Accept, Let in, Create, They match). One per view; never one of an
//                        alert's answers, nor in a sheet's bar.
//   .bordered            what matters beside or under the main thing, or what a page offers
//                        that is not why one is there (Verify a device, Send this place).
//   a plain Button       the way out (Cancel, Not now, Decline, Back), every answer of an
//                        alert or a sheet's bar, the small actions in rows, cards and bars,
//                        and the ways to more: `.borderless` outside a form, as it is in one.
//   role: .destructive   what takes away what cannot be had back, takes it from someone, or
//                        tells on someone (Delete, Leave, Remove, Ban, Report, Refuse,
//                        Forget, Sign out): red words, as iOS draws them, in an alert, a menu,
//                        a form's row, or `.borderless` outside a form. Never filled or
//                        bordered in red. A row of what can be done is `ListRow(danger:)`.
//   a drawing            an action that is one: an SF Symbol, with its words as its
//                        accessibility label, touched over `Touch.least` (`touchArea()`).
//
// Answers on one line (`Answers`): the way out first, the main answer last, at the line's end,
// as an alert's are. A sheet that asks for something has its way out at its bar's start
// (`.cancellationAction`: Cancel, or Close where nothing is lost) and its main answer at its
// end (`.confirmationAction`: `SheetAnswer`); one whose answer cannot be undone keeps
// it as a red row at its form's end, as iOS's own settings do (Delete account, Sign out).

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
            .accessibilityIdentifier(id)
    }
}
