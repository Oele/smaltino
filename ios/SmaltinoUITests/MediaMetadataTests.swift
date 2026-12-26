import AVFoundation
import CryptoKit
import ImageIO
import XCTest

/// The sample files of tests/fixtures/metadata (made by make.py there): pictures, sounds and
/// videos with metadata in them and nobody named, and expected.json, which says what each is
/// and what it must lose. Read where they are on the Mac, as a simulator can.
enum MediaSamples {
    static let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().appendingPathComponent("tests/fixtures/metadata")

    /// Skips a test where the samples cannot be read: on a real iPhone.
    static func here() throws {
        try XCTSkipUnless(FileManager.default.fileExists(atPath: folder.appendingPathComponent("expected.json").path),
                          "the samples are on the Mac, which only a simulator reads")
    }

    static func data(_ name: String) throws -> Data { try Data(contentsOf: folder.appendingPathComponent(name)) }

    static func expected() throws -> [String: [String: Any]] {
        try JSONSerialization.jsonObject(with: data("expected.json")) as? [String: [String: Any]] ?? [:]
    }

    /// Whether `data` holds `text`, byte for byte (in Latin-1).
    static func holds(_ data: Data, _ text: String) -> Bool {
        data.range(of: Data(text.unicodeScalars.map { UInt8(truncatingIfNeeded: $0.value) })) != nil
    }
}

/// Pictures, sounds and videos go without what they say of where, when and by whom they were
/// made (MediaMetadata; of a JPEG, PNG, GIF or WebP the core), and without anything else of them
/// changing, but for a picture whose file is damaged, which goes in a new one or is not sent; the
/// web app's and Android's tests strip the same samples. No server and no app: ComposerTests
/// sends some through the lab.
final class MediaMetadataTests: XCTestCase {
    /// What goes of a file, as `withoutNotes` in the app has it (Attachments.swift).
    static func clean(_ data: Data, name: String? = nil) throws -> Data {
        switch try pictureForMessage(file: data, name: name) {
        case .other: MediaMetadata.withoutMetadata(data)
        case .asItWas(let bytes): bytes
        case .anew(let bytes, _, _, _): bytes
        }
    }

