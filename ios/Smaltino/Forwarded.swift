import SwiftUI

/// Where a forwarded message was first written, over what it says (MSC2723): from whom and
/// when, as the forwarder's app says; the message stays the forwarder's. Where the reader is
/// in that room, a touch leads to the original as a link to a message does (`followLink`,
/// MatrixLinks.swift); else it only says so. As on the web (`Forwarded` in RoomView.tsx) and
/// on Android (`Forwarded` in ui/Room.kt): a quiet line in the colour of a reply's quote,
/// with the forward's drawing, read out as one ("Forwarded from X, date").
struct Forwarded: View {
    let from: ForwardedFrom
    @Environment(\.followLink) private var followLink

    var body: some View {
        let name = from.senderName ?? from.sender
        let date = dayAndTime(from.timestamp)
        let said = t("Forwarded from {name}, {date}", ["name": name, "date": date])
        if let link = from.link, let url = URL(string: link) {
            Button {
                _ = followLink(url)
            } label: {
                line(name, date)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(said)
            .accessibilityIdentifier("forwarded")
        } else {
            line(name, date)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(said)
                .accessibilityIdentifier("forwarded")
        }
    }

    /// The drawing, then "Forwarded from **X** · date", the name in bold.
    private func line(_ name: String, _ date: String) -> some View {
        let words = t("Forwarded from {name}", ["name": name])
        var shown = AttributedString(words)
        if let at = shown.range(of: name) {
            shown[at].inlinePresentationIntent = .stronglyEmphasized
            shown[at].foregroundColor = InChat.onSurface
        }
        shown += AttributedString(" · \(date)")
        return HStack(alignment: .firstTextBaseline, spacing: Space.xs) {
            Image(systemName: "arrowshape.turn.up.right")
                .imageScale(.small)
            Text(shown)
                .fixedSize(horizontal: false, vertical: true)
        }
        .font(.labelMedium)
        .foregroundStyle(InChat.onSurfaceVariant)
        .padding(.vertical, Space.xxs)
        .contentShape(Rectangle())
    }
}
