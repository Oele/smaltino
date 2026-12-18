import Foundation

/// What a picture, a sound or a video says about where, when and by whom it was made, taken
/// out of it before it is sent: the camera's notes (EXIF, with the place among them), XMP and
/// IPTC, comments, tags of sounds, and the place and dates of videos, with their tracks of
/// timed metadata (where it was, moment by moment). Losslessly: the parts that hold such notes
/// are dropped, or blanked where the file must keep its length (MP4 and its kin, Matroska),
/// and nothing of the picture or the sound is coded again, so that quality, frames, timing and
/// transparency stay as they were.
///
/// The same as the web app's (web/src/metadata.ts) and Android's (ui/MediaMetadata.kt), line
/// for line where it can be; the sample files in tests/fixtures/metadata are stripped by the
/// tests of all three (MediaMetadataTests). Written from the formats' own specifications.
/// (In a folder of its own, which the UI tests are built with too, to test it directly.)
enum MediaMetadata {
    /// `data` without its private metadata, if it is a kind of file this knows; as it is
    /// otherwise, and where it is not as its kind says it should be.
    ///
    /// A JPEG, PNG or WebP picture whose orientation note says it is to be turned keeps that
    /// note alone, so that it is still shown upright; the app puts such a photo upright before
    /// this, where it can.
    static func withoutMetadata(_ data: Data) -> Data {
        var b = [UInt8](data)
        // (Something read beyond the end throws: not what its first bytes said it was.)
        guard let made = try? stripped(&b) else { return data }
        return Data(made)
    }

    /// The orientation a JPEG, PNG or WebP picture's EXIF note gives (1 to 8), or 1 for none.
    static func orientationOf(_ data: Data) -> Int {
        let b = [UInt8](data)
        let exif: [UInt8]?
        if isJpeg(b) { exif = try? jpegExif(b) }
        else if isPng(b) { exif = try? pngExif(b) }
        else if isRiff(b, "WEBP") { exif = try? webpExif(b) }
        else { exif = nil }
        guard let exif else { return 1 }
        return (try? tiffOrientation(tiffOf(exif))) ?? 1
    }

    private struct Beyond: Error {}

    private static func stripped(_ b: inout [UInt8]) throws -> [UInt8]? {
        if isJpeg(b) { return try jpeg(b) }
        if isPng(b) { return try png(b) }
        if ascii(b, 0, 6) == "GIF87a" || ascii(b, 0, 6) == "GIF89a" { return try gif(b) }
        if isRiff(b, "WEBP") { return try webp(b) }
        if isRiff(b, "WAVE") { return try wave(b) }
        if ascii(b, 0, 4) == "OggS" { return try ogg(b) }
        if ascii(b, 0, 4) == "fLaC" { return try flac(b) }
        if ascii(b, 0, 3) == "ID3" { return try id3(b) }
        if b.count > 4 && b[0] == 0x1a && b[1] == 0x45 && b[2] == 0xdf && b[3] == 0xa3 { return try matroska(&b) }
        if isBmff(b) { return try bmff(&b) }
        if isBmp(b) { return try bmp(&b) }
        if isMpegAudio(b) { return withoutTail(b) }
        return nil
    }

    // MARK: Reading and writing

    /// The byte at `at`, from 0 to 255; throws beyond the end.
    private static func u8(_ b: [UInt8], _ at: Int) throws -> Int {
        guard at >= 0 && at < b.count else { throw Beyond() }
        return Int(b[at])
    }

    /// The byte at `at`, or -1 beyond the end.
    private static func peek(_ b: [UInt8], _ at: Int) -> Int { at >= 0 && at < b.count ? Int(b[at]) : -1 }

    private static func ascii(_ b: [UInt8], _ at: Int, _ length: Int) -> String {
        guard at >= 0, at < b.count else { return "" }
        return String(b[at..<min(b.count, at + length)].map { Character(Unicode.Scalar($0)) })
    }

    private static func u16be(_ b: [UInt8], _ at: Int) throws -> Int { try u8(b, at) << 8 | u8(b, at + 1) }
    private static func u32be(_ b: [UInt8], _ at: Int) throws -> Int {
        try u8(b, at) << 24 | u8(b, at + 1) << 16 | u8(b, at + 2) << 8 | u8(b, at + 3)
    }
    private static func u16le(_ b: [UInt8], _ at: Int) throws -> Int { try u8(b, at) | u8(b, at + 1) << 8 }
    private static func u32le(_ b: [UInt8], _ at: Int) throws -> Int {
        try u8(b, at) | u8(b, at + 1) << 8 | u8(b, at + 2) << 16 | u8(b, at + 3) << 24
    }

    /// A big-endian number of `size` bytes (0 to 8).
    private static func uintbe(_ b: [UInt8], _ at: Int, _ size: Int) throws -> Int {
        var n: UInt64 = 0
        for i in 0..<size { n = n << 8 | UInt64(try u8(b, at + i)) }
        guard n <= UInt64(Int.max) else { throw Beyond() }
        return Int(n)
    }

    private static func putU32le(_ b: inout [UInt8], _ at: Int, _ n: Int) {
        for i in 0..<4 { b[at + i] = UInt8(truncatingIfNeeded: n >> (8 * i)) }
    }

    private static func putU32be(_ b: inout [UInt8], _ at: Int, _ n: Int) {
        for i in 0..<4 { b[at + i] = UInt8(truncatingIfNeeded: n >> (24 - 8 * i)) }
    }

    private static func fill(_ b: inout [UInt8], _ from: Int, _ to: Int, _ value: UInt8 = 0) {
        let start = max(0, min(b.count, from)), end = max(0, min(b.count, to))
        if start < end { for i in start..<end { b[i] = value } }
    }

    private static func latin1(_ s: String) -> [UInt8] { s.unicodeScalars.map { UInt8(truncatingIfNeeded: $0.value) } }

    /// `b` from `from` to `to`, made to fit within it; throws where it starts beyond it.
    private static func part(_ b: [UInt8], _ from: Int, _ to: Int) throws -> [UInt8] {
        let end = min(to, b.count)
        guard from >= 0, from <= end else { throw Beyond() }
        return Array(b[from..<end])
    }

    // MARK: EXIF orientation

    /// The orientation in a TIFF structure's first directory (as EXIF is), or 1.
    private static func tiffOrientation(_ tiff: [UInt8]) throws -> Int {
        let little = ascii(tiff, 0, 2) == "II"
        if !little && ascii(tiff, 0, 2) != "MM" { return 1 }
        func u16(_ at: Int) throws -> Int { try little ? u16le(tiff, at) : u16be(tiff, at) }
        func u32(_ at: Int) throws -> Int { try little ? u32le(tiff, at) : u32be(tiff, at) }
        if try u16(2) != 42 { return 1 }
        let directory = try u32(4)
        let entries = try u16(directory)
        for i in 0..<entries {
            let entry = directory + 2 + i * 12
            if try u16(entry) == 0x0112, try u16(entry + 2) == 3 {
                let value = try u16(entry + 8)
                return (1...8).contains(value) ? value : 1
            }
        }
        return 1
    }

