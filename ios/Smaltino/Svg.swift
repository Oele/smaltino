import Foundation
import Observation
import UIKit

/// SVG drawings, shown as pictures made of dots. UIKit and ImageIO read no SVG; WebKit does,
/// and draws them here (SvgPainter.swift), as an image in a page of the app's own and never as
/// a page: as an image, WebKit runs nothing a drawing holds and fetches nothing it names
/// elsewhere, and the page it is in may run and fetch nothing either. What is shown and kept is
/// the PNG that comes of it, never the drawing itself.
///
/// A drawing sent from here goes with such a PNG as its small version (Attachments.swift), as
/// the web and Android send one: servers make none of SVG, and other apps show that one. One
/// that came without (from another app, or from before) is drawn here when it is shown, as
/// large as a small version is in the conversation and the room's files (`smallSide`), and as
/// large as a picture is sent by itself (`wholeSide`). One that cannot be drawn is a file, its
/// name and its size, offered to be saved or shared rather than opened here (`LooksAtFile`):
/// never an empty picture (`Undrawn`).
///
/// Its size is read from its first element as on the web (svg.ts) and Android (Svg.kt): the
/// width and height it gives in pixels or in lengths that are pixels (pt, pc, in, cm, mm);
/// one of them with its viewBox's shape; neither, its viewBox's shape at `unsizedSide` on its
/// longer side; no viewBox either, a square of `unsizedSide`.
enum Svg {
    static let mime = "image/svg+xml"

    /// The longer side, in pixels, of a drawing that does not say how large it is.
    private static let unsizedSide = 512.0

    /// Drawings larger than this many bytes are not drawn here, as on the web and Android.
    static let mostDrawn = 10 * 1024 * 1024

    /// The longer side, in pixels, of a drawing drawn for the conversation and the room's
    /// files, and sent as its small version: as large as a small version is.
    static let smallSide = 800

    /// The longer side, in pixels, of a drawing looked at by itself: as large as a picture is sent.
    static let wholeSide = 2048

    static func isSvg(_ mime: String?) -> Bool {
        mime?.split(separator: ";", maxSplits: 1).first?.trimmingCharacters(in: .whitespaces).lowercased() == Svg.mime
    }

    /// Whether a message's picture can be shown here: anything but an SVG drawing without a
    /// small version that could not be drawn (`Undrawn`).
    @MainActor static func shown(mime: String?, thumbnail: String?, source: String) -> Bool {
        !isSvg(mime) || thumbnail != nil || !Undrawn.shared.holds(source)
    }

    /// A drawing's file name as it is saved, with the ending that says it is one: the kind it
    /// is offered as (and not opened as, `opensHere`) goes by that.
    static func named(_ name: String) -> String {
        name.lowercased().hasSuffix(".svg") ? name : name + ".svg"
    }

    /// How large a drawing is, in pixels, as it says (see above); nil for what is no drawing.
    static func size(_ data: Data) -> (width: UInt32, height: UInt32)? {
        root(String(decoding: data, as: UTF8.self)).map { size($0) }
    }

    /// The size its first element gives a drawing, read as the comment at the top says.
    private static func size(_ at: Root) -> (width: UInt32, height: UInt32) {
        let box = viewBox(at["viewBox"])
        let wide = length(at["width"])
        let high = length(at["height"])
        let width: Double
        let height: Double
        switch (wide, high) {
        case let (wide?, high?):
            (width, height) = (wide, high)
        case let (wide?, nil):
            (width, height) = (wide, box.map { wide * $0.height / $0.width } ?? wide)
        case let (nil, high?):
            (width, height) = (box.map { high * $0.width / $0.height } ?? high, high)
        case (nil, nil):
            let shape = box ?? (width: 1, height: 1)
            let scale = unsizedSide / max(shape.width, shape.height)
            (width, height) = (shape.width * scale, shape.height * scale)
        }
        return (side(width), side(height))
    }

