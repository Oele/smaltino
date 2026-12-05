import SwiftUI

// Previews of links: what a page says of itself, under the message that names it.
//
// The homeserver fetches the page, so it learns the link. For a room it can read anyway
// that is nothing new, and such rooms always get previews. For an encrypted room the core
// asks the server only when the user has switched that on, on this device
// (`ConversationChoices.previewsSealed`). As on Android (ui/LinkCard.kt) and the web.

/// The previews that were asked for, kept while the app runs: a message that comes into
/// sight again has its card at once, at the height it had.
@MainActor
private enum LinkPreviews {
    /// By what was asked; an answer of none is kept too.
    private static var kept: [String: LinkPreview?] = [:]

    static func name(_ roomId: String, _ text: String, _ html: String?, _ sealedToo: Bool) -> String {
        "\(roomId) \(sealedToo) \(text) \(html ?? "")"
    }

    static func atHand(_ name: String) -> LinkPreview? { kept[name] ?? nil }

    static func of(_ session: Session, _ roomId: String, _ text: String, _ html: String?, _ sealedToo: Bool) async -> LinkPreview? {
        let name = name(roomId, text, html, sealedToo)
        if let known = kept[name] { return known }
        // (What could not be asked is asked again the next time.)
        do {
            let answer = try await session.client.linkPreview(roomId: roomId, text: text, html: html, sealedToo: sealedToo)
            if kept.count > 500 { kept.removeAll() }
            kept[name] = .some(answer)
            return answer
        } catch {
            return nil
        }
    }
}

/// Under a message's words, the preview of the first link in them, once the homeserver has
/// given one. (Around the words, not a view beside them: one that is empty until then
/// would be asked for nothing, and one that is not would stand between the words and what
/// follows them.)
struct LinkCarded: ViewModifier {
    let session: Session
    let of: EventBody
    /// The room to leave under the card, when there is one: a message's time, which stood
    /// beside its last words, is then under all (MessageView).
    var under: CGFloat = 0
    @Environment(\.conversationRoom) private var room
    @Environment(\.openURL) private var openURL
    @State private var preview: LinkPreview?

    /// The words a link may stand in, and their formatting: not a file's. Where the message
    /// is formatted, the preview is of the first link that shows (a link's address may be
    /// another than the words it stands under say), as on Android and the web.
    private var said: (text: String, html: String?)? {
        switch of {
        case let .text(text, html), let .notice(text, html), let .emote(text, html):
            room.id.isEmpty || (addresses(in: text).isEmpty && html?.range(of: "href=", options: .caseInsensitive) == nil)
                ? nil : (text: text, html: html)
        default: nil
        }
    }

    func body(content: Content) -> some View {
        if let said {
            let (text, html) = said
            let sealedToo = ConversationChoices.shared.previewsSealed
            let name = LinkPreviews.name(room.id, text, html, sealedToo)
            let shown = preview ?? LinkPreviews.atHand(name)
            // (The card 4 under the words, as on Android and the web.)
            VStack(alignment: .leading, spacing: Space.xs) {
                content
                if let shown {
                    card(shown).padding(.bottom, under).transition(.opacity)
                }
            }
            // A card that comes once the homeserver answers opens out and fades in, rather than
            // pushing what follows it down at once. (Its picture's place is in it from the
            // start: `LinkPicture`.)
            .motion(Motion.standard(), value: shown != nil)
            .task(id: name) { preview = await LinkPreviews.of(session, room.id, text, html, sealedToo) }
        } else {
            content
        }
    }

    private func card(_ shown: LinkPreview) -> some View {
        // What the page calls itself, which it chooses freely (a page may call itself the
        // user's bank), with where the link really leads beside it; where it calls itself
        // nothing else, that alone. As on Android and the web.
        let site = if let named = shown.site, named.lowercased() != shown.host.lowercased() {
            "\(named) · \(shown.host)"
        } else {
            shown.host
        }
        return Button {
            if let url = URL(string: shown.url) { openURL(url) }
        } label: {
            HStack(alignment: .top, spacing: Space.s) {
                if let image = shown.image {
                    LinkPicture(session: session, mxc: image)
                }
                VStack(alignment: .leading, spacing: Space.xxs) {
                    Text(site).font(.labelSmall).foregroundStyle(InChat.onSurfaceVariant).lineLimit(1)
                    if let title = shown.title {
                        Text(title).font(.titleSmall).lineLimit(2)
                    }
                    if let description = shown.description {
                        Text(description).font(.bodySmall).lineLimit(3)
                    }
                }
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(Space.s)
            // The conversation's ground, on the message's own, as on Android.
            .background(InChat.surface, in: RoundedRectangle(cornerRadius: Radius.s))
            .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        .accessibilityHint(t("Open the link"))
        .accessibilityIdentifier("link-card")
    }
}

/// The page's picture, small, beside what it says: its place is kept from the start, on a
/// ground of its own until the picture comes, so that what the card says does not move.
private struct LinkPicture: View {
    let session: Session
    let mxc: String
    @State private var image: UIImage?

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                InChat.surfaceVariant
            }
        }
        .frame(width: 56, height: 56)
        .clipShape(RoundedRectangle(cornerRadius: Radius.xs))
        .accessibilityHidden(true)
        .task(id: mxc) { image = await session.avatar(mxc, size: 56) }
    }
}