    /// A TIFF structure that says only the orientation, as EXIF: all that is kept of a turned picture's notes.
    private static func orientationTiff(_ orientation: Int) -> [UInt8] {
        [0x4d, 0x4d, 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, UInt8(orientation), 0, 0, 0, 0, 0, 0]
    }

    /// The TIFF in an EXIF block that may start with "Exif\0\0".
    private static func tiffOf(_ exif: [UInt8]) -> [UInt8] {
        ascii(exif, 0, 4) == "Exif" && peek(exif, 4) == 0 ? Array(exif.dropFirst(6)) : exif
    }

    // MARK: JPEG

    private static func isJpeg(_ b: [UInt8]) -> Bool { b.count > 3 && b[0] == 0xff && b[1] == 0xd8 && b[2] == 0xff }

    private static func jpegExif(_ b: [UInt8]) throws -> [UInt8]? {
        var i = 2
        while i + 3 < b.count {
            if try u8(b, i) != 0xff { return nil }
            while peek(b, i + 1) == 0xff { i += 1 }
            let marker = try u8(b, i + 1)
            if marker == 0xd9 || marker == 0xda { return nil }
            if (0xd0...0xd7).contains(marker) || marker == 0x01 {
                i += 2
                continue
            }
            let end = i + 2 + (try u16be(b, i + 2))
            if marker == 0xe1 && ascii(b, i + 4, 4) == "Exif" { return try part(b, i + 10, end) }
            i = end
        }
        return nil
    }

    /// A JPEG without its APP segments other than JFIF, the colour profile and Adobe's (which
    /// says how its colours are coded), without comments, and without what follows its end
    /// (the other pictures of an MPF file: depth, a gain map, a camera maker's own data).
    private static func jpeg(_ b: [UInt8]) throws -> [UInt8]? {
        var out: [UInt8] = []
        out.reserveCapacity(b.count)
        out += b[0..<2]
        var i = 2
        while true {
            if i >= b.count { break }
            if try u8(b, i) != 0xff { return nil }
            while peek(b, i + 1) == 0xff { i += 1 }
            let marker = try u8(b, i + 1)
            if marker == 0xd9 {
                out += try part(b, i, i + 2)
                break
            }
            if (0xd0...0xd7).contains(marker) || marker == 0x01 {
                out += try part(b, i, i + 2)
                i += 2
                continue
            }
            let end = i + 2 + (try u16be(b, i + 2))
            if end > b.count { return nil }
            let payload = i + 4
            if marker == 0xe1 {
                // EXIF (with the place, the camera, the times, a small copy), XMP: all of it,
                // but a turned picture's orientation.
                if ascii(b, payload, 4) == "Exif" {
                    let orientation = try tiffOrientation(part(b, payload + 6, end))
                    if orientation != 1 {
                        let tiff = orientationTiff(orientation)
                        out += [0xff, 0xe1, 0, UInt8(2 + 6 + tiff.count)] + latin1("Exif\0\0") + tiff
                    }
                }
            } else if (marker == 0xe0 && ascii(b, payload, 5) == "JFIF\0")
                || (marker == 0xe2 && ascii(b, payload, 12) == "ICC_PROFILE\0")
                || (marker == 0xee && ascii(b, payload, 5) == "Adobe")
                || ((marker < 0xe0 || marker > 0xef) && marker != 0xfe) {
                out += try part(b, i, end)
            }
            i = end
            if marker == 0xda {
                // The coded picture, to the next marker: 0xff 0x00 is a 0xff of the picture,
                // and the restart markers are part of it.
                let from = i
                while i < b.count {
                    if b[i] != 0xff {
                        i += 1
                        continue
                    }
                    var next = i + 1
                    while peek(b, next) == 0xff { next += 1 }
                    if next >= b.count {
                        i = b.count
                        break
                    }
                    let after = b[next]
                    if after == 0 || (0xd0...0xd7).contains(after) {
                        i = next + 1
                        continue
                    }
                    break
                }
                out += try part(b, from, i)
            }
        }
        return out
    }

    // MARK: PNG

    private static func isPng(_ b: [UInt8]) -> Bool {
        b.count > 8 && b[0] == 0x89 && ascii(b, 1, 3) == "PNG" && b[4] == 0x0d && b[5] == 0x0a && b[6] == 0x1a && b[7] == 0x0a
    }

    /// The chunks a PNG keeps besides its critical ones: how it is drawn, its colours, its frames.
    private static let pngKept: Set<String> = [
        "tRNS", "gAMA", "cHRM", "sRGB", "iCCP", "cICP", "mDCv", "cLLi", "sBIT", "bKGD", "hIST", "sPLT", "pHYs", "acTL", "fcTL", "fdAT",
    ]

    private static func pngExif(_ b: [UInt8]) throws -> [UInt8]? {
        var i = 8
        while i + 12 <= b.count {
            let length = try u32be(b, i)
            if ascii(b, i + 4, 4) == "eXIf" { return try part(b, i + 8, i + 8 + length) }
            i += 12 + length
        }
        return nil
    }

    /// A PNG without its words (tEXt, zTXt, iTXt), EXIF, time and other notes.
    private static func png(_ b: [UInt8]) throws -> [UInt8]? {
        var out = Array(b[0..<8])
        var i = 8
        while i + 12 <= b.count {
            let length = try u32be(b, i)
            let kind = ascii(b, i + 4, 4)
            let end = i + 12 + length
            if end > b.count { return nil }
            let critical = b[i + 4] & 0x20 == 0
            if critical || pngKept.contains(kind) {
                out += b[i..<end]
            } else if kind == "eXIf" {
                let orientation = try tiffOrientation(tiffOf(part(b, i + 8, i + 8 + length)))
                if orientation != 1 { out += pngChunk("eXIf", orientationTiff(orientation)) }
            }
            i = end
            if kind == "IEND" { break }
        }
        return out
    }

    private static func pngChunk(_ kind: String, _ data: [UInt8]) -> [UInt8] {
        var chunk = [UInt8](repeating: 0, count: 12 + data.count)
        putU32be(&chunk, 0, data.count)
        chunk.replaceSubrange(4..<8, with: latin1(kind))
        chunk.replaceSubrange(8..<(8 + data.count), with: data)
        putU32be(&chunk, 8 + data.count, Int(crc32(chunk[4..<(8 + data.count)])))
        return chunk
    }

