import Observation
import SwiftUI

// Hiding pictures from strangers, as the account keeps it (MSC4278, as Element X lets one):
// whether pictures and videos in conversations show by themselves, and whether invitations
// show pictures. As on Android (ui/PictureRules.kt) and the web (pictures.ts).

/// How the signed-in account wants pictures, kept up to date from the moment it is signed
/// in (`Chosen`, Looks.swift), and the pictures that were asked for one by one.
@Observable @MainActor
final class Shown {
    static let shared = Shown()

    /// Until the account's rules are known: as with nothing kept, pictures shown by themselves
    /// in private rooms only, as the core has it (pictures.rs); but without the offer of the
    /// choice (MediaOffer.swift), which the account may well have made.
    static let notKnownYet = PictureRules(media: .privateRooms, invitePictures: true, mediaChosen: true)

    private(set) var rules = Shown.notKnownYet
    /// The pictures and videos the user asked for, by where they are kept: one asked for
    /// stays shown for as long as the app runs.
    private(set) var asked: Set<String> = []

    @ObservationIgnored private weak var session: Session?
    @ObservationIgnored private var heard: Subscription?
    /// Counts the accounts followed: what an earlier one still says is not listened to.
    @ObservationIgnored private var turn = 0

    /// Follows what `session`'s account keeps; with nil (signed out), nothing.
    func follow(_ session: Session?) {
        guard session !== self.session || (session == nil && heard != nil) else { return }
        heard?.cancel()
        heard = nil
        self.session = session
        rules = Shown.notKnownYet
        asked = []
        turn += 1
        guard let session else { return }
        let mine = turn
        let userId = session.userId
        Task {
            let subscription = try? await session.client.subscribePictureRules(listener: PictureRulesHeard { [weak self] rules in
                // (For the extension for notifications, which shows pictures on an
                // invitation only where the account allows them.)
                AccountsHere.keepInvitationPictures(rules.invitePictures, of: userId)
                onMain {
                    guard let self, self.turn == mine else { return }
                    self.rules = rules
                }
            })
            if turn == mine { heard = subscription } else { subscription?.cancel() }
        }
    }

    /// What the server answered to a change made here: known at once, before sync says so.
    func took(_ rules: PictureRules) {
        self.rules = rules
        if let userId = session?.userId { AccountsHere.keepInvitationPictures(rules.invitePictures, of: userId) }
    }

    /// The user asked for the picture or video kept at `source`.
    func ask(for source: String) { asked.insert(source) }

    /// The picture of a room one is invited to, or nil where invitations are to show none:
    /// initials then, not a picture that someone one does not know could choose.
    func invitationPicture(_ mxc: String?) -> String? { rules.invitePictures ? mxc : nil }
}

final class PictureRulesHeard: PictureRulesListener, @unchecked Sendable {
    private let heard: @Sendable (PictureRules) -> Void
    init(_ heard: @escaping @Sendable (PictureRules) -> Void) { self.heard = heard }
    func onUpdate(rules: PictureRules) { heard(rules) }
}

/// Whether a picture or video in a room waits to be asked for: not one's own, which is always
/// shown; others' as the rules say ("private rooms" are those not anyone may join).
func mediaHidden(_ rules: PictureRules, roomIsPublic: Bool, own: Bool) -> Bool {
    !own && (rules.media == .never || (rules.media == .privateRooms && roomIsPublic))
}

private struct RoomIsPublicKey: EnvironmentKey {
    static let defaultValue = true
}

extension EnvironmentValues {
    /// Whether the room being shown is one anyone may join (as one is taken to be until
    /// known otherwise).
    var roomIsPublic: Bool {
        get { self[RoomIsPublicKey.self] }
        set { self[RoomIsPublicKey.self] = newValue }
    }
}

/// What stands where a message's picture or video would be while it waits to be asked for:
/// a button that shows it, with its name (its words are under it as ever). Nil for what is
/// shown by itself: one's own, a sound, a file, and anything the account's rules do not hide.
@MainActor
struct MediaWaiting: View {
    private let video: Bool
    private let filename: String
    private let source: String

    init?(_ body: EventBody, own: Bool, roomIsPublic: Bool) {
        // (Not an SVG drawing that could not be drawn: a file here, shown by its name, Svg.swift.)
        guard case let .media(kind, _, _, filename, source, thumbnail, mime, _, _, _, _, _, _) = body,
              kind == .image && Svg.shown(mime: mime, thumbnail: thumbnail, source: source) || kind == .video,
              mediaHidden(Shown.shared.rules, roomIsPublic: roomIsPublic, own: own),
              !Shown.shared.asked.contains(source) else { return nil }
        video = kind == .video
        self.filename = filename
        self.source = source
    }

    var body: some View {
        Button { Shown.shared.ask(for: source) } label: {
            VStack(alignment: .leading, spacing: Space.xxs) {
                Text(video ? t("Show the video") : t("Show the picture"))
                Text(filename).font(.bodySmall).foregroundStyle(InChat.onSurfaceVariant).lineLimit(2)
            }
        }
        .buttonStyle(.borderedPrimary(on: .message))
        .accessibilityIdentifier("media-hidden")
    }
}
