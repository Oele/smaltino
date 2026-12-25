import SwiftUI

// Previews of links: what a page says of itself, under the message that names it.
//
// The homeserver fetches the page, so it learns the link. For a room it can read anyway
// that is nothing new, and such rooms always get previews. For an encrypted room the core
// asks the server only when the user has switched that on, on this device
// (`ConversationChoices.previewsSealed`). A preview the sender sent along with the message
// (MSC4095) is shown as it is, and no server is asked; the card names the host its link
// really leads to, whatever the preview says. As on Android (ui/LinkCard.kt) and the web.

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

/// The links of a message that its reader can see: of one that hides a part of itself, not those
/// in a part that is not among `opened`. Nil where it hides nothing (the core then names none).
/// A link that is not in sight is not named anywhere: not in the message's menu, not by a
/// preview of its page, and nobody is asked for one. As on Android and the web.
func linksInSight(_ links: [MessageLink]?, opened: Set<Int>) -> [MessageLink]? {
    links?.filter { link in link.hidden.map { opened.contains(Int($0)) } ?? true }
}

/// Under a message's words, the preview of the first link in them, once the homeserver has
/// given one; or the preview its sender sent along (MSC4095, the core's `bundled.rs`), shown
/// as it is without asking any server. (Around the words, not a view beside them: one that
/// is empty until then would be asked for nothing, and one that is not would stand between
/// the words and what follows them.)
struct LinkCarded: ViewModifier {
    let session: Session
    let of: EventBody
    /// What the message says of its preview: sent along, none wanted, or nothing.
    var bundled: BundledPreview = .absent
    /// Of a message that hides a part of itself, its links that are in sight (`linksInSight`): a
    /// card is of one of those, and only those are asked about.
    var inSight: [String]?
    /// Whether the message is the user's own: the picture of a preview sent along waits as
    /// others' pictures do where the account hides them (PictureRules.swift), never one's own.
    var own = false
    /// The room to leave under the card, when there is one: a message's time, which stood
    /// beside its last words, is then under all (MessageView).
    var under: CGFloat = 0
    @Environment(\.conversationRoom) private var room
    @Environment(\.roomIsPublic) private var roomIsPublic
    @Environment(\.openURL) private var openURL
    @Environment(\.heldMessage) private var held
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

    @ViewBuilder
    func body(content: Content) -> some View {
        if let said {
            switch bundled {
            // Its sender wants none: none, and no server is asked.
            case .refused: content
            case let .given(given) where inSight?.contains(given.url) == false: content
            case let .given(given):
                VStack(alignment: .leading, spacing: Space.xs) {
                    content
                    card(given, sentAlong: true).padding(.bottom, under)
                }
            // Its sender points at a link of it: the server is asked about that one, as it
            // would be about the first.
            case let .askFor(url) where inSight?.contains(url) == false: content
            case let .askFor(url): asking(content, text: url, html: nil)
            case .absent:
                if let inSight {
                    // The first in sight, by itself; none where none is.
                    if let first = inSight.first { asking(content, text: first, html: nil) } else { content }
                } else {
                    asking(content, text: said.text, html: said.html)
                }
            }
        } else {
            content
        }
    }

    /// The words with the preview the homeserver gives of the first link in `text`.
    private func asking(_ content: Content, text: String, html: String?) -> some View {
        let sealedToo = ConversationChoices.shared.previewsSealed
        let name = LinkPreviews.name(room.id, text, html, sealedToo)
        let shown = preview ?? LinkPreviews.atHand(name)
        // (The card 4 under the words, as on Android and the web.)
        return VStack(alignment: .leading, spacing: Space.xs) {
            content
            if let shown {
                card(shown, sentAlong: false).padding(.bottom, under).transition(.opacity)
            }
        }
        // A card that comes once the homeserver answers opens out and fades in, rather than
        // pushing what follows it down at once. (Its picture's place is in it from the
        // start: `LinkPicture`.)
        .motion(Motion.standard(), value: shown != nil)
        .task(id: name) { preview = await LinkPreviews.of(session, room.id, text, html, sealedToo) }
    }