    private static let crcTable: [UInt32] = (0..<256).map { n -> UInt32 in
        var c = UInt32(n)
        for _ in 0..<8 { c = c & 1 != 0 ? 0xedb88320 ^ (c >> 1) : c >> 1 }
        return c
    }

    /// The CRC of PNG (and zlib).
    private static func crc32(_ data: ArraySlice<UInt8>) -> UInt32 {
        var crc: UInt32 = 0xffffffff
        for value in data { crc = crcTable[Int((crc ^ UInt32(value)) & 0xff)] ^ (crc >> 8) }
        return crc ^ 0xffffffff
    }

    // MARK: GIF

    /// After `at`, the end of a run of sub-blocks (past its empty one).
    private static func subBlocksEnd(_ b: [UInt8], _ at: Int) throws -> Int {
        var i = at
        while true {
            let size = try u8(b, i)
            i += 1 + size
            if size == 0 { return i }
        }
    }

    /// A GIF without its comments and its application blocks (XMP, a program's own), but the
    /// one that says how often it plays (NETSCAPE2.0, or ANIMEXTS1.0, which says the same);
    /// every frame, with its timing, as it was.
    private static func gif(_ b: [UInt8]) throws -> [UInt8]? {
        let packed = try u8(b, 10)
        var i = 13 + (packed & 0x80 != 0 ? 3 << ((packed & 7) + 1) : 0)
        var out = try part(b, 0, i)
        while true {
            // (Some programs leave out the trailer at the end.)
            let kind = i < b.count ? Int(b[i]) : 0x3b
            if kind == 0x3b {
                out.append(0x3b)
                break
            }
            if kind == 0x2c {
                let local = try u8(b, i + 9)
                let data = i + 10 + (local & 0x80 != 0 ? 3 << ((local & 7) + 1) : 0)
                let end = try subBlocksEnd(b, data + 1)
                out += try part(b, i, end)
                i = end
            } else if kind == 0x21 {
                let label = try u8(b, i + 1)
                let end = try subBlocksEnd(b, i + 2)
                let loop = try label == 0xff && u8(b, i + 2) == 11 && ["NETSCAPE2.0", "ANIMEXTS1.0"].contains(ascii(b, i + 3, 11))
                // A frame's timing and what is drawn: kept; comments and other applications' blocks not.
                if label == 0xf9 || label == 0x01 || loop { out += try part(b, i, end) }
                i = end
            } else {
                return nil
            }
        }
        return out
    }

    // MARK: RIFF: WebP and WAVE

    private static func isRiff(_ b: [UInt8], _ form: String) -> Bool {
        b.count >= 12 && ascii(b, 0, 4) == "RIFF" && ascii(b, 8, 4) == form
    }

    private struct Chunk {
        let kind: String
        let start: Int
        let size: Int
        let end: Int
    }

    /// The chunks of a RIFF file: their kind, where they start and end (padding included).
    private static func riffChunks(_ b: [UInt8]) throws -> [Chunk] {
        // (A file written as it was recorded may say 0, or more than there is.)
        let said = 8 + (try u32le(b, 4))
        let last = said < 12 ? b.count : min(b.count, said)
        var chunks: [Chunk] = []
        var i = 12
        while i + 8 <= last {
            let size = try u32le(b, i + 4)
            let end = min(last, i + 8 + size + (size & 1))
            chunks.append(Chunk(kind: ascii(b, i, 4), start: i, size: size, end: end))
            i = end
        }
        return chunks
    }

    private static func riff(_ form: String, _ chunks: [[UInt8]]) -> [UInt8] {
        let length = chunks.reduce(12) { $0 + $1.count }
        var out = latin1("RIFF") + [0, 0, 0, 0] + latin1(form)
        putU32le(&out, 4, length - 8)
        for chunk in chunks { out += chunk }
        return out
    }

    private static func riffChunk(_ kind: String, _ data: [UInt8]) -> [UInt8] {
        var chunk = latin1(kind) + [0, 0, 0, 0] + data
        putU32le(&chunk, 4, data.count)
        if data.count & 1 == 1 { chunk.append(0) }
        return chunk
    }

    private static func webpExif(_ b: [UInt8]) throws -> [UInt8]? {
        guard let chunk = try riffChunks(b).first(where: { $0.kind == "EXIF" }) else { return nil }
        return tiffOf(try part(b, chunk.start + 8, chunk.start + 8 + chunk.size))
    }

    /// A WebP picture without its EXIF and XMP; its frames (ANIM, ANMF), transparency and colour profile kept.
    private static func webp(_ b: [UInt8]) throws -> [UInt8]? {
        var kept: [[UInt8]] = []
        var header: Int?
        var orientation = 1
        for chunk in try riffChunks(b) {
            switch chunk.kind {
            case "VP8X":
                header = kept.count
                kept.append(try part(b, chunk.start, chunk.end))
            case "VP8 ", "VP8L", "ICCP", "ANIM", "ANMF", "ALPH":
                kept.append(try part(b, chunk.start, chunk.end))
            case "EXIF":
                orientation = try tiffOrientation(tiffOf(part(b, chunk.start + 8, chunk.start + 8 + chunk.size)))
            default:
                break
            }
        }
        // Without a picture found, it is not what this knows: as it is.
        if !kept.contains(where: { ["VP8 ", "VP8L", "ANMF"].contains(ascii($0, 0, 4)) }) { return nil }
        if orientation != 1 { kept.append(riffChunk("EXIF", orientationTiff(orientation))) }
        if let header, kept[header].count > 8 {
            // Its flags: no XMP, and EXIF only for the orientation kept.
            kept[header][8] = (kept[header][8] & ~0x0c) | (orientation != 1 ? 0x08 : 0)
        }
        return riff("WEBP", kept)
    }

    /// The chunks a WAVE file keeps: its sound, how it is coded, and where its cues and loops are.
    private static let waveKept: Set<String> = ["fmt ", "fact", "data", "cue ", "plst", "smpl", "inst"]

    /// A WAVE file without its LIST (INFO: name, artist, date, program; labels), ID3, bext, iXML and XMP chunks.
    private static func wave(_ b: [UInt8]) throws -> [UInt8]? {
        let kept = try riffChunks(b).filter { waveKept.contains($0.kind) }.map { try part(b, $0.start, $0.end) }
        if !kept.contains(where: { ascii($0, 0, 4) == "data" }) { return nil }
        return riff("WAVE", kept)
    }

    // MARK: BMP

    private static func isBmp(_ b: [UInt8]) -> Bool {
        b.count > 30 && b[0] == 0x42 && b[1] == 0x4d && [12, 40, 52, 56, 64, 108, 124].contains((try? u32le(b, 14)) ?? 0)
    }