    /// How a picture's EXIF note says it is to be turned, as iOS reads it; 1 for not at all.
    static func orientation(_ data: Data) -> Int {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] else { return 1 }
        return properties[kCGImagePropertyOrientation] as? Int ?? 1
    }

    func testEverySampleLosesItsMetadataAndKeepsItsPicturesFramesAndSound() async throws {
        try MediaSamples.here()
        let expected = try MediaSamples.expected()
        XCTAssertGreaterThanOrEqual(expected.count, 21, "all the samples: \(expected.keys.sorted())")
        for name in expected.keys.sorted() {
            let about = expected[name]!
            let mime = about["mime"] as! String
            let original = try MediaSamples.data(name)
            if about["refused"] != nil {
                XCTAssertThrowsError(try Self.clean(original, name: name), "\(name) is not sent") { error in
                    guard case ClientError.PictureRefused(let why) = error else { return XCTFail("\(name): \(error)") }
                    XCTAssertTrue(why.hasPrefix(name), why)
                }
                continue
            }
            let stripped = try Self.clean(original, name: name)
            for gone in about["forbidden"] as? [String] ?? [] {
                XCTAssertFalse(MediaSamples.holds(stripped, gone), "\(name) without \"\(gone)\"")
            }
            for kept in about["kept"] as? [String] ?? [] {
                XCTAssertTrue(MediaSamples.holds(stripped, kept), "\(name) still with \"\(kept)\"")
            }
            XCTAssertEqual(try Self.clean(stripped), stripped, "\(name) stripped twice")
            if mime.hasPrefix("image/") {
                XCTAssertEqual(Self.orientation(stripped), about["orientation"] as? Int ?? 1, "\(name)'s orientation")
            }

            if about["damaged"] != nil {
                // (Of one whose file was damaged iOS may have shown nothing, or not all.)
                let drawn = try XCTUnwrap(drawn(stripped), "\(name) read after")
                XCTAssertEqual(drawn.width, about["width"] as? Int, "\(name)'s width")
                XCTAssertEqual(drawn.height, about["height"] as? Int, "\(name)'s height")
                XCTAssertEqual(drawn.frames, about["frames"] as? Int, "\(name)'s frames")
            } else if mime.hasPrefix("image/") {
                let before = drawn(original)
                let after = drawn(stripped)
                // (What iOS cannot read before, it need not read after. A BMP that names its
                // colour profile by a path is one it reads only once that is gone.)
                if before == nil && after == nil { continue }
                let drawn = try XCTUnwrap(after, "\(name) read after")
                XCTAssertEqual(drawn.width, about["width"] as? Int, "\(name)'s width")
                XCTAssertEqual(drawn.height, about["height"] as? Int, "\(name)'s height")
                XCTAssertEqual(drawn.frames, about["frames"] as? Int, "\(name)'s frames")
                guard let before else { continue }
                XCTAssertEqual(drawn.width, before.width, "\(name)'s width as before")
                XCTAssertEqual(drawn.height, before.height, "\(name)'s height as before")
                XCTAssertEqual(drawn.frames, before.frames, "\(name)'s frames as before")
                XCTAssertEqual(drawn.delays, before.delays, "\(name)'s timing as before")
                if let wanted = about["durationMs"] as? Int {
                    XCTAssertEqual(drawn.delays.reduce(0, +) * 1000, Double(wanted), accuracy: 15, "\(name)'s length")
                }
                XCTAssertTrue(drawn.pixels == before.pixels, "\(name)'s pixels as before")
            } else {
                let before = try await played(name, original)
                let after = try await played(name, stripped)
                guard let before else {
                    XCTAssertNil(after, "\(name) played neither before nor after")
                    continue
                }
                let played = try XCTUnwrap(after, "\(name) played after")
                XCTAssertEqual(played.milliseconds, before.milliseconds, accuracy: 1, "\(name)'s length as before")
                // (An MP3's encoder padding counts as sound to some: not compared with what it was made as.)
                if name != "tags.mp3", let wanted = about["durationMs"] as? Int {
                    XCTAssertEqual(played.milliseconds, Double(wanted), accuracy: 60, "\(name)'s length")
                }
                if let width = about["width"] as? Int, let height = about["height"] as? Int {
                    XCTAssertEqual(played.size, CGSize(width: width, height: height), "\(name)'s pictures")
                }
                XCTAssertEqual(played.size, before.size, "\(name)'s pictures as before")
                // The same tracks, and the same samples of the pictures and the sound, at the same
                // times. (An MP3 with an ID3v1 tag at its end is not compared: a decoder may read
                // that tag as a little more sound.)
                if name != "tags.mp3" { XCTAssertEqual(played.samples, before.samples, "\(name)'s samples") }
                // Its timed metadata keeps its groups, at the same times, but the place that
                // AVFoundation read in them before is gone, as is all else they held.
                XCTAssertEqual(played.groups, before.groups, "\(name)'s timed groups as before")
                XCTAssertEqual(played.items, [], "\(name): nothing left in its timed metadata")
                if about["timed"] != nil {
                    XCTAssertTrue(before.items.contains { $0.hasPrefix("+12.3456+065.4321") }, "\(name): the place, read before: \(before.items)")
                }
            }
        }
    }

    /// What ImageIO reads of a picture: its size (turned as its orientation says), frames,
    /// each frame's time, and the first frame's pixels; nothing where it cannot.
    private func drawn(_ data: Data) -> (width: Int, height: Int, frames: Int, delays: [Double], pixels: [UInt8])? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil), CGImageSourceGetCount(source) > 0,
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else { return nil }
        let frames = CGImageSourceGetCount(source)
        let first = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] ?? [:]
        let turned = (5...8).contains(first[kCGImagePropertyOrientation] as? Int ?? 1)
        var delays: [Double] = []
        for index in 0..<frames {
            let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any] ?? [:]
            let gif = properties[kCGImagePropertyGIFDictionary] as? [CFString: Any]
            let png = properties[kCGImagePropertyPNGDictionary] as? [CFString: Any]
            let webp = properties[kCGImagePropertyWebPDictionary] as? [CFString: Any]
            let delay = gif?[kCGImagePropertyGIFUnclampedDelayTime] ?? gif?[kCGImagePropertyGIFDelayTime]
                ?? png?[kCGImagePropertyAPNGUnclampedDelayTime] ?? png?[kCGImagePropertyAPNGDelayTime]
                ?? webp?[kCGImagePropertyWebPUnclampedDelayTime] ?? webp?[kCGImagePropertyWebPDelayTime]
            if let delay = delay as? Double { delays.append(delay) }
        }
        let width = image.width, height = image.height
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
                                          bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        guard drawn else { return nil }
        return (turned ? height : width, turned ? width : height, frames, delays, pixels)
    }

    /// What AVFoundation reads of a sound or a video: its length, its pictures' size, a checksum
    /// of every track's kind and of the samples of its pictures and its sound, with their times,
    /// and of its timed metadata how many groups there are and what their items say; nothing
    /// where it cannot (Ogg, WebM).
    private func played(_ name: String, _ data: Data) async throws
        -> (milliseconds: Double, size: CGSize?, samples: String, groups: Int, items: [String])? {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString)-\(name)")
        try data.write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        let asset = AVURLAsset(url: file)
        guard (try? await asset.load(.isReadable)) == true else { return nil }
        let duration = try await asset.load(.duration)
        let tracks = try await asset.load(.tracks)
        var size: CGSize?
        var hash = SHA256()
        var groups = 0
        var items: [String] = []
        for track in tracks {
            hash.update(data: Data(track.mediaType.rawValue.utf8))
            if track.mediaType == .video { size = try await track.load(.naturalSize) }
            let reader = try AVAssetReader(asset: asset)
            let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
            if track.mediaType == .metadata {
                let timed = AVAssetReaderOutputMetadataAdaptor(assetReaderTrackOutput: output)
                guard reader.canAdd(output) else { continue }
                reader.add(output)
                guard reader.startReading() else { continue }
                while let group = timed.nextTimedMetadataGroup() {
                    groups += 1
                    for item in group.items { items.append(try await item.load(.stringValue) ?? "?") }
                }
                continue
            }
            guard track.mediaType == .audio || track.mediaType == .video else { continue }
            guard reader.canAdd(output) else { continue }
            reader.add(output)
            guard reader.startReading() else { continue }
            while let buffer = output.copyNextSampleBuffer() {
                if let block = CMSampleBufferGetDataBuffer(buffer) {
                    var bytes = [UInt8](repeating: 0, count: CMBlockBufferGetDataLength(block))
                    _ = CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: bytes.count, destination: &bytes)
                    hash.update(data: bytes)
                }
                hash.update(data: Data("\(CMSampleBufferGetPresentationTimeStamp(buffer).seconds)".utf8))
            }
        }
        let samples = hash.finalize().map { String(format: "%02x", $0) }.joined()
        return (duration.seconds * 1000, size, samples, groups, items)
    }
}