    @ViewBuilder
    private func card(_ shown: LinkPreview, sentAlong: Bool) -> some View {
        // The picture of a preview sent along is the sender's choice, as a picture they sent
        // is: it waits where the account hides those, until asked for.
        if sentAlong, let image = shown.image,
           mediaHidden(Shown.shared.rules, roomIsPublic: roomIsPublic, own: own), !Shown.shared.asked.contains(image) {
            HStack(alignment: .top, spacing: Space.s) {
                HeldButton(held: held) { Shown.shared.ask(for: image) } label: {
                    Image(systemName: "photo")
                        .foregroundStyle(InChat.onSurfaceVariant)
                        .frame(width: 56, height: 56)
                        .background(InChat.surfaceVariant, in: RoundedRectangle(cornerRadius: Radius.xs))
                }
                .accessibilityLabel(t("Show the picture"))
                .accessibilityIdentifier("link-picture-hidden")
                opening(shown) { LinkWords(preview: shown) }
            }
            .padding(Space.s)
            .background(InChat.surface, in: RoundedRectangle(cornerRadius: Radius.s))
        } else {
            opening(shown) {
                LinkFace(session: session, preview: shown)
                    .padding(Space.s)
                    // The conversation's ground, on the message's own, as on Android.
                    .background(InChat.surface, in: RoundedRectangle(cornerRadius: Radius.s))
            }
        }
    }

    /// What opens the link a card is of: the link itself, never an address its preview gives.
    private func opening<Label: View>(_ shown: LinkPreview, @ViewBuilder _ label: @escaping () -> Label) -> some View {
        HeldButton(held: held) {
            if let url = URL(string: shown.url) { openURL(url) }
        } label: {
            label()
        }
        .accessibilityHint(t("Open the link"))
        .accessibilityIdentifier("link-card")
    }
}

/// A button in a message: touched it does its own, and a long press on it is the message's
/// (what can be done with it), as anywhere on the message, on Android and on the web. (A Button
/// keeps a long press to itself, and does its own as it is let go.)
struct HeldButton<Label: View>: View {
    let held: (() -> Void)?
    let action: () -> Void
    @ViewBuilder let label: () -> Label
    @State private var pressing = false

    var body: some View {
        label()
            .contentShape(Rectangle())
            .pressedLook(pressing)
            .onTapGesture(perform: action)
            .onLongPressGesture(minimumDuration: 0.4) {
                held?()
            } onPressingChanged: { now in
                pressing = now
            }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction(.default) { action() }
    }
}

/// What a link's card says, with the page's picture, small, before it: the card under a
/// message and the one above the box alike (BoxPreview.swift).
struct LinkFace: View {
    let session: Session
    let preview: LinkPreview

    var body: some View {
        HStack(alignment: .top, spacing: Space.s) {
            if let image = preview.image {
                LinkPicture(session: session, mxc: image)
            }
            LinkWords(preview: preview)
        }
    }
}

/// What the page calls itself, which it chooses freely (a page may call itself the user's
/// bank), with where the link really leads beside it; where it calls itself nothing else,
/// that alone. Then its title and what it says. As on Android and the web.
struct LinkWords: View {
    let preview: LinkPreview

    var body: some View {
        let site = if let named = preview.site, named.lowercased() != preview.host.lowercased() {
            "\(named) · \(preview.host)"
        } else {
            preview.host
        }
        VStack(alignment: .leading, spacing: Space.xxs) {
            Text(site).font(.labelSmall).foregroundStyle(InChat.onSurfaceVariant).lineLimit(1)
            if let title = preview.title {
                Text(title).font(.titleSmall).lineLimit(2)
            }
            if let description = preview.description {
                Text(description).font(.bodySmall).lineLimit(3)
            }
        }
        .multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// The page's picture, small, beside what it says: its place is kept from the start, on a
/// ground of its own until the picture comes, so that what the card says does not move.
/// `mxc` is the preview's `image`: an `mxc://` URI, or for a picture sent along encrypted a
/// handle, which `Session.avatar` takes as well (the core gives that one whole, decrypted).
struct LinkPicture: View {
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