    /// A drawing as a picture `side` pixels on its longer side, larger or smaller than it says
    /// it is; nil where it cannot be drawn (no drawing, too large, or one WebKit does not draw,
    /// or not in time). Nothing it holds runs and nothing it names elsewhere is fetched
    /// (SvgPainter.swift).
    static func picture(_ data: Data, side: Int) async -> UIImage? {
        // (Its page is made off the main thread: a drawing may be megabytes.)
        guard let made = await Task.detached(priority: .userInitiated, operation: { sized(data, side: side) }).value,
              let drawn = await SvgPainter.shared.draw(made.page, width: made.width, height: made.height) else { return nil }
        return UIImage(cgImage: drawn)
    }

    /// A drawing as a PNG `side` pixels on its longer side, to go with it as its small version;
    /// nil where it cannot be drawn.
    static func png(_ data: Data, side: Int) async -> (bytes: Data, width: Int, height: Int)? {
        guard let drawn = await picture(data, side: side),
              let bytes = await Task.detached(priority: .userInitiated, operation: { drawn.pngData() }).value,
              let image = drawn.cgImage else { return nil }
        return (bytes, image.width, image.height)
    }

    /// The page a drawing is drawn in (SvgPainter.swift), `side` pixels on its longer side, and
    /// its width and height; nil for what is no drawing, or one too large to be drawn here. The
    /// drawing is drawn at that size by itself: its first element says so, and says what of it
    /// that is (its viewBox, or the size it gave), as the web does it (svg.ts), so that one that
    /// gave no size is drawn alike too.
    static func sized(_ data: Data, side: Int) -> (page: String, width: Int, height: Int)? {
        guard data.count <= mostDrawn else { return nil }
        let text = String(decoding: data, as: UTF8.self)
        guard let at = root(text) else { return nil }
        let said = size(at)
        let scale = Double(side) / Double(max(said.width, said.height))
        let width = max(1, Int((Double(said.width) * scale).rounded()))
        let height = max(1, Int((Double(said.height) * scale).rounded()))
        // (A viewBox that is none is left out for the one it is given then.)
        let boxed = at.attributes.contains { $0.name == "viewBox" && viewBox($0.value) != nil }
        let kept = at.attributes
            .filter { $0.name != "width" && $0.name != "height" && (boxed || $0.name != "viewBox") }
            .map { " " + $0.text }
            .joined()
        let box = boxed ? "" : " viewBox=\"0 0 \(said.width) \(said.height)\""
        let tag = "<\(at.name)\(kept) width=\"\(width)\" height=\"\(height)\"\(box)"
        let sized = at.text(0 ..< at.start) + tag + at.text(at.end ..< at.scalars.count)
        return (SvgPainter.page(Data(sized.utf8), width: width, height: height), width, height)
    }

    /// A side in whole pixels, from 1 to 2147483647, as the web and Android clamp it: what a
    /// drawing says beyond that is no size.
    private static func side(_ pixels: Double) -> UInt32 {
        guard pixels.isFinite else { return pixels > 0 ? UInt32(Int32.max) : 1 }
        return UInt32(min(max(1, pixels.rounded()), Double(Int32.max)))
    }

    /// Pixels in one of each unit a drawing may give its size in.
    private static let units: [String: Double] = ["": 1, "px": 1, "pt": 4.0 / 3, "pc": 16, "in": 96, "cm": 96 / 2.54, "mm": 96 / 25.4]

