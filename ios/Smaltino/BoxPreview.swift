import Observation
import SwiftUI

// The preview of the link in the box, to go along with the message (MSC4095, the core's
// bundled.rs): the sender's app asks its own homeserver about the link once, and no reader's
// server need fetch the page. In a room the server can read, the card comes by itself a moment
// after the link is written; in an encrypted one it is offered, and fetched only when asked
// for, since that shows the server the link (unless previews were switched on there,
// `ConversationChoices.previewsSealed`). The card can be taken away: the message then says that
// none is wanted. Where the server says it makes no previews (`m.preview_url`, Matrix 1.20),
// none is asked for or offered; the card a message being corrected came with still shows. As
// on Android (ui/Room.kt) and the web (LinkCard.tsx).

/// What the box knows of the preview of its first link.
@Observable @MainActor
final class BoxPreview {
    /// What stands above the box for its link.
    enum Showing: Equatable {
        case nothing
        /// The way to ask for it, where it does not come by itself.
        case offer
        case card(LinkPreview)
        /// None could be had: said so, with the way to try again.
        case failed
    }

    /// The first link in the box, as a preview names it.
    private(set) var link: String?
    /// The preview of a link, once given: its `url` says which.
    private(set) var preview: LinkPreview?
    /// The link whose card was taken away.
    private(set) var removed: String?
    /// The link a preview was asked for, where none comes by itself.
    private(set) var asked: String?
    /// The link of a message being corrected that went without a preview: not asked about
    /// by itself, nor offered, while the box keeps it (the proposal: no preview the user did
    /// not ask for by writing the link).
    private(set) var unasked: String?
    /// The link whose preview could not be had (or of which the server had none): not asked
    /// about again by itself, only when the user tries again.
    private(set) var failed: String?
    /// Whether the homeserver makes previews of links, as it says (the core reads it once a
    /// session), once known: where it makes none, none is asked for or offered.
    var made: Bool?
    /// Whether the preview of the link is asked for by itself: where previews come by
    /// themselves and the server makes them.
    @ObservationIgnored private var automatic = false
    @ObservationIgnored private var fetching: Task<Void, Never>?

    /// How long the link stands still before its preview is asked for by itself: not one
    /// for each letter of it as it is typed.
    private static let settle = Duration.milliseconds(700)

    /// What stands above the box: `automatic` where previews come by themselves.
    func showing(automatic: Bool) -> Showing {
        guard let link, removed != link else { return .nothing }
        if let preview, preview.url == link { return .card(preview) }
        guard made == true else { return .nothing }
        if failed == link { return .failed }
        if automatic || asked == link || unasked == link { return .nothing }
        return .offer
    }

    /// What the sender chose, for the message as it goes: the card shown, or none wanted;
    /// nil where the message says nothing of previews.
    var choice: OutgoingPreview? {
        guard let link else { return nil }
        if removed == link { return .removed(url: link) }
        if let preview, preview.url == link { return .bundle(preview: preview) }
        return nil
    }

    /// The words in the box, or whether previews come by themselves, changed: the card follows
    /// the first link, asked for a moment later where `automatic` and the server makes previews
    /// (with `sealedToo`, the user's word that the server may learn links from encrypted rooms).
    func follow(_ words: String, session: Session, roomId: String, automatic: Bool, sealedToo: Bool) {
        let now = firstLink(text: words)
        let automatic = automatic && made == true
        guard now != link || automatic != self.automatic else { return }
        link = now
        self.automatic = automatic
        fetching?.cancel()
        guard let now, automatic, removed != now, unasked != now, failed != now, preview?.url != now else { return }
        fetching = Task { [weak self] in
            try? await Task.sleep(for: Self.settle)
            guard !Task.isCancelled else { return }
            await self?.fetch(now, session: session, roomId: roomId, sealedToo: sealedToo)
        }
    }