    /// A BMP holds no notes, but its fifth version can name a colour profile by a path to a
    /// file, which may hold the user's name: such a picture is said to be sRGB instead (as a
    /// linked profile is not read by anything that shows a BMP) and the path blanked.
    private static func bmp(_ b: inout [UInt8]) throws -> [UInt8]? {
        if try u32le(b, 14) < 124 || ascii(b, 14 + 56, 4) != "KNIL" { return nil }
        b.replaceSubrange((14 + 56)..<(14 + 60), with: latin1("BGRs"))
        let at = 14 + (try u32le(b, 14 + 112))
        let size = try u32le(b, 14 + 116)
        fill(&b, at, at + size)
        putU32le(&b, 14 + 112, 0)
        putU32le(&b, 14 + 116, 0)
        return b
    }

    // MARK: ISO base media: MP4, MOV, M4A, 3GP, HEIF, AVIF

    private static let bmffFirst: Set<String> = ["ftyp", "moov", "mdat", "free", "skip", "wide", "pnot"]

    private static func isBmff(_ b: [UInt8]) -> Bool { b.count >= 12 && bmffFirst.contains(ascii(b, 4, 4)) }

    private static let xmpUuid: [UInt8] = [0xbe, 0x7a, 0xcf, 0xcb, 0x97, 0xa9, 0x42, 0xe8, 0x9c, 0x71, 0x99, 0x94, 0x91, 0xe3, 0xaf, 0xac]

    private struct Box {
        let kind: String
        let start: Int
        let body: Int
        let end: Int
    }

    /// The boxes between `from` and `to`.
    private static func boxes(_ b: [UInt8], _ from: Int, _ to: Int) throws -> [Box] {
        var found: [Box] = []
        var i = from
        while i + 8 <= to {
            var size = try u32be(b, i)
            var body = i + 8
            if size == 1 {
                size = try uintbe(b, i + 8, 8)
                body = i + 16
            } else if size == 0 {
                size = to - i
            }
            if size < body - i || size > to - i { break }
            found.append(Box(kind: ascii(b, i + 4, 4), start: i, body: body, end: i + size))
            i += size
        }
        return found
    }

    /// A box made a `free` one, its contents blanked: what it held is gone, and nothing moves.
    private static func blank(_ b: inout [UInt8], _ box: Box) {
        b.replaceSubrange((box.start + 4)..<(box.start + 8), with: latin1("free"))
        fill(&b, box.body, box.end)
    }

    /// MP4 and its kin without their notes: the user data (udta: place, title, artist, the
    /// program; iTunes's tags), QuickTime's metadata (meta: place, the device, its software,
    /// when), XMP, and the times the movie, its tracks and their media were made and changed;
    /// the samples of its tracks of timed metadata (the place, moment by moment); in a HEIF or
    /// AVIF picture, its EXIF and XMP items. In place: their boxes become `free` ones of the
    /// same length, and samples zeros, so that every offset into the file holds.
    private static func bmff(_ b: inout [UInt8]) throws -> [UInt8] {
        try bmffWalk(&b, 0, b.count)
        try timedMetadata(&b)
        return b
    }

    private static func bmffWalk(_ b: inout [UInt8], _ from: Int, _ to: Int) throws {
        for box in try boxes(b, from, to) {
            switch box.kind {
            case "moov", "trak", "mdia", "minf", "moof", "traf":
                try bmffWalk(&b, box.body, box.end)
            case "mvhd", "tkhd", "mdhd":
                // When it was made and last changed: 32 bits each, or 64 in version 1.
                let wide = peek(b, box.body) == 1
                fill(&b, box.body + 4, box.body + 4 + (wide ? 16 : 8))
            case "udta":
                blank(&b, box)
            case "meta":
                if try handlerOf(b, box) == "pict" { try heifItems(&b, box) } else { blank(&b, box) }
            case "uuid":
                if xmpUuid.indices.allSatisfy({ peek(b, box.body + $0) == Int(xmpUuid[$0]) }) { blank(&b, box) }
            case "free", "skip":
                // What a program left there.
                fill(&b, box.body, box.end)
            default:
                break
            }
        }
    }

    /// Where a `meta` box's children start: after its version and flags (ISO), or at once (QuickTime).
    private static func metaChildren(_ b: [UInt8], _ meta: Box) -> Int {
        ascii(b, meta.body + 4, 4) == "hdlr" ? meta.body : meta.body + 4
    }

    private static func handlerOf(_ b: [UInt8], _ meta: Box) throws -> String? {
        guard let handler = try boxes(b, metaChildren(b, meta), meta.end).first(where: { $0.kind == "hdlr" }) else { return nil }
        return ascii(b, handler.body + 8, 4)
    }

    /// XMP that says nothing.
    private static let emptyXmp = latin1("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>")

    private static func isXmp(_ content: String) -> Bool {
        let lower = content.lowercased()
        return lower.contains("rdf+xml") || lower.contains("xmp")
    }

    /// The EXIF and XMP items of a HEIF (HEIC, AVIF) picture, blanked where they are kept:
    /// EXIF with zeros, XMP with an empty packet and spaces.
    private static func heifItems(_ b: inout [UInt8], _ meta: Box) throws {
        var notes: [Int: UInt8] = [:]
        var iloc: Box?
        var idat: Box?
        for box in try boxes(b, metaChildren(b, meta), meta.end) {
            switch box.kind {
            case "iloc": iloc = box
            case "idat": idat = box
            case "iinf":
                let version = try u8(b, box.body)
                let first = box.body + 4 + (version == 0 ? 2 : 4)
                for entry in try boxes(b, first, box.end) where entry.kind == "infe" {
                    let v = try u8(b, entry.body)
                    var at = entry.body + 4
                    if v >= 2 {
                        let id = try v == 2 ? u16be(b, at) : u32be(b, at)
                        at += (v == 2 ? 2 : 4) + 2
                        let type = ascii(b, at, 4)
                        at += 4
                        while try u8(b, at) != 0 { at += 1 } // its name
                        let content = type == "mime" ? cString(b, at + 1, entry.end) : ""
                        if type == "Exif" { notes[id] = 0 } else if isXmp(content) { notes[id] = 0x20 }
                    } else {
                        let id = try u16be(b, at)
                        at += 4
                        while try u8(b, at) != 0 { at += 1 }
                        if isXmp(cString(b, at + 1, entry.end)) { notes[id] = 0x20 }
                    }
                }
            default:
                break
            }
        }
        guard let iloc, !notes.isEmpty else { return }
        let version = try u8(b, iloc.body)
        var at = iloc.body + 4
        let offsetSize = try u8(b, at) >> 4
        let lengthSize = try u8(b, at) & 15
        let baseSize = try u8(b, at + 1) >> 4
        let indexSize = try version == 1 || version == 2 ? u8(b, at + 1) & 15 : 0
        at += 2
        let count = try version < 2 ? u16be(b, at) : u32be(b, at)
        at += version < 2 ? 2 : 4
        for _ in 0..<count {
            let id = try version < 2 ? u16be(b, at) : u32be(b, at)
            at += version < 2 ? 2 : 4
            let method = try version == 1 || version == 2 ? u16be(b, at) & 15 : 0
            if version == 1 || version == 2 { at += 2 }
            let reference = try u16be(b, at)
            at += 2
            let base = try uintbe(b, at, baseSize)
            at += baseSize
            let extents = try u16be(b, at)
            at += 2
            for _ in 0..<extents {
                at += indexSize
                let offset = try uintbe(b, at, offsetSize)
                at += offsetSize
                let length = try uintbe(b, at, lengthSize)
                at += lengthSize
                guard let value = notes[id], reference == 0, length != 0 else { continue }
                let from: Int
                let limit: Int
                if method == 0 {
                    from = base + offset
                    limit = b.count
                } else if method == 1, let idat {
                    from = idat.body + base + offset
                    limit = idat.end
                } else {
                    continue
                }
                let end = min(limit, from + length)
                fill(&b, from, end, value)
                if value == 0x20, end - from >= emptyXmp.count, from >= 0 {
                    b.replaceSubrange(from..<(from + emptyXmp.count), with: emptyXmp)
                }
            }
        }
    }

