import SwiftUI

// The choice of when pictures and videos show, offered once: by the latest picture or video
// that waits to be asked for, in a conversation, a thread or a room's files, as long as the
// account keeps no such choice (made by any client: `PictureRules.mediaChosen`, pictures.rs).
// A card in place, not a dialog: "Always show" or "Keep as is" keeps the choice with the
// account, and the card is gone on every device; "More choices" opens the setting. Not while
// parental control holds, whose settings are behind its code. As on Android (ui/MediaOffer.kt)
// and the web (MediaOffer.tsx), with their words.

/// Whether the choice is offered: the account keeps none, and parental control does not hold.
@MainActor func mediaOffered() -> Bool {
    !Shown.shared.rules.mediaChosen && !ParentalControl.shared.locked
}

/// Whether `message` has a picture or a video of someone else's that waits to be asked for,
/// or the picture of a link's preview sent along with it (LinkCard.swift).
@MainActor func waitsInMessage(_ message: Message, roomIsPublic: Bool) -> Bool {
    guard !message.isOwn, mediaHidden(Shown.shared.rules, roomIsPublic: roomIsPublic, own: false) else { return false }
    if case let .media(kind, _, _, _, source, thumbnail, mime, _, _, _, _, _, _) = message.body {
        // (An SVG drawing that could not be drawn is a file here, shown by its name: Svg.swift.)
        return (kind == .image && Svg.shown(mime: mime, thumbnail: thumbnail, source: source) || kind == .video)
            && !Shown.shared.asked.contains(source)
    }
    guard case let .given(preview) = message.linkPreview, let image = preview.image else { return false }
    return !Shown.shared.asked.contains(image)
}

private struct PictureSettingKey: EnvironmentKey {
    static let defaultValue: (() -> Void)? = nil
}

extension EnvironmentValues {
    /// Opens the settings at the choice of when pictures and videos show (RoomsView.swift).
    var pictureSetting: (() -> Void)? {
        get { self[PictureSettingKey.self] }
        set { self[PictureSettingKey.self] = newValue }
    }
}

/// The card that offers the choice: what is so now, and the ways to keep it or change it.
/// Read by VoiceOver as one group with its buttons, and not said by itself as it comes.
struct MediaOffer: View {
    let session: Session

    @Environment(\.pictureSetting) private var pictureSetting
    @State private var busy = false
    @State private var problem: String?

    private var words: String { t("Pictures and videos from others in public rooms wait until you tap them, for your privacy.") }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            HStack(alignment: .top, spacing: Space.m) {
                Image(systemName: "eye.slash")
                    .foregroundStyle(InChat.onSurfaceVariant)
                    .accessibilityHidden(true)
                Text(words)
                    .font(.bodyMedium)
                    .foregroundStyle(InChat.onSurface)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.leading, Space.xs)
            .padding(.trailing, Space.s)
            OfferActions(spacing: Space.xs, first: pictureSetting != nil) {
                if let pictureSetting {
                    action(t("More choices"), id: "media-offer-more", enabled: true, act: pictureSetting)
                }
                action(t("Always show"), id: "media-offer-always", enabled: !busy) { choose(.always) }
                action(t("Keep as is"), id: "media-offer-keep", enabled: !busy) { choose(.privateRooms) }
            }
            if let problem { ErrorText(problem, id: "media-offer-problem") }
        }
        .padding(.top, Space.m)
        .padding(.leading, Space.m)
        .padding(.trailing, Space.xs)
        .padding(.bottom, Space.xxs)
        .frame(maxWidth: 448, alignment: .leading)
        .background(InChat.surface, in: RoundedRectangle(cornerRadius: Radius.m))
        .overlay(RoundedRectangle(cornerRadius: Radius.m).strokeBorder(InChat.outlineVariant))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("media-offer")
    }

    /// A text button, as Material's in a card, in the conversation's primary colour.
    private func action(_ title: String, id: String, enabled: Bool, act: @escaping () -> Void) -> some View {
        Button(action: act) {
            Text(title).font(.labelLarge)
                .foregroundStyle(Theme.primary.opacity(enabled ? 1 : 0.38))
                .padding(.horizontal, Space.m)
                .frame(minHeight: Touch.least)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .disabled(!enabled)
        .accessibilityIdentifier(id)
    }

    /// Keeps `media` with the account, under both names of its config (pictures.rs): the
    /// card goes as the rules say a choice is kept.
    private func choose(_ media: ShowMedia) {
        busy = true
        problem = nil
        Task {
            do {
                Shown.shared.took(try await session.client.setMediaShown(media: media))
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}

/// The card's buttons: with `first`, the first at the start and the others at the end, on one
/// line where they all fit on it; else, on as many lines as they need, each line at the end
/// (a large size of text). As Android's FlowRow and the web's wrapping row. (One layout, not a
/// `ViewThatFits`: LargeText.swift.)
private struct OfferActions: Layout {
    let spacing: CGFloat
    let first: Bool

    private func lines(_ width: CGFloat?, _ subviews: Subviews) -> [[LayoutSubviews.Element]] {
        var lines: [[LayoutSubviews.Element]] = [[]]
        var used: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified).width
            if let width, !lines[lines.count - 1].isEmpty, used + spacing + size > width {
                lines.append([])
                used = 0
            }
            used += (lines[lines.count - 1].isEmpty ? 0 : spacing) + size
            lines[lines.count - 1].append(subview)
        }
        return lines
    }

    private func size(of line: [LayoutSubviews.Element]) -> CGSize {
        let sizes = line.map { $0.sizeThatFits(.unspecified) }
        return CGSize(width: sizes.map(\.width).reduce(0, +) + spacing * CGFloat(max(line.count - 1, 0)),
                      height: sizes.map(\.height).max() ?? 0)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil }
        let sizes = lines(width, subviews).map(size(of:))
        return CGSize(width: width ?? sizes.map(\.width).max() ?? 0, height: sizes.map(\.height).reduce(0, +))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let lines = lines(bounds.width, subviews)
        var y = bounds.minY
        for line in lines {
            let whole = size(of: line)
            var x = bounds.maxX - whole.width
            for (index, subview) in line.enumerated() {
                let size = subview.sizeThatFits(.unspecified)
                // (The way to more choices at the start, where all stand on one line.)
                let at = first && lines.count == 1 && index == 0 ? bounds.minX : x
                subview.place(at: CGPoint(x: at, y: y + whole.height / 2), anchor: .leading, proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += whole.height
        }
    }
}
