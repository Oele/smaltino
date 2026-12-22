import AVFoundation
import SwiftUI

/// One line of a picture's or a video's details: what it is, and its value. `id` names it to
/// the tests ("detail-size").
struct MediaDetail: Identifiable, Equatable {
    let id: String
    let label: String
    let value: String
}

/// The details of a message's picture or video, as Android shows them from the "i" on the
/// bar over one by itself (ui/Attachments.kt, `MediaDetails`) and the web from its viewer's
/// "Details": who sent it and when, its file name, its kind, its size, its width and height
/// (as its sender gave them, else as measured here) and how long it plays; of a video also
/// how its picture and its sound are coded, as AVFoundation reads its file once that is
/// fetched. In Android's words and order.
///
/// They are offered after a long press on the message (MessageActions.swift), on a sheet of
/// their own; a picture's also from "Details" on the bar over it by itself (OwnPicture.swift,
/// `PictureAlone`). A video by itself is Quick Look's here, which has no room for a button
/// of the app's. Each line a row of what it is with its
/// value under it (`Fact`, as the account's About has them), to read and to copy; to
/// VoiceOver one thing, what it is and then its value.
struct MediaDetails: View {
    /// The account it is seen in, which fetches what is to be measured or read.
    let session: Session?
    /// Who sent it, by name.
    let sender: String
    /// When it was sent, in milliseconds since 1970.
    let sent: UInt64
    let media: EventBody

    /// How wide and high it is, as measured here, where its sender did not say.
    @State private var measured: (width: Int, height: Int)?
    /// How long it plays, as its file says, where its sender did not.
    @State private var length: TimeInterval?
    /// How a video's picture and sound are coded, once its file is read.
    @State private var codings: [MediaDetail] = []
    /// Whether a video's file is being fetched and read.
    @State private var reading = false