    private static func cString(_ b: [UInt8], _ at: Int, _ end: Int) -> String {
        var s = ""
        var i = at
        while i < end && i < b.count && b[i] != 0 {
            s.unicodeScalars.append(Unicode.Scalar(b[i]))
            i += 1
        }
        return s
    }

    // MARK: Timed metadata tracks of MP4 and MOV

    /// The media handlers of tracks of timed metadata: ISO's and QuickTime's, and camera motion's.
    private static let metadataHandlers: Set<String> = ["meta", "camm"]

    /// Their sample descriptions, whatever the handler: boxed (as an iPhone writes), text, XML, URI, camera motion, GoPro's.
    private static let metadataEntries: Set<String> = ["mebx", "mett", "metx", "urim", "camm", "gpmd"]

    /// Where the media data boxes' contents are: from, to.
    private typealias MediaData = [(from: Int, to: Int)]

    /// A movie's tracks of timed metadata blanked: what a device writes beside the pictures and
    /// the sound as it records, moment by moment (an iPhone: where it is, faces, how it is held;
    /// a GoPro or a drone: its GPS; a 360° camera: its motion and place). Each sample of such a
    /// track is made zeros where it lies, whether the movie's tables (stbl) or its fragments
    /// (moof) say where that is, and a boxed track's description loses the names of what it
    /// held. The track stays, with as many samples at the same times, so that nothing else
    /// moves. Pictures, sound, subtitles, chapters and time codes are left as they are.
    private static func timedMetadata(_ b: inout [UInt8]) throws {
        // A sample is blanked only within the media data: whatever a table says, no box is touched.
        var data: MediaData = []
        var moov: Box?
        for box in try boxes(b, 0, b.count) {
            if box.kind == "mdat" { data.append((box.body, box.end)) }
            else if box.kind == "moov" && moov == nil { moov = box }
        }
        guard let moov else { return }
        var timed: Set<Int> = []
        // Each track's sample size in fragments where they say none (trex).
        var sizes: [Int: Int] = [:]
        for box in try boxes(b, moov.body, moov.end) {
            if box.kind == "trak" {
                if let id = try timedTrack(&b, box, data) { timed.insert(id) }
            } else if box.kind == "mvex" {
                for trex in try boxes(b, box.body, box.end) where trex.kind == "trex" {
                    let track = try u32be(b, trex.body + 4)
                    sizes[track] = try u32be(b, trex.body + 16)
                }
            }
        }
        if timed.isEmpty { return }
        for box in try boxes(b, 0, b.count) where box.kind == "moof" {
            try fragmentSamples(&b, box, timed, sizes, data)
        }
    }

    /// The ID of a track of timed metadata whose samples are in this file, with those its tables
    /// place blanked, and the keys of its boxed descriptions; nothing for any other track.
    private static func timedTrack(_ b: inout [UInt8], _ trak: Box, _ data: MediaData) throws -> Int? {
        var id: Int?
        var handler = ""
        var local = true
        var stbl: Box?
        for box in try boxes(b, trak.body, trak.end) {
            // (After its version and flags, and when it was made and changed: 32 bits each, or 64.)
            if box.kind == "tkhd" { id = try u32be(b, box.body + (u8(b, box.body) == 1 ? 20 : 12)) }
            guard box.kind == "mdia" else { continue }
            for media in try boxes(b, box.body, box.end) {
                if media.kind == "hdlr" { handler = ascii(b, media.body + 8, 4) }
                guard media.kind == "minf" else { continue }
                for part in try boxes(b, media.body, media.end) {
                    if part.kind == "stbl" { stbl = part }
                    else if part.kind == "dinf" { local = try selfContained(b, part) }
                }
            }
        }
        guard let id, let stbl else { return nil }
        var tables: [String: Box] = [:]
        for box in try boxes(b, stbl.body, stbl.end) where tables[box.kind] == nil { tables[box.kind] = box }
        var entries: [Box] = []
        if let stsd = tables["stsd"] { entries = try boxes(b, stsd.body + 8, stsd.end) }
        if !metadataHandlers.contains(handler) && !entries.contains(where: { metadataEntries.contains($0.kind) }) { return nil }
        for entry in entries where entry.kind == "mebx" { try withoutKeys(&b, entry) }
        // (Samples in another file, which a reference names, are not this file's to blank.)
        if !local { return nil }
        try tableSamples(&b, tables, data)
        return id
    }

    /// Whether every data reference of a track says its samples are in this file.
    private static func selfContained(_ b: [UInt8], _ dinf: Box) throws -> Bool {
        for dref in try boxes(b, dinf.body, dinf.end) where dref.kind == "dref" {
            for entry in try boxes(b, dref.body + 8, dref.end) {
                if try u8(b, entry.body + 3) & 1 == 0 { return false }
            }
        }
        return true
    }

    /// A boxed metadata description (mebx) without the names of what its samples hold (the
    /// place, the device's own notes): its key table left empty, and what it held a `free` box
    /// of zeros.
    private static func withoutKeys(_ b: inout [UInt8], _ entry: Box) throws {
        // After the sample entry's six reserved bytes and its data reference.
        for box in try boxes(b, entry.body + 8, entry.end) {
            guard box.kind == "keys", box.body == box.start + 8, box.end - box.body >= 8 else { continue }
            putU32be(&b, box.start, 8)
            putU32be(&b, box.body, box.end - box.body)
            b.replaceSubrange((box.body + 4)..<(box.body + 8), with: latin1("free"))
            fill(&b, box.body + 8, box.end)
        }
    }

