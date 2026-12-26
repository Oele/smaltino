import SwiftUI

/// Under a message of one's own that could not be sent: that it was not, why (in the app's
/// words for the kind of failure, then, quieter, what the server said), and the two things to
/// do about it. It is tried again by itself, after a while; the user need not wait for that,
/// and need not keep what they no longer want sent. As on Android (ui/Room.kt) and the web.
struct UnsentRow: View {
    let why: String
    /// What the server said, or else how the core put it: `unsentDetail`.
    let detail: String?
    let again: () -> Void
    let delete: () -> Void

    var body: some View {
        VStack(alignment: .trailing, spacing: Space.xxs) {
            // (Its own look and place, as on Android and the web; its words in the error role.)
            Text(t("Not sent"))
                .font(.labelSmall)
                .foregroundStyle(Theme.error)
            Text(why)
                .font(.bodySmall)
                .foregroundStyle(Theme.error)
                .multilineTextAlignment(.trailing)
                .accessibilityIdentifier("not-sent-why")
            if let detail {
                Text(detail)
                    .font(.bodySmall)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .multilineTextAlignment(.trailing)
                    .accessibilityIdentifier("not-sent-detail")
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

/// What a message not sent says under it of why, in the same words as on Android and the web:
/// by the kind of failure the core tells apart (`NotSent`, several.rs).
func unsentWords(_ why: NotSent) -> String {
    switch why {
    case .notAllowed: t("You may not write in this conversation.")
    case .roomGone: t("This conversation is gone or was replaced.")
    case .tooLarge: t("It is too large for the server.")
    case .tooMany: t("Too many at once. Try again in a moment.")
    case .noConnection: t("No connection to the server.")
    case .suspended: t("Your account is suspended: you can read, but not send.")
    case .identityChanged: t("Someone's identity has changed since you verified them.")
    case .unreadable, .notFetched, .tooLargeHere, .other: t("Something went wrong while sending.")
    }
}

/// Whether `unsentWords` say no more of a failure than that there was one.
func unexplained(_ why: NotSent) -> Bool {
    [.other, .unreadable, .notFetched, .tooLargeHere].contains(why)
}

/// What a message not sent says after `unsentWords`, quieter: what the server said where it
/// refused it (`serverSaid`); where it said nothing and the kind has no words of its own, how
/// the core put it (`message`). Never the refusal as the core passes it on ("[403 /
/// M_FORBIDDEN] …").
func unsentDetail(why: NotSent, serverSaid: String?, message: String) -> String? {
    if let serverSaid { return t("The server said: {words}", ["words": serverSaid]) }
    guard unexplained(why), !message.trimmed.isEmpty else { return nil }
    return message
}
