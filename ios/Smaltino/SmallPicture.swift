import SwiftUI

/// A message's picture, small beside a line of its words: in what an answer quotes, and in the
/// list of pinned messages. Nothing where others' pictures wait to be asked for in the room and
/// this one was not (it is not loaded either), nor where it cannot be had: the words beside it
/// say that it is a picture. As on the web (SmallPicture.tsx) and Android (SmallPicture.kt).
struct PictureBeside: View {
    let session: Session
    let picture: SmallPicture
    @Environment(\.roomIsPublic) private var roomIsPublic
    @State private var image: UIImage?
    /// The one that could not be had.
    @State private var failed: String?

    /// How large it is on every side.
    private static let side: CGFloat = 40

    private var waits: Bool {
        mediaHidden(Shown.shared.rules, roomIsPublic: roomIsPublic, own: picture.isOwn) && !Shown.shared.asked.contains(picture.source)
    }

    var body: some View {
        if !waits, failed != picture.shown {
            Group {
                if let image {
                    Image(uiImage: image).resizable().scaledToFill()
                } else {
                    InChat.surfaceVariant
                }
            }
            .frame(width: Self.side, height: Self.side)
            .clipShape(RoundedRectangle(cornerRadius: Radius.xs))
            .accessibilityHidden(true)
            .task(id: picture.shown) {
                let drawing = Svg.isSvg(picture.mime)
                image = drawing ? session.drawingAtHand(picture.shown, side: Svg.smallSide) : session.pictureAtHand(picture.shown)
                guard image == nil else { return }
                let came = drawing ? await session.drawing(picture.shown, side: Svg.smallSide) : await session.picture(picture.shown)
                guard !Task.isCancelled else { return }
                image = came
                if came == nil { failed = picture.shown }
            }
        }
    }
}