    /// Zeros from `from` to `to`, as far as that lies within the media data.
    private static func blankData(_ b: inout [UInt8], _ from: Int, _ to: Int, _ data: MediaData) {
        for part in data { fill(&b, max(from, part.from), min(to, part.to)) }
    }

    /// How many samples a track has, where their sizes are and in how many bits each (stsz, or stz2); `every` where all are as large.
    private struct Sizes {
        let count: Int
        let every: Int
        let first: Int
        let bits: Int
    }

    private static func sampleSizes(_ b: [UInt8], _ box: Box?) throws -> Sizes? {
        guard let box else { return nil }
        let count = try u32be(b, box.body + 8)
        let first = box.body + 12
        let every = try box.kind == "stsz" ? u32be(b, box.body + 4) : 0
        let bits = try box.kind == "stsz" ? 32 : u8(b, box.body + 7)
        guard [4, 8, 16, 32].contains(bits) else { return nil }
        return Sizes(count: every != 0 ? count : min(count, (box.end - first) * 8 / bits), every: every, first: first, bits: bits)
    }

    /// How large the sample `s` is (counting from 0).
    private static func sizeOf(_ b: [UInt8], _ sizes: Sizes, _ s: Int) throws -> Int {
        switch sizes.bits {
        case 4: return try (u8(b, sizes.first + (s >> 1)) >> (s & 1 == 1 ? 0 : 4)) & 15
        case 8: return try u8(b, sizes.first + s)
        case 16: return try u16be(b, sizes.first + s * 2)
        default: return try u32be(b, sizes.first + s * 4)
        }
    }

    /// The samples a track's tables place blanked: chunk by chunk (stco or co64), so many in each (stsc), each so large.
    private static func tableSamples(_ b: inout [UInt8], _ tables: [String: Box], _ data: MediaData) throws {
        guard let stsc = tables["stsc"], let stco = tables["stco"] ?? tables["co64"],
              let sizes = try sampleSizes(b, tables["stsz"] ?? tables["stz2"]) else { return }
        let wide = stco.kind == "co64"
        let chunks = try min(u32be(b, stco.body + 4), (stco.end - stco.body - 8) / (wide ? 8 : 4))
        let runs = try min(u32be(b, stsc.body + 4), (stsc.end - stsc.body - 8) / 12)
        var run = 0
        var sample = 0
        var chunk = 0
        while chunk < chunks && runs > 0 && sample < sizes.count {
            // The run this chunk is in: the last that starts at it or before it (counting from 1).
            while try run + 1 < runs && u32be(b, stsc.body + 8 + (run + 1) * 12) <= chunk + 1 { run += 1 }
            let each = try u32be(b, stsc.body + 8 + run * 12 + 4)
            var at = try wide ? uintbe(b, stco.body + 8 + chunk * 8, 8) : u32be(b, stco.body + 8 + chunk * 4)
            chunk += 1
            if sizes.every != 0 {
                let these = min(each, sizes.count - sample)
                blankData(&b, at, at &+ min(these, b.count) * min(sizes.every, b.count), data)
                sample += these
                continue
            }
            var i = 0
            while i < each && sample < sizes.count {
                let size = try sizeOf(b, sizes, sample)
                blankData(&b, at, at &+ size, data)
                at &+= size
                i += 1
                sample += 1
            }
        }
    }

    /// The samples of tracks of timed metadata in a movie fragment blanked: where each track
    /// fragment's runs (trun) put them, from where its header (tfhd) says its data start, with
    /// the sizes the runs, the header or the movie (trex) give.
    private static func fragmentSamples(_ b: inout [UInt8], _ moof: Box, _ timed: Set<Int>, _ sizes: [Int: Int],
                                        _ data: MediaData) throws {
        // Without a start of its own, a track fragment's data start where the one before it
        // ended, the first one's at the fragment.
        var end = moof.start
        for traf in try boxes(b, moof.body, moof.end) where traf.kind == "traf" {
            var base = end
            var at = base
            var id = -1
            var size = 0
            for box in try boxes(b, traf.body, traf.end) {
                if box.kind == "tfhd" {
                    let flags = try uintbe(b, box.body + 1, 3)
                    id = try u32be(b, box.body + 4)
                    var field = box.body + 8
                    if flags & 0x1 != 0 {
                        base = try uintbe(b, field, 8)
                        field += 8
                    } else if flags & 0x20000 != 0 {
                        base = moof.start
                    }
                    if flags & 0x2 != 0 { field += 4 }
                    if flags & 0x8 != 0 { field += 4 }
                    size = try flags & 0x10 != 0 ? u32be(b, field) : sizes[id] ?? 0
                    at = base
                } else if box.kind == "trun" {
                    let flags = try uintbe(b, box.body + 1, 3)
                    let count = try u32be(b, box.body + 4)
                    var field = box.body + 8
                    if flags & 0x1 != 0 {
                        at = try base &+ Int(Int32(truncatingIfNeeded: u32be(b, field)))
                        field += 4
                    }
                    if flags & 0x4 != 0 { field += 4 }
                    let blank = timed.contains(id)
                    if flags & 0x200 == 0 {
                        // All as large as the header or the movie says.
                        let length = min(count, b.count) * min(size, b.count)
                        if blank { blankData(&b, at, at &+ length, data) }
                        at &+= length
                        continue
                    }
                    // Each sample's duration, size, flags and time offset, those the flags say are there.
                    let each = 4 * [0x100, 0x200, 0x400, 0x800].filter { flags & $0 != 0 }.count
                    let before = flags & 0x100 != 0 ? 4 : 0
                    let listed = min(count, (box.end - field) / each)
                    for i in 0..<max(0, listed) {
                        let length = try u32be(b, field + i * each + before)
                        if blank { blankData(&b, at, at &+ length, data) }
                        at &+= length
                    }
                }
            }
            end = at
        }
    }

    // MARK: Ogg: Opus and Vorbis

    private struct Page {
        let start: Int
        let end: Int
        let serial: Int
        let sequence: Int
        let lacing: [Int]
        let data: Int
    }

    private static func oggPages(_ b: [UInt8]) throws -> [Page]? {
        var pages: [Page] = []
        var i = 0
        while i < b.count {
            if ascii(b, i, 4) != "OggS" || i + 27 > b.count { return nil }
            let count = try u8(b, i + 26)
            if i + 27 + count > b.count { return nil }
            let lacing = b[(i + 27)..<(i + 27 + count)].map { Int($0) }
            let data = i + 27 + count
            let end = data + lacing.reduce(0, +)
            if end > b.count { return nil }
            pages.append(Page(start: i, end: end, serial: try u32le(b, i + 14), sequence: try u32le(b, i + 18), lacing: lacing, data: data))
            i = end
        }
        return pages
    }