    /// The user asked for the preview of the box's link, which shows it to their server; or
    /// asked again for one that could not be had (the server is then asked anew, whatever it
    /// answered before).
    func ask(session: Session, roomId: String) {
        guard let link else { return }
        let again = failed == link
        asked = link
        failed = nil
        fetching?.cancel()
        fetching = Task { [weak self] in
            await self?.fetch(link, session: session, roomId: roomId, sealedToo: true, again: again)
        }
    }

    /// The card is taken away: the message goes without one, saying so.
    func remove() {
        removed = link
        fetching?.cancel()
    }

    /// Begins anew: for a new message, or for the correction of `message`, with its preview
    /// as it went (its card back, or none wanted, or none asked for by itself).
    func start(for message: Message? = nil) {
        fetching?.cancel()
        link = nil
        preview = nil
        removed = nil
        asked = nil
        unasked = nil
        failed = nil
        guard let message else { return }
        let first = firstLink(text: messageText(message.body).text)
        link = first
        switch message.linkPreview {
        case let .given(given) where given.url == first: preview = given
        case .refused: removed = first
        default: unasked = first
        }
    }

    private func fetch(_ link: String, session: Session, roomId: String, sealedToo: Bool, again: Bool = false) async {
        let found: LinkPreview?
        if again {
            found = try? await session.client.linkPreviewAgain(roomId: roomId, text: link, html: nil, sealedToo: sealedToo)
        } else {
            found = try? await session.client.linkPreview(roomId: roomId, text: link, html: nil, sealedToo: sealedToo)
        }
        guard !Task.isCancelled, self.link == link else { return }
        // None to be had is said as a failure is: the user may try again.
        guard let found else {
            failed = link
            return
        }
        preview = found
    }
}

/// Above the box: the card of its link's preview, which can be taken away, or the way to ask
/// for one; where none could be had, that, with the way to try again.
struct BoxPreviewCard: View {
    let session: Session
    let box: BoxPreview
    let automatic: Bool
    let ask: () -> Void

    var body: some View {
        switch box.showing(automatic: automatic) {
        case .nothing:
            EmptyView()
        case .failed:
            HStack(alignment: .firstTextBaseline, spacing: Space.s) {
                Text(t("Could not get a preview."))
                    .font(.bodySmall).foregroundStyle(InChat.onSurfaceVariant)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Button(action: ask) { Text(t("Try again")).font(.labelLarge).touchArea() }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("try-preview-again")
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("preview-failed")
            .padding(.horizontal, Space.m)
            .padding(.top, Space.s)
        case .offer:
            // Asked for here, it shows the link to the user's server, which they are told.
            Button(action: ask) {
                HStack(spacing: Space.s) {
                    Image(systemName: "link").foregroundStyle(InChat.onSurfaceVariant)
                    VStack(alignment: .leading, spacing: Space.xxs) {
                        Text(t("Add a preview")).font(.labelLarge)
                        Text(t("Your homeserver fetches it, and so learns this link."))
                            .font(.bodySmall).foregroundStyle(InChat.onSurfaceVariant)
                    }
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(Space.s)
                .background(InChat.surfaceContainerHigh, in: RoundedRectangle(cornerRadius: Radius.s))
                .contentShape(Rectangle())
            }
            .buttonStyle(.pressed)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .accessibilityIdentifier("add-preview")
            .padding(.horizontal, Space.m)
            .padding(.top, Space.s)
        case let .card(preview):
            HStack(alignment: .top, spacing: Space.s) {
                LinkFace(session: session, preview: preview)
                    .accessibilityElement(children: .combine)
                    .accessibilityLabel(t("Preview: {title}", ["title": preview.title ?? preview.host]))
                    .accessibilityValue(preview.host)
                    .accessibilityIdentifier("outgoing-preview")
                Button { box.remove() } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(InChat.onSurfaceVariant).touchArea()
                }
                .accessibilityLabel(t("Remove the preview"))
                .accessibilityIdentifier("remove-preview")
            }
            .padding(Space.s)
            .background(InChat.surfaceContainerHigh, in: RoundedRectangle(cornerRadius: Radius.s))
            .padding(.horizontal, Space.m)
            .padding(.top, Space.s)
            .transition(.opacity)
        }
    }
}
