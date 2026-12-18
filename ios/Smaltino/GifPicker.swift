import SwiftUI

// GIFs from Giphy, where the build was given a key for it: those much used right now, or
// those found for what is typed. A touch fetches one and lays it ready as a picture, so that
// whoever reads it asks Giphy for nothing. As on Android (ui/Stickers.kt, `Gifs`).

/// The search for GIFs: the key the build was given for it (scripts/build-ios.sh,
/// `Build.giphy`), without which there is none.
enum GifSearch {
    static var key: String {
        #if DEBUG
        // A test has the tab shown, and answers for Giphy itself (`standsIn`).
        if standsIn { return "a key for the test" }
        #endif
        return Build.giphy
    }

    /// Whether what is asked of Giphy is answered here instead: the tests never call Giphy.
    static var standsIn: Bool {
        #if DEBUG
        ProcessInfo.processInfo.arguments.contains("--giphy-stand-in")
        #else
        false
        #endif
    }

    /// What is found for `sought`, or what is much used when nothing is sought.
    static func find(_ client: Client, _ sought: String) async throws -> [Gif] {
        #if DEBUG
        if standsIn {
            // One picture, named after what was asked; none for "nothing".
            if sought.trimmed == "nothing" { return [] }
            return [Gif(id: "stand-in", title: sought.trimmed.isEmpty ? "Much Used" : "Found \(sought.trimmed)",
                        previewUrl: "stand-in:small", previewWidth: 32, previewHeight: 24,
                        url: "stand-in:whole", width: 32, height: 24)]
        }
        #endif
        return try await client.gifSearch(key: key, sought: sought)
    }

    static func bytes(_ client: Client, _ url: String) async throws -> Data {
        #if DEBUG
        if standsIn, let turning = Data(base64Encoded: turningGif) { return turning }
        #endif
        return try await client.gifBytes(url: url)
    }

    #if DEBUG
    /// Two pictures of one colour each, 32 by 24, a fifth of a second apart: a GIF that turns
    /// from red to blue and back (the one Android's tests send).
    private static let turningGif = "R0lGODlhIAAYAIEAAMg8HgAAAAAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQAFAAAACwAAAAAIAAYAAAILwABCBxIsKDBgwgTKlzIsKHDhxAjSpxIsaLFixgzatzIsaPHjyBDihxJsqTJjQEBACH5BAEUAAEALAAAAAAgABgAgR48yAAAAAAAAAAAAAgvAAEIHEiwoMGDCBMqXMiwocOHECNKnEixosWLGDNq3Mixo8ePIEOKHEmypMmNAQEAOw=="
    #endif
}

/// How long after the last letter a search is sent: not one for every letter.
private let searchAfter = Duration.milliseconds(400)

/// The GIFs' side of the picker.
struct GifBody: View {
    let session: Session
    /// One was chosen and fetched: the caller's to lay ready.
    let pick: (Picked) -> Void
    /// Told while the search has the keyboard.
    var searching: (Bool) -> Void = { _ in }

    @State private var sought = ""
    @State private var found: [Gif]?
    @State private var problem: String?
    @State private var sending: String?
    @FocusState private var seeking: Bool
    /// Under the box, the conversation's colours; elsewhere, the theme's.
    @Environment(\.inChat) private var inChat

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SearchField(t("Search Giphy"), text: $sought, id: "gif-search", size: .compact, focus: $seeking)
            if let problem {
                // (Under the field: typing again asks again.)
                ErrorText(problem, kind: .field, id: "gif-problem").padding(.top, Space.xs)
            }
            ScrollView {
                if let found {
                    if found.isEmpty {
                        EmptyState(text: t("Giphy has nothing by that name."), inset: false)
                    } else {
                        columns(found)
                    }
                } else if problem == nil {
                    LoadingInline(words: t("Asking Giphy…"), inset: false)
                }
            }
            .padding(.top, Space.s)
            // Giphy asks that its name stands wherever its pictures are offered.
            Text(t("Powered by GIPHY"))
                .font(.labelSmall)
                .foregroundStyle(inChat ? InChat.onSurfaceVariant : Theme.onSurfaceVariant)
                .frame(maxWidth: .infinity, alignment: .trailing)
                .padding(.top, Space.xxs)
        }
        .task(id: sought) {
            if !sought.isEmpty {
                try? await Task.sleep(for: searchAfter)
                if Task.isCancelled { return }
            }
            do {
                found = try await GifSearch.find(session.client, sought)
                problem = nil
            } catch {
                if !Task.isCancelled { problem = said(error) }
            }
        }
        .onChange(of: seeking) { searching(seeking) }
    }

    /// Two columns side by side that share the whole width; each picture as wide as its
    /// column and as tall as its shape asks, put where the columns are shortest.
    private func columns(_ all: [Gif]) -> some View {
        var sides: [[Gif]] = [[], []]
        var tall: [CGFloat] = [0, 0]
        for gif in all {
            let to = tall[0] <= tall[1] ? 0 : 1
            sides[to].append(gif)
            tall[to] += 1 / shape(gif)
        }
        return HStack(alignment: .top, spacing: Space.xs) {
            ForEach(0..<2, id: \.self) { side in
                LazyVStack(spacing: Space.xs) {
                    ForEach(sides[side], id: \.id) { gif in tile(gif) }
                }
            }
        }
    }

    /// How wide a picture is for its height, kept within what a column can show.
    private func shape(_ gif: Gif) -> CGFloat {
        min(max(CGFloat(gif.previewWidth) / CGFloat(max(gif.previewHeight, 1)), 0.4), 2.5)
    }

    private func tile(_ gif: Gif) -> some View {
        Button {
            sending = gif.id
            problem = nil
            Task {
                do {
                    // (Without what a program wrote into it, as every picture sent.)
                    let bytes = MediaMetadata.withoutMetadata(try await GifSearch.bytes(session.client, gif.url))
                    // Named after what it shows, as far as that makes a file name.
                    let named = String(gif.title.filter { $0.isLetter || $0.isNumber || " _-".contains($0) }).trimmed
                    // Handed over as a file, to be sent like one: with words, or taken back.
                    let file = Attachment(filename: (named.isEmpty ? "giphy" : named) + ".gif", mime: "image/gif", bytes: bytes,
                                          width: gif.width, height: gif.height, duration: nil, caption: nil, thumbnail: nil, voice: nil)
                    pick(Picked(attachment: file, preview: UIImage(data: bytes)))
                } catch {
                    problem = said(error)
                }
                sending = nil
            }
        } label: {
            GifPreview(session: session, gif: gif)
                .aspectRatio(shape(gif), contentMode: .fit)
                .frame(maxWidth: .infinity)
                .background(inChat ? InChat.surfaceVariant : Theme.surfaceVariant)
                .clipShape(RoundedRectangle(cornerRadius: Radius.s))
                .overlay { if sending == gif.id { ProgressView() } }
        }
        .buttonStyle(.pressed)
        .disabled(sending != nil)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(gif.title.isEmpty ? t("GIF") : gif.title)
        .accessibilityHint(t("Send GIF"))
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("gif")
    }
}

/// One of the GIFs to choose from, small and moving.
private struct GifPreview: View {
    let session: Session
    let gif: Gif
    @State private var picture: UIImage?

    var body: some View {
        ZStack {
            Color.clear
            if let picture { MovingPicture(image: picture) }
        }
        .task(id: gif.previewUrl) {
            guard let bytes = try? await GifSearch.bytes(session.client, gif.previewUrl) else { return }
            picture = await Task.detached { movingImage(bytes, side: 240) }.value
        }
    }
}