    private static let oggTable: [UInt32] = (0..<256).map { n -> UInt32 in
        var c = UInt32(n) << 24
        for _ in 0..<8 { c = c & 0x80000000 != 0 ? (c << 1) ^ 0x04c11db7 : c << 1 }
        return c
    }

    /// The CRC of an Ogg page: polynomial 0x04c11db7, not reflected, from 0.
    private static func oggCrc(_ page: [UInt8]) -> Int {
        var crc: UInt32 = 0
        for value in page { crc = oggTable[Int(((crc >> 24) ^ UInt32(value)) & 0xff)] ^ (crc << 8) }
        return Int(crc)
    }

    private static func oggPage(_ type: UInt8, _ granule: [UInt8], _ serial: Int, _ sequence: Int, _ lacing: [Int], _ body: [UInt8]) -> [UInt8] {
        var page = latin1("OggS") + [0, type] + granule + [UInt8](repeating: 0, count: 12) + [UInt8(lacing.count)]
        page += lacing.map { UInt8($0) }
        page += body
        putU32le(&page, 14, serial)
        putU32le(&page, 18, sequence)
        putU32le(&page, 22, oggCrc(page))
        return page
    }

    /// A page made again with another sequence number.
    private static func renumbered(_ b: [UInt8], _ page: Page, _ sequence: Int) -> [UInt8] {
        var copy = Array(b[page.start..<page.end])
        putU32le(&copy, 18, sequence)
        putU32le(&copy, 22, 0)
        putU32le(&copy, 22, oggCrc(copy))
        return copy
    }

    private final class Stream {
        let headers: Int
        let magic: String
        var packets = 0
        var gathered: [Page] = []
        var partial: [UInt8] = []
        var done: [[UInt8]] = []
        var shift = 0

        init(headers: Int, magic: String) {
            self.headers = headers
            self.magic = magic
        }
    }

    /// An Ogg file whose Opus or Vorbis streams have their comments taken out (title, artist,
    /// the date, a cover picture, anything a program wrote), keeping the name of the encoder
    /// that the format asks for. The comment header is laid on new pages, and the pages after
    /// it numbered again; the sound itself is not touched.
    private static func ogg(_ b: [UInt8]) throws -> [UInt8]? {
        guard let pages = try oggPages(b) else { return nil }
        var streams: [Int: Stream?] = [:]
        var out: [UInt8] = []
        out.reserveCapacity(b.count)
        var changed = false
        for page in pages {
            if streams[page.serial] == nil {
                let first = ascii(b, page.data, 8)
                let known: Stream?
                if first == "OpusHead" {
                    known = Stream(headers: 2, magic: "OpusTags")
                } else if first.hasPrefix("\u{1}vorbis") {
                    known = Stream(headers: 3, magic: "\u{3}vorbis")
                } else {
                    known = nil
                }
                streams[page.serial] = .some(known)
            }
            guard let stream = streams[page.serial] ?? nil else {
                out += b[page.start..<page.end]
                continue
            }
            if stream.packets >= stream.headers {
                // Past the headers: as it was, numbered on where the new header pages left off.
                if stream.shift == 0 { out += b[page.start..<page.end] } else { out += renumbered(b, page, page.sequence + stream.shift) }
                continue
            }
            if stream.packets == 0 {
                // The first page holds the first header alone.
                out += b[page.start..<page.end]
                stream.packets = page.lacing.contains { $0 < 255 } ? 1 : 0
                continue
            }
            // A page of the other headers: gathered, and made again once they are all there.
            stream.gathered.append(page)
            var at = page.data
            for value in page.lacing {
                if stream.packets >= stream.headers { return nil } // (sound on a page of headers)
                stream.partial += b[at..<(at + value)]
                at += value
                if value < 255 {
                    stream.done.append(stream.partial)
                    stream.partial = []
                    stream.packets += 1
                }
            }
            if stream.packets < stream.headers { continue }
            guard let replacement = try withoutComments(stream.done[0], stream.magic) else {
                for one in stream.gathered { out += b[one.start..<one.end] }
                continue
            }
            changed = true
            let first = stream.gathered[0]
            let made = paged([replacement] + stream.done.dropFirst(), first.serial, first.sequence)
            for one in made { out += one }
            stream.shift = made.count - stream.gathered.count
        }
        return changed ? out : nil
    }

    /// A comment header with the encoder's name and nothing else; nothing where it has nothing else already.
    private static func withoutComments(_ packet: [UInt8], _ magic: String) throws -> [UInt8]? {
        if ascii(packet, 0, magic.count) != magic { return nil }
        let vendor = try u32le(packet, magic.count)
        let count = magic.count + 4 + vendor
        if count + 4 > packet.count { return nil }
        let vorbis = magic == "\u{3}vorbis"
        let extra = vorbis ? 1 : 0
        if try u32le(packet, count) == 0 && packet.count == count + 4 + extra { return nil }
        // No comments; Vorbis's framing bit after them.
        return Array(packet[0..<count]) + [0, 0, 0, 0] + (vorbis ? [1] : [])
    }

    /// Packets of headers laid on pages, from `sequence` on: each at most 255 segments, granule 0 where a packet ends.
    private static func paged(_ packets: [[UInt8]], _ serial: Int, _ sequence: Int) -> [[UInt8]] {
        var segments: [(value: Int, packet: Int, at: Int)] = []
        for (index, packet) in packets.enumerated() {
            var left = packet.count
            var at = 0
            while true {
                let value = min(255, left)
                segments.append((value, index, at))
                at += value
                left -= value
                if value < 255 { break }
            }
        }
        var pages: [[UInt8]] = []
        var continued = false
        var from = 0
        while from < segments.count {
            let these = segments[from..<min(segments.count, from + 255)]
            var body: [UInt8] = []
            for s in these { body += packets[s.packet][s.at..<(s.at + s.value)] }
            let ends = these.contains { $0.value < 255 }
            let granule = [UInt8](repeating: ends ? 0 : 0xff, count: 8)
            pages.append(oggPage(continued ? 1 : 0, granule, serial, sequence + pages.count, these.map { $0.value }, body))
            continued = these.last!.value == 255
            from += 255
        }
        return pages
    }

    // MARK: MP3 and others with ID3; FLAC

    /// Without the ID3v2 tags at its start (title, artist, pictures, comments, ...) and, for MPEG sound, those at its end.
    private static func id3(_ b: [UInt8]) throws -> [UInt8]? {
        var at = 0
        while ascii(b, at, 3) == "ID3" {
            let size = try u8(b, at + 6) << 21 | u8(b, at + 7) << 14 | u8(b, at + 8) << 7 | u8(b, at + 9)
            at += 10 + size + (try u8(b, at + 5) & 0x10 != 0 ? 10 : 0)
        }
        if at > b.count { return nil }
        var rest = Array(b[at...])
        if let made = try stripped(&rest) { return made }
        return rest
    }

