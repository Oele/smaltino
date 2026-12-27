import SwiftUI

/// A word of what was done ("Link copied.", "Forwarded to …"), said for a moment over the
/// foot of the conversation and gone again by itself, four seconds later, or more for a long
/// one (`MessageWork.tell`): one at a time, a new one in the place of the one before. On the theme's inverse surface,
/// over what lies under it, so that nothing moves for it. As Android's and the web's toast.
struct Toast: View {
    let words: String
    /// What the tests know it by.
    var id = "toast"

    var body: some View {
        Text(words)
            .font(.bodyMedium)
            .foregroundStyle(Theme.inverseOnSurface)
            .padding(.horizontal, Space.l)
            .padding(.vertical, Space.m)
            .background(Theme.inverseSurface, in: RoundedRectangle(cornerRadius: Radius.xs))
            .elevation(.raised)
            .padding(.horizontal, Space.m)
            .padding(.bottom, Space.s)
            .accessibilityAddTraits(.updatesFrequently)
            .accessibilityIdentifier(id)
    }
}

extension View {
    /// `words` as a toast over the foot of this view while there are any: it fades in as it
    /// rises, and fades out. Known to the tests as `id`. `above` the foot by that much, clear
    /// of what stands there.
    func toast(_ words: String?, id: String = "toast", above: CGFloat = 0) -> some View {
        overlay(alignment: .bottom) {
            ZStack {
                if let words {
                    Toast(words: words, id: id)
                        .id(words)
                        .transition(.asymmetric(insertion: .opacity.combined(with: .offset(y: Space.s)), removal: .opacity))
                }
            }
            .motion(words == nil ? Motion.exit() : Motion.enter(), value: words)
            .padding(.bottom, above)
        }
    }
}