    /// A length in pixels; nil for one in a unit that is no length by itself (%, em) or none above 0.
    private static func length(_ value: String?) -> Double? {
        guard let value = value?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
              let found = value.wholeMatch(of: #/\+?(\d+(?:\.\d*)?|\.\d+)(e[+-]?\d+)?(px|pt|pc|in|cm|mm)?/#),
              let number = Double(String(found.1) + String(found.2 ?? "")),
              let unit = units[String(found.3 ?? "")] else { return nil }
        let pixels = number * unit
        return pixels.isFinite && pixels > 0 ? pixels : nil
    }

    /// The width and height of a viewBox, if it is one.
    private static func viewBox(_ value: String?) -> (width: Double, height: Double)? {
        guard let value else { return nil }
        let numbers = value.split(whereSeparator: { $0 == "," || $0.isWhitespace }).map { Double(String($0)) }
        guard numbers.count == 4, let width = numbers[2], let height = numbers[3],
              numbers.allSatisfy({ $0?.isFinite == true }), width > 0, height > 0 else { return nil }
        return (width, height)
    }

    /// A drawing's first element: where its start tag begins and ends (where `>` or `/>`
    /// closes it), in the drawing's characters; its name; its attributes as written.
    private struct Root {
        let scalars: [Unicode.Scalar]
        let start: Int
        let end: Int
        let name: String
        let attributes: [(name: String, value: String, text: String)]

        /// The first value given for the attribute `name`.
        subscript(name: String) -> String? { attributes.first { $0.name == name }?.value }

        /// The drawing's characters in `range`.
        func text(_ range: Range<Int>) -> String { String(String.UnicodeScalarView(scalars[range])) }
    }

    /// The first element of `text`, past what may come before it (the XML declaration,
    /// comments, a DOCTYPE with declarations of its own), if it is an `svg`.
    private static func root(_ text: String) -> Root? {
        let s = Array(text.unicodeScalars)
        func starts(_ prefix: String, at i: Int) -> Bool {
            var j = i
            for c in prefix.unicodeScalars {
                guard j < s.count, s[j] == c else { return false }
                j += 1
            }
            return true
        }
        func find(_ what: String, from i: Int) -> Int? {
            var j = i
            while j < s.count {
                if starts(what, at: j) { return j }
                j += 1
            }
            return nil
        }
        func white(_ c: Unicode.Scalar) -> Bool { c.properties.isWhitespace }
        func string(_ range: Range<Int>) -> String { String(String.UnicodeScalarView(s[range])) }
        var at = 0
        while true {
            guard let open = find("<", from: at) else { return nil }
            at = open
            if starts("<!--", at: at) {
                guard let end = find("-->", from: at + 4) else { return nil }
                at = end + 3
            } else if starts("<?", at: at) {
                guard let end = find("?>", from: at + 2) else { return nil }
                at = end + 2
            } else if starts("<!", at: at) {
                // A DOCTYPE: to its `>`, past what is quoted and the declarations between [ and ].
                var quote: Unicode.Scalar?
                var inside = false
                var i = at + 2
                while i < s.count {
                    let c = s[i]
                    if let open = quote {
                        if c == open { quote = nil }
                    } else if c == "\"" || c == "'" {
                        quote = c
                    } else if c == "[" {
                        inside = true
                    } else if c == "]" {
                        inside = false
                    } else if c == ">" && !inside {
                        break
                    }
                    i += 1
                }
                guard i < s.count else { return nil }
                at = i + 1
            } else {
                break
            }
        }
        var i = at + 1
        while i < s.count, !white(s[i]), s[i] != "/", s[i] != ">" { i += 1 }
        let name = string(at + 1 ..< i)
        guard !name.isEmpty, name.split(separator: ":").last == "svg" else { return nil }
        var attributes: [(name: String, value: String, text: String)] = []
        while true {
            while i < s.count, white(s[i]) { i += 1 }
            guard i < s.count else { return nil }
            if s[i] == ">" || starts("/>", at: i) {
                return Root(scalars: s, start: at, end: i, name: name, attributes: attributes)
            }
            let from = i
            while i < s.count, !white(s[i]), s[i] != "=", s[i] != "/", s[i] != ">" { i += 1 }
            guard i > from else { return nil }
            let attribute = string(from ..< i)
            while i < s.count, white(s[i]) { i += 1 }
            guard i < s.count, s[i] == "=" else { return nil }
            i += 1
            while i < s.count, white(s[i]) { i += 1 }
            guard i < s.count, s[i] == "\"" || s[i] == "'" else { return nil }
            let quote = s[i]
            var close = i + 1
            while close < s.count, s[close] != quote { close += 1 }
            guard close < s.count else { return nil }
            attributes.append((attribute, string(i + 1 ..< close), string(from ..< close + 1)))
            i = close + 1
        }
    }
}

/// The SVG drawings without a small version that came but could not be drawn here (too large,
/// or not drawn by WebKit, or not in time): each a file from then on, its name and its size,
/// offered to be saved or shared, as long as the app runs. Asked for again after a new start.
@Observable @MainActor
final class Undrawn {
    static let shared = Undrawn()

    private(set) var sources: Set<String> = []

    func add(_ source: String) { sources.insert(source) }

    func holds(_ source: String) -> Bool { sources.contains(source) }
}
