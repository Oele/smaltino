import Foundation

/// An address in running text: one with `http://` or `https://`, or one that begins with
/// `www.` and has a dot after that (followed as `https://`), as on the web
/// (web/src/MessageText.tsx) and on Android (ui/Formatted.kt).
private let address = try! NSRegularExpression(
    pattern: #"https?://[^\s<>"']+|(?<![\w.@/:-])www\.[^\s<>"'.]+\.[^\s<>"']+"#)

/// What ends a sentence after an address is not part of it.
private let afterAnAddress: Set<Character> = [".", ",", ";", ":", "!", "?", "'", "\"", "…", "]"]

/// The addresses written in `text`: where each stands, and where it leads.
func addresses(in text: String) -> [(range: Range<String.Index>, url: URL)] {
    let all = NSRange(location: 0, length: (text as NSString).length)
    return address.matches(in: text, range: all).compactMap { match in
        guard var range = Range(match.range, in: text) else { return nil }
        while range.lowerBound < range.upperBound {
            let last = text[text.index(before: range.upperBound)]
            // A closing bracket belongs to the address only if it was opened inside it.
            let ends = afterAnAddress.contains(last) || (last == ")" && !text[range].dropLast().contains("("))
            guard ends else { break }
            range = range.lowerBound..<text.index(before: range.upperBound)
        }
        let written = String(text[range])
        guard !written.isEmpty else { return nil }
        let target = written.lowercased().hasPrefix("www.") ? "https://" + written : written
        return URL(string: target).map { (range, $0) }
    }
}

/// `text` with the addresses in it as links.
func linked(_ text: String) -> AttributedString {
    var attributed = AttributedString(text)
    for (range, url) in addresses(in: text) {
        guard let lower = AttributedString.Index(range.lowerBound, within: attributed),
              let upper = AttributedString.Index(range.upperBound, within: attributed) else { continue }
        attributed[lower..<upper].link = url
    }
    return attributed
}