    var body: some View {
        List {
            Section {
                ForEach(lines) { line in
                    // (To VoiceOver what it is, then its value: "Size, 4 kB".)
                    Fact(line.label, line.value)
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(line.label)
                        .accessibilityValue(line.value)
                        .accessibilityIdentifier("detail-\(line.id)")
                }
                if reading {
                    ListRow(t("Loading…"), trailing: .control(AnyView(ProgressView())), highlight: .card)
                        .accessibilityIdentifier("details-reading")
                }
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(t("Details"))
        .navigationBarTitleDisplayMode(.inline)
        .accessibilityIdentifier("details")
        .task { await measure() }
    }

    /// Its details, line by line, as far as they are known.
    private var lines: [MediaDetail] {
        guard case let .media(_, _, _, filename, _, _, mime, size, width, height, duration, _, _) = media else { return [] }
        var lines = [
            MediaDetail(id: "sent-by", label: t("Sent by"), value: sender),
            MediaDetail(id: "sent", label: t("Sent"), value: date(sent).formatted(
                Date.FormatStyle(date: .abbreviated, time: .shortened).locale(Locale(identifier: Language.current)))),
            MediaDetail(id: "file-name", label: t("File name"), value: filename),
        ]
        if let mime, !mime.isEmpty { lines.append(MediaDetail(id: "type", label: t("Type"), value: mime)) }
        if let size { lines.append(MediaDetail(id: "size", label: t("Size"), value: fileSize(size))) }
        let wide = width.map(Int.init) ?? measured?.width
        let high = height.map(Int.init) ?? measured?.height
        if let wide, let high, wide > 0, high > 0 {
            lines.append(MediaDetail(id: "resolution", label: t("Resolution"), value: "\(wide) × \(high)"))
        }
        if let plays = duration.flatMap({ $0 > 0 ? TimeInterval($0) / 1000 : nil }) ?? length {
            lines.append(MediaDetail(id: "length", label: t("Length"), value: played(plays)))
        }
        return lines + codings
    }

    /// Measures what its sender did not say: a picture's width and height from the picture
    /// itself; a video's from its file, which also says how it is coded.
    private func measure() async {
        guard let session, case let .media(kind, _, _, filename, source, _, mime, _, width, height, _, _, _) = media else { return }
        if kind == .image, width == nil || height == nil {
            if Svg.isSvg(mime) {
                // (A drawing says its size itself, as it is sent: not as large as it is drawn
                // here, Svg.swift.)
                if let bytes = try? await session.client.media(source: source, fresh: false), let said = Svg.size(bytes) {
                    measured = (Int(said.width), Int(said.height))
                }
            } else if let picture = await session.picture(source) {
                measured = (Int(picture.size.width * picture.scale), Int(picture.size.height * picture.scale))
            }
        }
        guard kind == .video else { return }
        reading = true
        defer { reading = false }
        guard let file = await session.file(source, named: filename) else { return }
        let read = await videoTracks(file, mime: mime)
        // (Fetched for this alone: not kept.)
        try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
        if width == nil || height == nil, let size = read.size { measured = size }
        length = read.length
        codings = read.codings
    }
}

/// The usual names of the codings a video's tracks are in, by the four characters that
/// AVFoundation names each by, with the MIME type Android names it by: as Android shows
/// them (ui/Attachments.kt, `CODINGS`), "H.264 (video/avc)".
private let codingNames: [String: (name: String, mime: String)] = [
    "avc1": ("H.264", "video/avc"),
    "avc3": ("H.264", "video/avc"),
    "hvc1": ("H.265", "video/hevc"),
    "hev1": ("H.265", "video/hevc"),
    "vp08": ("VP8", "video/x-vnd.on2.vp8"),
    "vp09": ("VP9", "video/x-vnd.on2.vp9"),
    "av01": ("AV1", "video/av01"),
    "mp4v": ("MPEG-4", "video/mp4v-es"),
    "h263": ("H.263", "video/3gpp"),
    "mp2v": ("MPEG-2", "video/mpeg2"),
    "aac ": ("AAC", "audio/mp4a-latm"),
    "aach": ("AAC", "audio/mp4a-latm"),
    "aacp": ("AAC", "audio/mp4a-latm"),
    "aacl": ("AAC", "audio/mp4a-latm"),
    "aace": ("AAC", "audio/mp4a-latm"),
    "opus": ("Opus", "audio/opus"),
    ".mp3": ("MP3", "audio/mpeg"),
    "samr": ("AMR", "audio/3gpp"),
    "sawb": ("AMR-WB", "audio/amr-wb"),
    "flac": ("FLAC", "audio/flac"),
    "lpcm": ("PCM", "audio/raw"),
    "ac-3": ("AC-3", "audio/ac3"),
    "ec-3": ("E-AC-3", "audio/eac3"),
]

/// A coding by its name, from the four characters AVFoundation gives it: the usual name and
/// Android's MIME type where it is one of those, else the four characters themselves.
private func coding(_ code: FourCharCode) -> String {
    let characters = String([24, 16, 8, 0].map { Character(UnicodeScalar(UInt8((code >> $0) & 0xFF))) })
    guard let known = codingNames[characters] else { return characters.trimmingCharacters(in: .whitespaces) }
    return "\(known.name) (\(known.mime))"
}

/// What a video file holds, track by track, as AVFoundation reads it, in the words Android has
/// for it (ui/Attachments.kt, `tracksOf`): how its picture is coded, and at how many frames a
/// second; how its sound is, in how many channels, at what rate. With them, how wide and
/// high its picture is as it is shown, and how long it plays. Nothing where the file cannot
/// be read. (Its kind as its sender said, for a file whose name does not say it.)
private func videoTracks(_ file: URL, mime: String?) async
    -> (codings: [MediaDetail], size: (width: Int, height: Int)?, length: TimeInterval?) {
    let told: [String: Any]? = file.pathExtension.isEmpty ? mime.map { [AVURLAssetOverrideMIMETypeKey: $0] } : nil
    let asset = AVURLAsset(url: file, options: told)
    guard let tracks = try? await asset.load(.tracks) else { return ([], nil, nil) }
    var codings: [MediaDetail] = []
    var size: (width: Int, height: Int)?
    // (A second track of a kind, a second language's sound, is a line of its own, by a name
    // of its own: "sound-coding-2".)
    var seen: [String: Int] = [:]
    func numbered(_ id: String) -> String {
        seen[id, default: 0] += 1
        return seen[id] == 1 ? id : "\(id)-\(seen[id]!)"
    }
    for track in tracks {
        guard let format = (try? await track.load(.formatDescriptions))?.first else { continue }
        let named = coding(CMFormatDescriptionGetMediaSubType(format))
        switch track.mediaType {
        case .video:
            let rate = Int(((try? await track.load(.nominalFrameRate)) ?? 0).rounded())
            let frames = rate > 0 ? t("{n} frames a second", ["n": rate]) : nil
            codings.append(MediaDetail(id: numbered("video-coding"), label: t("Video coding"),
                                       value: [named, frames].compactMap { $0 }.joined(separator: ", ")))
            if size == nil, let shape = try? await track.load(.naturalSize, .preferredTransform) {
                let shown = shape.0.applying(shape.1)
                size = (Int(abs(shown.width).rounded()), Int(abs(shown.height).rounded()))
            }
        case .audio:
            let basic = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee
            let channels = Int(basic?.mChannelsPerFrame ?? 0)
            let heard: String? = switch channels {
            case 0: nil
            case 1: t("mono")
            case 2: t("stereo")
            default: t("{n} channels", ["n": channels])
            }
            let rate = basic.map(\.mSampleRate).flatMap { $0 > 0 ? String(format: "%.1f kHz", $0 / 1000) : nil }
            codings.append(MediaDetail(id: numbered("sound-coding"), label: t("Sound coding"),
                                       value: [named, heard, rate].compactMap { $0 }.joined(separator: ", ")))
        default:
            continue
        }
    }
    let duration = try? await asset.load(.duration)
    let length = duration.map(CMTimeGetSeconds).flatMap { $0.isFinite && $0 > 0 ? $0 : nil }
    return (codings, size, length)
}
