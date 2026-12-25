import Foundation
import Network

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

private let serverLabel = #"[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?"#
/// A person's or a room's address written out, "@ada:example.org" or "#kiln:example.org", with
/// nothing against it but what words are put between. Web addresses and code between backticks
/// are taken whole first, so that nothing in them is one. (As many labels in a server's name
/// as an ID has room for.)
private let typedId = try! NSRegularExpression(pattern:
    "(?i:" + address.pattern + ")|" + #"(?s:```.*?(?:```|\z)|``.*?``)|`[^`\n]*`|"#
        + #"(?<![^\s(\[{<"'“‘«,;])([@#][A-Za-z0-9._=+/-]+:("#
        + serverLabel + #"(?:\."# + serverLabel + #"){0,126}+|\[[0-9A-Fa-f:.]+\])(?::([0-9]{1,5}))?)"#
        + #"(?=[.:]*(?:\z|[\s)\]}>"'”’»,;!?…]))"#)

/// Where the addresses of people and rooms stand that are written out in `text`, and the links
/// they are. As on the web (MessageText.tsx) and on Android (TypedIds.kt).
func typedIds(in text: String) -> [(range: Range<String.Index>, url: URL)] {
    guard text.contains(":"), text.contains("@") || text.contains("#") else { return [] }
    let allowed = CharacterSet.urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))
    let all = NSRange(location: 0, length: (text as NSString).length)
    return typedId.matches(in: text, range: all).compactMap { match in
        guard match.range(at: 1).length <= 255, let id = Range(match.range(at: 1), in: text),
              let host = Range(match.range(at: 2), in: text),
              isServer(String(text[host]), port: Range(match.range(at: 3), in: text).map { String(text[$0]) }),
              let escaped = text[id].addingPercentEncoding(withAllowedCharacters: allowed) else { return nil }
        return URL(string: "https://matrix.to/#/" + escaped).map { (id, $0) }
    }
}

/// Whether what stands after the colon is a server's name, told without asking anyone: one
/// with a dot or a port, or an address literal. Not the "30" of "#12:30" or the "print" of
/// "@media:print".
private func isServer(_ host: String, port: String?) -> Bool {
    if let port, UInt16(port) == nil { return false }
    if host.hasPrefix("[") { return IPv6Address(String(host.dropFirst().dropLast())) != nil }
    let labels = host.split(separator: ".", omittingEmptySubsequences: false)
    if host.allSatisfy({ $0.isNumber || $0 == "." }) { return labels.count == 4 && IPv4Address(host) != nil }
    return labels.count > 1 ? labels.last?.contains(where: \.isLetter) == true : port != nil || host.lowercased() == "localhost"
}

/// `text` with the addresses in it as links: of pages, and of people and rooms, which stay as
/// they were written.
func linked(_ text: String) -> AttributedString {
    var attributed = AttributedString(text)
    for (range, url) in addresses(in: text) + typedIds(in: text) {
        guard let lower = AttributedString.Index(range.lowerBound, within: attributed),
              let upper = AttributedString.Index(range.upperBound, within: attributed) else { continue }
        attributed[lower..<upper].link = url
    }
    return attributed
}
