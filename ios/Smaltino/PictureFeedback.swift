import SwiftUI

// What a picture says of itself while it is on its way, in either direction: one of one's
// own that is being sent, and one that is being fetched to be shown. As on the web
// (RoomView.tsx, `PendingPicture`; PictureRetry.tsx; media.ts, `usePictureMedia`).

/// How long a picture may take, on its way out or in, before it says that it is taking longer.
let pictureSlowAfter: Duration = .seconds(10)

/// Where the download of a picture that is shown stands.
enum PictureLoad: Equatable {
    case loading
    /// Still on its way after `pictureSlowAfter`: it may yet come, until it is tried again.
    case slow
    case failed
    case ready

    /// Whether it says so, with a way to try again (`PictureRetry`).
    var troubled: Bool { self == .slow || self == .failed }
}

/// A picture that is being fetched, after a moment (so that one already at hand does not
/// flash it): a small wheel and its words, on one line, which fits the shallowest picture.
struct LoadingPicture: View {
    @State private var shown = false
    /// Whether the system is asked for less motion: it then shows at once.
    @Environment(\.accessibilityReduceMotion) private var reduced

    var body: some View {
        HStack(spacing: Space.s) {
            ProgressView().controlSize(.small)
            Text(t("Loading picture…"))
                .font(.bodySmall)
                .foregroundStyle(InChat.onSurfaceVariant)
                .lines(1)
        }
        .padding(.horizontal, Space.s)
        .opacity(shown ? 1 : 0)
        .task {
            try? await Task.sleep(for: .seconds(Motion.medium))
            withAnimation(reduced ? nil : .easeIn(duration: Motion.short)) { shown = true }
        }
    }
}

/// Over a picture that has not come: that it is taking longer, or that it could not be
/// loaded; a way to try again, for this picture alone; and, where a small version of it was
/// asked for, a way to open the whole of it, which may still come. In the conversation's
/// colours, or, `onBlack`, in white on the viewer's black.
struct PictureRetry: View {
    let slow: Bool
    let again: () -> Void
    var original: (() -> Void)?
    var onBlack = false

    var body: some View {
        VStack(spacing: Space.xxs) {
            Text(slow ? t("This picture is taking longer to load.") : t("This picture could not be loaded."))
                .font(.bodySmall)
                .foregroundStyle(onBlack ? Color.white : slow ? InChat.onSurfaceVariant : Theme.error)
                .multilineTextAlignment(.center)
                .accessibilityIdentifier("picture-trouble")
            // (Each touched over 44 points, as the ways under a message that was not sent.)
            HStack(spacing: Space.l) {
                Button(action: again) { Text(t("Try again")).touchArea() }
                    .accessibilityIdentifier("picture-again")
                if let original {
                    Button(action: original) { Text(t("Open original")).touchArea() }
                        .accessibilityIdentifier("picture-original")
                }
            }
            .font(.bodySmall.weight(.medium))
            .buttonStyle(.borderless)
            .tint(onBlack ? Color.white : Theme.primary)
        }
        .padding(.horizontal, Space.s)
        .padding(.vertical, Space.xs)
    }
}

/// Under one's own picture while it is being sent, in the place of the ring that says so:
/// the ring with its words, "Sending…", which say to look at the connection once it is
/// taking longer; and the way to stop it, asked first: the send queue may have sent it
/// already, and it is then taken out of the conversation again.
struct PendingPicture: View {
    let stop: () -> Void
    @State private var slow = false
    @State private var asking = false

    var body: some View {
        let words = slow ? t("Still sending. Check your connection.") : t("Sending…")
        HStack(alignment: .firstTextBaseline, spacing: Space.s) {
            HStack(spacing: Space.xs) {
                Text(words)
                    .font(.labelSmall)
                    .foregroundStyle(InChat.onSurfaceVariant)
                    .multilineTextAlignment(.trailing)
                SentMark(sent: false).accessibilityHidden(true)
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(words)
            .accessibilityAddTraits(.updatesFrequently)
            .accessibilityIdentifier("pending-picture")
            Button { asking = true } label: { Text(t("Stop sending")).touchArea() }
                .font(.labelSmall.weight(.medium))
                .buttonStyle(.borderless)
                .accessibilityIdentifier("stop-sending")
        }
        .task {
            try? await Task.sleep(for: pictureSlowAfter)
            if !Task.isCancelled { slow = true }
        }
        .alert(t("Stop sending this attachment?"), isPresented: $asking) {
            Button(t("Stop sending"), role: .destructive, action: stop)
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("If it was already sent, Smaltino will ask the server to remove it from the conversation."))
        }
    }
}