    private static func isMpegAudio(_ b: [UInt8]) -> Bool { b.count > 4 && b[0] == 0xff && b[1] & 0xe0 == 0xe0 }

    /// MPEG sound without the tags at its end: ID3v1 (and its extension), APEv2, Lyrics3.
    private static func withoutTail(_ b: [UInt8]) -> [UInt8] {
        var end = b.count
        for _ in 0..<3 {
            if end >= 128 && ascii(b, end - 128, 3) == "TAG" {
                end -= 128
                if end >= 227 && ascii(b, end - 227, 4) == "TAG+" { end -= 227 }
            }
            if end >= 32 && ascii(b, end - 32, 8) == "APETAGEX", let size = try? u32le(b, end - 32 + 12),
               let flags = try? u32le(b, end - 32 + 20) {
                let header = flags & 0x80000000 != 0 ? 32 : 0
                if size + header <= end { end -= size + header }
            }
            if end >= 15 && ascii(b, end - 9, 9) == "LYRICS200", let size = Int(ascii(b, end - 15, 6)), size >= 0, size + 15 <= end {
                end -= size + 15
            }
        }
        return end == b.count ? b : Array(b[0..<end])
    }

    /// A FLAC file with only the blocks that playing it needs: its description, seek table and cue sheet.
    private static func flac(_ b: [UInt8]) throws -> [UInt8]? {
        var kept: [[UInt8]] = []
        var at = 4
        while true {
            let header = try u8(b, at)
            let end = at + 4 + (try u8(b, at + 1) << 16 | u8(b, at + 2) << 8 | u8(b, at + 3))
            if end > b.count { return nil }
            let type = header & 0x7f
            if type == 0 || type == 3 || type == 5 { kept.append(Array(b[at..<end])) }
            at = end
            if header & 0x80 != 0 { break }
        }
        if kept.isEmpty { return nil }
        for index in kept.indices { kept[index][0] = (kept[index][0] & 0x7f) | (index == kept.count - 1 ? 0x80 : 0) }
        var out = Array(b[0..<4])
        for block in kept { out += block }
        out += b[at...]
        return out
    }

    // MARK: Matroska and WebM

    private static let segmentId = 0x18538067, seekHeadId = 0x114d9b74, seekId = 0x4dbb, seekIdId = 0x53ab
    private static let infoId = 0x1549a966, titleId = 0x7ba9, dateUtcId = 0x4461
    private static let tagsId = 0x1254c367, attachmentsId = 0x1941a469, clusterId = 0x1f43b675

    /// What a cluster of unknown size ends at: the next element of the segment's own level.
    private static let segmentLevel: Set<Int> = [0x1f43b675, 0x1c53bb6b, 0x1254c367, 0x1941a469, 0x1043a770, 0x114d9b74, 0x1549a966, 0x1654ae6b]

    private struct Element {
        let id: Int
        let start: Int
        let body: Int
        let end: Int
        let unknown: Bool
    }

    private static func element(_ b: [UInt8], _ at: Int, _ limit: Int, clamp: Bool = false) throws -> Element? {
        let first = try u8(b, at)
        let idLength = UInt8(first).leadingZeroBitCount + 1
        guard (1...4).contains(idLength) else { return nil }
        let id = try uintbe(b, at, idLength)
        let sizeAt = at + idLength
        let sizeFirst = try u8(b, sizeAt)
        let sizeLength = UInt8(sizeFirst).leadingZeroBitCount + 1
        guard (1...8).contains(sizeLength) else { return nil }
        var size = UInt64(sizeFirst & (0xff >> sizeLength))
        var unknown = size == UInt64(0xff >> sizeLength)
        for i in 1..<max(1, sizeLength) {
            let value = try u8(b, sizeAt + i)
            if value != 0xff { unknown = false }
            size = size << 8 | UInt64(value)
        }
        let body = sizeAt + sizeLength
        let end: Int
        if unknown {
            end = limit
        } else {
            guard size <= UInt64(Int.max - body) else { return nil }
            end = clamp ? min(limit, body + Int(size)) : body + Int(size)
        }
        if end > limit || end < body { return nil }
        return Element(id: id, start: at, body: body, end: end, unknown: unknown)
    }

    /// An element made a Void one of the same length, blanked.
    private static func voided(_ b: inout [UInt8], _ e: Element) {
        let length = e.end - e.start
        var sizeLength = 1
        while length - 1 - sizeLength >= (1 << (7 * sizeLength)) - 1 { sizeLength += 1 }
        var rest = length - 1 - sizeLength
        fill(&b, e.start, e.end)
        b[e.start] = 0xec
        for i in stride(from: sizeLength - 1, through: 0, by: -1) {
            b[e.start + 1 + i] = UInt8(rest & 0xff)
            rest >>= 8
        }
        b[e.start + 1] |= UInt8(0x80 >> (sizeLength - 1))
    }

    /// A Matroska or WebM file without its tags (title, artist, anything a program wrote),
    /// attachments (a cover picture, fonts), title and date; in place, each made a Void
    /// element of the same length, and the seek entries that led to them as well.
    private static func matroska(_ b: inout [UInt8]) throws -> [UInt8] {
        var at = 0
        while at < b.count {
            // (A file cut short still has its segment read as far as it goes.)
            guard let e = try element(b, at, b.count, clamp: true) else { break }
            if e.id == segmentId { try segment(&b, e) }
            if e.unknown { break }
            at = e.end
        }
        return b
    }

    private static func segment(_ b: inout [UInt8], _ s: Element) throws {
        var at = s.body
        while at < s.end {
            guard let e = try element(b, at, s.end) else { return }
            if e.id == tagsId || e.id == attachmentsId {
                voided(&b, e)
            } else if e.id == infoId {
                for child in try children(b, e) where child.id == titleId || child.id == dateUtcId { voided(&b, child) }
            } else if e.id == seekHeadId {
                for seek in try children(b, e) where seek.id == seekId {
                    for field in try children(b, seek) where field.id == seekIdId {
                        let target = try uintbe(b, field.body, field.end - field.body)
                        if target == tagsId || target == attachmentsId { voided(&b, seek) }
                    }
                }
            } else if e.unknown && e.id == clusterId {
                // To where the next element of the segment begins.
                var inner = e.body
                while let child = try element(b, inner, s.end), !segmentLevel.contains(child.id), !child.unknown {
                    inner = child.end
                }
                at = inner
                continue
            }
            if e.unknown { return }
            at = e.end
        }
    }

    /// The children of an element (read before any of them is changed).
    private static func children(_ b: [UInt8], _ parent: Element) throws -> [Element] {
        var found: [Element] = []
        var at = parent.body
        while at < parent.end {
            guard let child = try element(b, at, parent.end), !child.unknown else { break }
            found.append(child)
            at = child.end
        }
        return found
    }
}
