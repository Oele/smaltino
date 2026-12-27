import AVFoundation
import CoreTransferable
import ImageIO
import Photos
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// The longer side, in pixels, of a picture's small version, which shows before the whole is
/// fetched; as on Android.
private let thumbnailSide = 800
/// A picture up to this many bytes and no larger than `thumbnailSide` needs no small version.
private let smallEnough = 300_000
/// The longer side, in pixels, of a photo as it is sent.
private let sentSide = 2048

/// A file chosen to go with the next message: what goes, and what the box shows of it.
struct Picked: Identifiable {
    /// (Given again when it is read back after a new start of the app: LaidReady.swift.)
    var id = UUID()
    let attachment: Attachment
    let preview: UIImage?
    /// For a voice message recorded here, its sound as iOS recorded it, to be listened to
    /// before it goes (Recording.swift). It stays on the device.
    var recorded: Data?
}

/// Reads a chosen file to send: its name, its kind and its bytes. A photo goes at most
/// `sentSide` pixels on its longer side, as JPEG, upright, and without the notes the camera
/// wrote into it (where it was taken among them), as on Android with pictures going smaller;
/// a PNG is only brought down where it is larger than that; a GIF, or anything that moves,
/// goes as it is. With that switched off a picture goes as it is, but for a HEIC photo,
/// which goes as JPEG at its full size, and a JPEG to be turned, which goes upright. Either
/// way a picture, a sound or a video goes without its private metadata (`withoutNotes`, which
/// refuses some damaged pictures). A picture has its size and, when it is large, a small
/// version; a video its shape, its length and its first picture.
func attachment(named name: String, data: Data, type: UTType?) async throws -> Picked {
    var name = name
    var bytes = data
    var mime = type?.preferredMIMEType ?? "application/octet-stream"
    var width: UInt32?
    var height: UInt32?
    var duration: UInt64?
    var thumbnail: Thumbnail?
    var preview: UIImage?

    if Svg.isSvg(mime) {
        // An SVG drawing goes as it is, with the size it says it has, and a PNG of it as its
        // small version: servers make none of SVG, and other apps show that (Svg.swift). Where
        // it cannot be drawn, it goes without, as it went before. The box shows that PNG.
        if let size = Svg.size(bytes) {
            width = size.width
            height = size.height
        }
        if let small = await Svg.png(bytes, side: Svg.smallSide) {
            thumbnail = Thumbnail(mime: "image/png", bytes: small.bytes, width: UInt32(small.width), height: UInt32(small.height))
            preview = UIImage(data: small.bytes)
        }
    } else if mime.hasPrefix("image/"), let source = CGImageSourceCreateWithData(bytes as CFData, nil) {
        let moving = CGImageSourceGetCount(source) > 1
        let photo = ["image/jpeg", "image/heic", "image/heif", "image/webp"].contains(mime) && !moving
        let png = mime == "image/png" && !moving
        let (w, h) = pixels(source)
        // (Unless that was switched off in the settings: then a picture goes as it is.)
        if Look.shared.smaller, photo || (png && max(w, h) > sentSide), let made = resized(bytes, side: sentSide, png: png, quality: 0.88) {
            bytes = made.data
            if !png {
                mime = "image/jpeg"
                name = endingAs(mime, name)
            }
            width = UInt32(made.width)
            height = UInt32(made.height)
        } else if ["image/heic", "image/heif"].contains(mime), !moving,
                  let made = resized(bytes, side: max(w, h), png: false, quality: 0.92) {
            // Switched off, a HEIC or HEIF photo still goes as JPEG, which every browser can
            // show (Chrome and Firefox cannot show HEIC): at its full size, upright, without
            // the camera's notes; as on Android.
            bytes = made.data
            mime = "image/jpeg"
            name = (name as NSString).deletingPathExtension + ".jpg"
            width = UInt32(made.width)
            height = UInt32(made.height)
        } else if mime == "image/jpeg", orientation(source) != 1,
                  let made = resized(bytes, side: max(w, h), png: false, quality: 0.92) {
            // So does a JPEG whose orientation note says it is to be turned: it goes upright,
            // as on Android and the web (the note is all that would be left of its notes
            // otherwise).
            bytes = made.data
            width = UInt32(made.width)
            height = UInt32(made.height)
        } else {
            width = UInt32(w)
            height = UInt32(h)
        }
        if max(width ?? 0, height ?? 0) > UInt32(thumbnailSide) || bytes.count > smallEnough,
           let small = resized(bytes, side: thumbnailSide, png: false, quality: 0.82) {
            thumbnail = Thumbnail(mime: "image/jpeg", bytes: small.data, width: UInt32(small.width), height: UInt32(small.height))
        }
        preview = UIImage(data: thumbnail?.bytes ?? bytes)
    } else if mime.hasPrefix("video/") {
        // Its shape, its length and its first picture go with it: the other side shows them
        // before it plays the video, and fetches nothing of it until then.
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString)-\(name)")
        if (try? bytes.write(to: file)) != nil {
            defer { try? FileManager.default.removeItem(at: file) }
            var asset = AVURLAsset(url: file)
            // Larger than 720p, where pictures go smaller, it goes as 720p (as on Android).
            var smaller: URL?
            defer { if let smaller { try? FileManager.default.removeItem(at: smaller) } }
            if Look.shared.smaller, let made = await smallerVideo(asset), let read = try? Data(contentsOf: made) {
                smaller = made
                bytes = read
                mime = "video/mp4"
                if !name.lowercased().hasSuffix(".mp4") { name = (name as NSString).deletingPathExtension + ".mp4" }
                asset = AVURLAsset(url: made)
            }
            if let track = try? await asset.loadTracks(withMediaType: .video).first,
               let size = try? await track.load(.naturalSize), let turn = try? await track.load(.preferredTransform) {
                let shown = size.applying(turn)
                width = UInt32(abs(shown.width))
                height = UInt32(abs(shown.height))
            }
            if let length = try? await asset.load(.duration), length.isNumeric {
                duration = UInt64(length.seconds * 1000)
            }
            let stills = AVAssetImageGenerator(asset: asset)
            stills.appliesPreferredTrackTransform = true
            stills.maximumSize = CGSize(width: thumbnailSide, height: thumbnailSide)
            if let still = try? await stills.image(at: .zero).image, let jpeg = encoded(still, png: false, quality: 0.82) {
                thumbnail = Thumbnail(mime: "image/jpeg", bytes: jpeg, width: UInt32(still.width), height: UInt32(still.height))
                preview = UIImage(cgImage: still)
            }
        }
    }
    let made = Attachment(filename: name, mime: mime, bytes: bytes, width: width, height: height,
                          duration: duration, caption: nil, thumbnail: thumbnail, voice: nil)
    return Picked(attachment: try await withoutNotes(made), preview: preview)
}

