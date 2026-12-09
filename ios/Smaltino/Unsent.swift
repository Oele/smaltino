import SwiftUI

/// Under a message of one's own that could not be sent: that it was not, why (as the server
/// or the core said it), and the two things to do about it. It is tried again by itself,
/// after a while; the user need not wait for that, and need not keep what they no longer
/// want sent. As on Android (ui/Room.kt) and the web.
struct UnsentRow: View {
    let why: String
    let again: () -> Void
    let delete: () -> Void

    var body: some View {
        VStack(alignment: .trailing, spacing: Space.xxs) {
            // (Its own look and place, as on Android and the web; its words in the error role.)
            Text(t("Not sent"))
                .font(.labelSmall)
                .foregroundStyle(Theme.error)
            if !why.trimmed.isEmpty {
                Text(why)
                    .font(.bodySmall)
                    .foregroundStyle(Theme.error)
                    .multilineTextAlignment(.trailing)
                    .accessibilityIdentifier("not-sent-why")
            }
            // (Each touched over 44 points: under it, and above it over the words that say why.)
            HStack(spacing: Space.xl) {
                Button(action: again) { Text(t("Try again")).touchArea() }
                    .accessibilityIdentifier("send-again")
                Button(role: .destructive, action: delete) { DangerWords(t("Delete")).touchArea() }
                    .accessibilityIdentifier("send-delete")
            }
            .font(.bodySmall.weight(.medium))
            .buttonStyle(.borderless)
            .padding(.top, Space.xxs)
        }
        .padding(.leading, Space.xxxl)
        .padding(.bottom, Space.xs)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(t("This message was not sent"))
        .accessibilityIdentifier("not-sent")
    }
}
