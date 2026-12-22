import Foundation

/// SVG drawings. iOS draws none: UIKit and ImageIO read no SVG, and the one part of iOS that
/// does is WebKit, which opens a drawing as a page, where it can run what it holds and fetch
/// what it names unless each of those is shut off, and was not made to be drawn into a
/// picture off the screen. So the app does not draw one either. A drawing that came with a
/// small version (a PNG, as the web app and the Android app send one: servers make none of
/// SVG) is shown by that, in the conversation and by itself; one that came without is shown
/// as a file, its name and its size, which is offered to be saved or shared rather than opened
/// here (`LooksAtFile`): never as an empty picture. One sent from here goes as it is, with the
/// size it says it has, and without a small version, which iOS cannot make of it.
///
/// Its size is read from its first element as on the web (svg.ts) and Android (Svg.kt): the
/// width and height it gives in pixels or in lengths that are pixels (pt, pc, in, cm, mm);
/// one of them with its viewBox's shape; neither, its viewBox's shape at `unsizedSide` on its
/// longer side; no viewBox either, a square of `unsizedSide`.
enum Svg {
    static let mime = "image/svg+xml"

    /// The longer side, in pixels, of a drawing that does not say how large it is.
    private static let unsizedSide = 512.0

    static func isSvg(_ mime: String?) -> Bool {
        mime?.split(separator: ";", maxSplits: 1).first?.trimmingCharacters(in: .whitespaces).lowercased() == Svg.mime
    }

    /// Whether a message's picture can be shown here: anything but an SVG drawing without a
    /// small version.
    static func shown(mime: String?, thumbnail: String?) -> Bool {
        !isSvg(mime) || thumbnail != nil
    }

    /// A drawing's file name as it is saved, with the ending that says it is one: the kind it
    /// is offered as (and not opened as, `opensHere`) goes by that.
    static func named(_ name: String) -> String {
        name.lowercased().hasSuffix(".svg") ? name : name + ".svg"
    }

    /// How large a drawing is, in pixels, as it says (see above); nil for what is no drawing.
    static func size(_ data: Data) -> (width: UInt32, height: UInt32)? {
        guard let attributes = root(String(decoding: data, as: UTF8.self)) else { return nil }
        let box = viewBox(attributes["viewBox"])
        let wide = length(attributes["width"])
        let high = length(attributes["height"])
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

    /// The attributes of the first element of `text`, past what may come before it (the XML
    /// declaration, comments, a DOCTYPE with declarations of its own), if it is an `svg`.
    private static func root(_ text: String) -> [String: String]? {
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
        let name = String(String.UnicodeScalarView(s[(at + 1) ..< i]))
        guard !name.isEmpty, name.split(separator: ":").last == "svg" else { return nil }
        var attributes: [String: String] = [:]
        while true {
            while i < s.count, white(s[i]) { i += 1 }
            guard i < s.count else { return nil }
            if s[i] == ">" || starts("/>", at: i) { return attributes }
            let from = i
            while i < s.count, !white(s[i]), s[i] != "=", s[i] != "/", s[i] != ">" { i += 1 }
            guard i > from else { return nil }
            let attribute = String(String.UnicodeScalarView(s[from ..< i]))
            while i < s.count, white(s[i]) { i += 1 }
            guard i < s.count, s[i] == "=" else { return nil }
            i += 1
            while i < s.count, white(s[i]) { i += 1 }
            guard i < s.count, s[i] == "\"" || s[i] == "'" else { return nil }
            let quote = s[i]
            var close = i + 1
            while close < s.count, s[close] != quote { close += 1 }
            guard close < s.count else { return nil }
            if attributes[attribute] == nil { attributes[attribute] = String(String.UnicodeScalarView(s[(i + 1) ..< close])) }
            i = close + 1
        }
    }
}