/// What goes of `file`: whatever goes as it is, or was made here, goes without what it says of
/// where, when and by whom it was made: a picture's EXIF, XMP and comments, which the core takes
/// out of the kinds that every app can show; a sound's tags, a video's place and dates and its
/// timed metadata (where it was, moment by moment), and what a HEIC photo says (MediaMetadata).
/// Without anything of the picture or the sound being coded again, but for a picture whose file
/// is damaged. One so damaged that those cannot be taken out is not to be sent, and is thrown as
/// `ClientError.PictureRefused`, in words for the user. (Off the main thread, as it is async.)
func withoutNotes(_ file: Attachment) async throws -> Attachment {
    var file = file
    if file.mime.hasPrefix("image/") {
        switch try pictureForMessage(file: file.bytes, name: file.filename) {
        case .other: break
        case .asItWas(let bytes):
            file.bytes = bytes
            return file
        case .anew(let bytes, let mime, let width, let height):
            if mime != file.mime { file.filename = endingAs(mime, file.filename) }
            file.mime = mime
            file.bytes = bytes
            file.width = width
            file.height = height
            return file
        }
    }
    if ["image/", "audio/", "video/"].contains(where: { file.mime.hasPrefix($0) }) {
        file.bytes = MediaMetadata.withoutMetadata(file.bytes)
    }
    return file
}

/// A file chosen to send that could not be read.
struct NotRead: Error {}

/// What is said of a file that could not be read, `words`; or why a picture is not to be sent.
func notRead(_ error: Error, _ words: String) -> String {
    if case ClientError.PictureRefused(let why) = error { why } else { words }
}

/// A file's name with the ending that says what kind of picture was made of it: a JPEG, or a PNG.
private func endingAs(_ mime: String, _ name: String) -> String {
    let endings = mime == "image/png" ? ["png"] : ["jpg", "jpeg"]
    let name = name as NSString
    return endings.contains(name.pathExtension.lowercased()) ? name as String : name.deletingPathExtension + "." + endings[0]
}

/// The shorter side, in pixels, of a video as it is sent when videos go smaller: 720p.
private let sentVideoSide: CGFloat = 720

/// How a video's picture may be coded that many browsers and devices cannot play: HEVC and
/// Dolby Vision, as on Android.
private let playedByFew: Set<CMFormatDescription.MediaSubType> = [
    .hevc, .hevcWithAlpha, .init(rawValue: kCMVideoCodecType_DolbyVisionHEVC),
    .init(rawValue: 0x6865_7631), // hev1
]

/// A video larger than 720p brought down to it (at most 1280 by 720), as H.264 with AAC
/// sound in an MP4 file, by iOS's own encoders: the file, among the passing ones. One that is
/// no larger is made H.264 at its own size where it is in HEVC, which many browsers cannot
/// play. (HDR gets plain colours with this preset.) Nothing for any other video, or where that
/// could not be made: it then goes as it is.
private func smallerVideo(_ asset: AVURLAsset) async -> URL? {
    guard let track = try? await asset.loadTracks(withMediaType: .video).first,
          let size = try? await track.load(.naturalSize),
          let coded = try? await track.load(.formatDescriptions).map({ $0.mediaSubType }),
          min(abs(size.width), abs(size.height)) > sentVideoSide || coded.contains(where: playedByFew.contains),
          let export = AVAssetExportSession(asset: asset, presetName: AVAssetExportPreset1280x720) else { return nil }
    let made = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).mp4")
    export.outputURL = made
    export.outputFileType = .mp4
    export.shouldOptimizeForNetworkUse = true
    await export.export()
    guard export.status == .completed else {
        NSLog("smaltino: a video was not made smaller: \(export.error?.localizedDescription ?? "no reason given")")
        try? FileManager.default.removeItem(at: made)
        return nil
    }
    return made
}

/// A picture's size in pixels, as it is to be seen: turned where its orientation says so.
private func pixels(_ source: CGImageSource) -> (Int, Int) {
    let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] ?? [:]
    let w = properties[kCGImagePropertyPixelWidth] as? Int ?? 0
    let h = properties[kCGImagePropertyPixelHeight] as? Int ?? 0
    return orientation(source) >= 5 ? (h, w) : (w, h)
}

/// How a picture's orientation note says it is to be turned (1 to 8), or 1 for not at all.
private func orientation(_ source: CGImageSource) -> UInt32 {
    let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] ?? [:]
    return properties[kCGImagePropertyOrientation] as? UInt32 ?? 1
}

/// A picture brought down to at most `side` pixels on its longer side (never up), upright,
/// saved again without its notes: as JPEG, or as PNG to keep its clear parts.
private func resized(_ data: Data, side: Int, png: Bool, quality: Double) -> (data: Data, width: Int, height: Int)? {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
    let (w, h) = pixels(source)
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: min(side, max(w, h, 1)),
    ]
    guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary),
          let made = encoded(image, png: png, quality: quality) else { return nil }
    return (made, image.width, image.height)
}

private func encoded(_ image: CGImage, png: Bool, quality: Double) -> Data? {
    let out = NSMutableData()
    guard let destination = CGImageDestinationCreateWithData(out, (png ? UTType.png : UTType.jpeg).identifier as CFString, 1, nil)
    else { return nil }
    CGImageDestinationAddImage(destination, image, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
    // (Without what ImageIO writes of its own into it besides the picture and its colours.)
    guard CGImageDestinationFinalize(destination),
          case .asItWas(let bytes)? = try? pictureForMessage(file: out as Data, name: nil) else { return nil }
    return bytes
}

/// A video from the photo library, as a file of its own.
struct Movie: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(contentType: .movie) { movie in
            SentTransferredFile(movie.url)
        } importing: { received in
            let copy = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString)-\(received.file.lastPathComponent)")
            try FileManager.default.copyItem(at: received.file, to: copy)
            return Movie(url: copy)
        }
    }
}

private let stampFormat: DateFormatter = {
    let format = DateFormatter()
    format.locale = Locale(identifier: "en_US_POSIX")
    format.dateFormat = "yyyyMMdd_HHmmss"
    return format
}()

/// Reads what was chosen from the photo library: a picture or a video, named after when it
/// was chosen (the library gives no name). Throws `NotRead`, or as `withoutNotes`.
func readPicked(_ item: PhotosPickerItem) async throws -> Picked {
    let type = item.supportedContentTypes.first { $0.conforms(to: .movie) || $0.conforms(to: .image) }
        ?? item.supportedContentTypes.first
    let stamp = stampFormat.string(from: .now)
    if type?.conforms(to: .movie) == true {
        guard let movie = try? await item.loadTransferable(type: Movie.self) else { throw NotRead() }
        defer { try? FileManager.default.removeItem(at: movie.url) }
        guard let data = try? Data(contentsOf: movie.url) else { throw NotRead() }
        let ext = movie.url.pathExtension.isEmpty ? (type?.preferredFilenameExtension ?? "mov") : movie.url.pathExtension
        return try await attachment(named: "VID_\(stamp).\(ext)", data: data, type: UTType(filenameExtension: ext) ?? type)
    }
    guard let data = try? await item.loadTransferable(type: Data.self) else { throw NotRead() }
    return try await attachment(named: "IMG_\(stamp).\(type?.preferredFilenameExtension ?? "jpg")", data: data, type: type)
}

/// Reads a picture chosen from the library for a pack, for the core, which takes out its private
/// metadata, makes a large one smaller and refuses what not every app can show: as it is. Only a
/// photo larger than one goes in a message, and one of the camera's own kinds that the core
/// cannot read (HEIC, raw), is made a JPEG of that size first. As on Android and the web.
func readForPack(_ item: PhotosPickerItem) async -> EmojiFile? {
    guard let data = try? await item.loadTransferable(type: Data.self) else { return nil }
    let source = CGImageSourceCreateWithData(data as CFData, nil)
    let kind = source.flatMap(CGImageSourceGetType).flatMap { UTType($0 as String) }
    var photo: Data?
    if let source, let kind {
        let (w, h) = pixels(source)
        if [.heic, .heif].contains(kind) || kind.conforms(to: .rawImage) || (kind == .jpeg && max(w, h) > sentSide) {
            photo = resized(data, side: sentSide, png: false, quality: 0.88)?.data
        }
    }
    return EmojiFile(name: pictureName(kind?.preferredFilenameExtension ?? "jpg"), bytes: photo ?? data)
}

/// Reads a photo or a video chosen in the panel behind the plus (AttachPanel.swift), as one
/// chosen in iOS's picker is read: as it looks now (edited, where it was), named after when it
/// was chosen; fetched from iCloud where it is only there.
func readPicked(_ asset: PHAsset) async throws -> Picked {
    let stamp = stampFormat.string(from: .now)
    if asset.mediaType == .video {
        let resources = PHAssetResource.assetResources(for: asset)
        guard let resource = resources.first(where: { $0.type == .fullSizeVideo }) ?? resources.first(where: { $0.type == .video })
        else { throw NotRead() }
        let ext = (resource.originalFilename as NSString).pathExtension.isEmpty ? "mov" : (resource.originalFilename as NSString).pathExtension
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).\(ext)")
        defer { try? FileManager.default.removeItem(at: file) }
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = true
        let written: Bool = await withCheckedContinuation { done in
            PHAssetResourceManager.default().writeData(for: resource, toFile: file, options: options) { error in
                done.resume(returning: error == nil)
            }
        }
        guard written, let data = try? Data(contentsOf: file) else { throw NotRead() }
        return try await attachment(named: "VID_\(stamp).\(ext)", data: data, type: UTType(filenameExtension: ext) ?? .movie)
    }
    let options = PHImageRequestOptions()
    options.version = .current
    options.deliveryMode = .highQualityFormat
    options.isNetworkAccessAllowed = true
    let (data, kind): (Data?, String?) = await withCheckedContinuation { done in
        PHImageManager.default().requestImageDataAndOrientation(for: asset, options: options) { data, kind, _, _ in
            done.resume(returning: (data, kind))
        }
    }
    guard let data else { throw NotRead() }
    let type = kind.flatMap { UTType($0) } ?? .jpeg
    return try await attachment(named: "IMG_\(stamp).\(type.preferredFilenameExtension ?? "jpg")", data: data, type: type)
}

/// Reads a file chosen among the device's files.
func readPicked(_ url: URL) async throws -> Picked {
    let access = url.startAccessingSecurityScopedResource()
    defer { if access { url.stopAccessingSecurityScopedResource() } }
    guard let data = try? Data(contentsOf: url) else { throw NotRead() }
    return try await attachment(named: url.lastPathComponent, data: data, type: UTType(filenameExtension: url.pathExtension))
}

/// A name for a picture that came without one (pasted in, handed over by the keyboard, or
/// chosen from the library for a pack), after when it came.
func pictureName(_ ext: String) -> String { "IMG_\(stampFormat.string(from: .now)).\(ext)" }

/// Picking the same sticker again gives it another place in the row, removable on its own.
struct PickedSticker: Identifiable {
    let id = UUID()
    let image: PackImage
}

/// Stickers come first in the row. On a tie, number every action in that order so that
/// even a name like "wave (1)" stays distinct. Keep paths out of both the row and its buttons.
private func attachmentLabels(_ stickers: [PickedSticker], _ files: [Picked]) -> [(name: String, remove: String)] {
    func name(_ text: String) -> String? {
        // Reject path separators, controls, line separators and bidi controls. A joiner in
        // an emoji sequence belongs to the name.
        var visible = String.UnicodeScalarView()
        for scalar in text.unicodeScalars {
            switch scalar.value {
            case 0x2F, 0x5C, 0...0x1F, 0x7F...0x9F, 0x061C, 0x200E, 0x200F, 0x2028...0x202E, 0x2066...0x2069:
                return nil
            case 0xAD, 0x200B, 0xFEFF:
                // Invisible breaks and soft hyphens cannot distinguish two buttons.
                continue
            default: visible.append(scalar)
            }
        }
        let trimmed = String(visible).trimmingCharacters(in: .whitespaces)
        return trimmed.isEmpty ? nil : trimmed
    }
    let names = stickers.map { name($0.image.body) ?? name($0.image.name) ?? t("picture") }
        + files.map { name($0.attachment.filename) ?? t("file") }
    let keys = names.map { $0.split(whereSeparator: \.isWhitespace).joined(separator: " ").lowercased() }
    let numbered = Set(keys).count < names.count
    return names.enumerated().map { index, text in
        let spoken = numbered ? "\(text) (\(index + 1))" : text
        return (text, t("Remove {name}", ["name": spoken]))
    }
}

/// The files chosen for the next message, and the stickers, in a row above the box: each can
/// be taken out again.
struct PickedRow: View {
    let picked: [Picked]
    var stickers: [PickedSticker] = []
    var session: Session?
    let remove: (Picked) -> Void
    var removeSticker: (PickedSticker) -> Void = { _ in }

    var body: some View {
        let labels = attachmentLabels(stickers, picked)
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Space.s) {
                ForEach(Array(stickers.enumerated()), id: \.element.id) { index, sticker in
                    HStack(spacing: Space.s) {
                        if let session {
                            PackPicture(session: session, image: sticker.image)
                                .frame(width: 36, height: 36)
                                .accessibilityHidden(true)
                        }
                        Text(labels[index].name).font(.bodySmall).lineLimit(1).frame(maxWidth: 140, alignment: .leading)
                        Button { removeSticker(sticker) } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(InChat.onSurfaceVariant).touchArea()
                        }
                        .accessibilityLabel(labels[index].remove)
                    }
                    .padding(Space.xs)
                    .background(RoundedRectangle(cornerRadius: Radius.s).fill(InChat.surfaceContainerHigh))
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("picked-sticker")
                }
                ForEach(Array(picked.enumerated()), id: \.element.id) { index, one in
                    let label = labels[stickers.count + index]
                    HStack(spacing: Space.s) {
                        if let preview = one.preview {
                            Image(uiImage: preview).resizable().scaledToFill()
                                .frame(width: 36, height: 36)
                                .clipShape(RoundedRectangle(cornerRadius: Radius.xs))
                        } else {
                            Image(systemName: "doc").frame(width: 36, height: 36)
                        }
                        Text(label.name).font(.bodySmall).lineLimit(1).frame(maxWidth: 140, alignment: .leading)
                        Button { remove(one) } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(InChat.onSurfaceVariant).touchArea()
                        }
                        .accessibilityLabel(label.remove)
                    }
                    .padding(Space.xs)
                    .background(RoundedRectangle(cornerRadius: Radius.s).fill(InChat.surfaceContainerHigh))
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("picked")
                }
            }
            .padding(.horizontal, Space.m)
        }
        .padding(.top, Space.s)
    }
}
