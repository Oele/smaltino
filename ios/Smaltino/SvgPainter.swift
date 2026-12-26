import UIKit
import WebKit

/// Draws SVG drawings (Svg.swift) into pictures, in WebKit, the one part of iOS that reads
/// them; so that nothing a drawing holds runs, and nothing it names elsewhere is fetched.
///
/// A drawing is a document: it can hold scripts (`<script>`, `onload`) and name pictures,
/// style sheets and fonts elsewhere to be fetched. Opened as a page it would run and fetch
/// them. So it is never opened as one: it is only ever an image, an `<img>` of a `data:`
/// address of its own bytes, in a small page written here (`page`). As an image WebKit draws
/// it in a document of its own that has no scripts and no way to load anything. Around that,
/// shut as well:
///
/// - the page runs no scripts of its own (`allowsContentJavaScript`), and its policy
///   (Content-Security-Policy) allows nothing to be loaded but `data:` pictures;
/// - a rule list of WebKit's own (`WKContentRuleList`) blocks every load of the web view;
///   `data:` addresses, which leave nothing, are the one kind it does not look at;
/// - it keeps nothing (`WKWebsiteDataStore.nonPersistent()`), warns of no websites (which
///   could look an address up), detects nothing in the page, plays nothing, and goes to no
///   other page than its own.
///
/// It is drawn off the screen, in a web view in no window, which WebKit then draws in its own
/// process into the picture asked for (`takeSnapshot`): at the size asked, in pixels, with
/// what the drawing leaves clear clear. Only once the image is there, as a script of the
/// app's own asks of the page from a world apart (`WKContentWorld.defaultClient`): a drawing
/// WebKit cannot draw fails there. Drawings wait their turn, as one web view draws them one
/// after another; one that takes longer than `allowed` is given up, and its web view with it.
/// WebKit's own start does not count: its processes took longer than that on a busy device, and
/// a drawing given up is a file from then on.
@MainActor
final class SvgPainter {
    static let shared = SvgPainter()

    /// How long a drawing may take, before it is given up.
    private static let allowed: Duration = .seconds(5)

    /// How long a new web view may take to draw its first, which is nothing (`Sheet.start`).
    private static let toStart: Duration = .seconds(20)

    /// How long the web view is kept for the next drawing, after the last.
    private static let kept: Duration = .seconds(30)

    /// The rule that blocks every load (`data:` addresses are not looked at).
    private static let nothingLoaded = #"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}}]"#

    /// The rule list, once WebKit made it of `nothingLoaded`.
    private var rules: WKContentRuleList?
    /// The web view drawings are drawn in, while it serves.
    private var sheet: Sheet?
    /// What lets it go once it is not used (`closeIdle`).
    private var idle: Task<Void, Never>?
    /// Whether a drawing is being drawn, and who wait to be next.
    private var busy = false
    private var waiting: [CheckedContinuation<Void, Never>] = []

    /// The page a drawing, `svg` as it is to be drawn (Svg.swift, `sized`), is drawn in:
    /// `width` by `height` pixels, of the drawing alone, on nothing.
    nonisolated static func page(_ svg: Data, width: Int, height: Int) -> String {
        """
        <!DOCTYPE html><html><head><meta charset="utf-8">\
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'">\
        <meta name="viewport" content="width=\(width), initial-scale=1">\
        <style>html,body{margin:0;padding:0;background:transparent;overflow:hidden}\
        img{display:block;width:\(width)px;height:\(height)px}</style></head>\
        <body><img alt="" src="data:image/svg+xml;base64,\(svg.base64EncodedString())"></body></html>
        """
    }

    /// What became of a drawing.
    enum Outcome {
        case drawn(CGImage)
        /// It cannot be drawn, or not in time.
        case not
        /// WebKit did not start, which says nothing of the drawing.
        case noStart
    }

    /// The drawing on `page` as a picture of `width` by `height` pixels.
    func draw(_ page: String, width: Int, height: Int) async -> Outcome {
        await turn()
        defer {
            closeIdle()
            next()
        }
        guard let sheet = await inTime(Self.toStart, { await self.ready() }) else { return .noStart }
        guard let drawn = await inTime(Self.allowed, { await sheet.draw(page, width: width, height: height) }) else { return .not }
        return .drawn(drawn)
    }

    /// What `work` gives; nil where it gives nothing, or not within `allowed`. A web view that
    /// took too long, or that stopped, is not used again: the next drawing has one of its own,
    /// made anew.
    private func inTime<T>(_ allowed: Duration, _ work: @escaping @MainActor () async -> T?) async -> T? {
        let over = Over()
        let working = Task {
            defer { over.done = true }
            return await work()
        }
        let given = await Self.within(allowed) { await working.value }
        if !over.done || sheet?.closed == true {
            working.cancel()
            sheet?.close()
            sheet = nil
        }
        return given
    }

    /// Lets the web view go, and WebKit's process for it, once no drawing came for a while.
    private func closeIdle() {
        idle?.cancel()
        idle = Task {
            try? await Task.sleep(for: Self.kept)
            guard !Task.isCancelled, !busy else { return }
            sheet?.close()
            sheet = nil
        }
    }

    /// The web view to draw in: the one there is, or one made anew and started.
    private func ready() async -> Sheet? {
        if let sheet, !sheet.closed { return sheet }
        if rules == nil {
            rules = try? await WKContentRuleListStore.default().compileContentRuleList(
                forIdentifier: "smaltino-svg-nothing-loaded", encodedContentRuleList: Self.nothingLoaded)
        }
        // (No drawing without the rules; none for a drawing given up meanwhile.)
        guard let rules, !Task.isCancelled else { return nil }
        let made = Sheet(rules: rules)
        sheet = made
        return await made.start() ? made : nil
    }

    private func turn() async {
        if busy {
            await withCheckedContinuation { waiting.append($0) }
        } else {
            busy = true
        }
    }

    private func next() {
        if waiting.isEmpty {
            busy = false
        } else {
            waiting.removeFirst().resume()
        }
    }

    /// What `work` gives, or nil where it takes longer than `allowed`.
    private static func within<T>(_ allowed: Duration, _ work: @escaping @MainActor () async -> T?) async -> T? {
        let answer = Once<T>()
        return await withCheckedContinuation { done in
            answer.done = done
            Task { @MainActor in answer.give(await work()) }
            Task { @MainActor in
                try? await Task.sleep(for: allowed)
                answer.give(nil)
            }
        }
    }
}

/// Whether a drawing is over, whatever came of it.
@MainActor
private final class Over {
    var done = false
}

/// An answer given once: the first of those given.
@MainActor
private final class Once<T> {
    var done: CheckedContinuation<T?, Never>?

    func give(_ value: T?) {
        done?.resume(returning: value)
        done = nil
    }
}

/// A web view that draws drawings, off the screen, shut as `SvgPainter` says.
@MainActor
private final class Sheet: NSObject, WKNavigationDelegate {
    private let view: WKWebView
    /// Who waits for the page under way to have loaded, or not.
    private var loaded: CheckedContinuation<Bool, Never>?
    /// Whether it is done with: WebKit's process for it stopped, or it took too long.
    private(set) var closed = false

    /// Whether the picture in the page has come, and is one: asked from a world of the app's
    /// own, which the page cannot reach (and the drawing, as an image, has no scripts at all).
    private static let came = """
        const picture = document.images[0];
        if (!picture) return false;
        await picture.decode();
        return picture.naturalWidth > 0 && picture.naturalHeight > 0;
        """

    init(rules: WKContentRuleList) {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        configuration.preferences.isFraudulentWebsiteWarningEnabled = false
        configuration.userContentController.add(rules)
        configuration.dataDetectorTypes = []
        configuration.allowsInlineMediaPlayback = false
        configuration.allowsAirPlayForMediaPlayback = false
        configuration.allowsPictureInPictureMediaPlayback = false
        configuration.mediaTypesRequiringUserActionForPlayback = .all
        configuration.suppressesIncrementalRendering = true
        view = WKWebView(frame: CGRect(x: 0, y: 0, width: 1, height: 1), configuration: configuration)
        view.isOpaque = false
        view.backgroundColor = .clear
        view.scrollView.backgroundColor = .clear
        view.scrollView.contentInsetAdjustmentBehavior = .never
        view.scrollView.isScrollEnabled = false
        view.allowsLinkPreview = false
        view.isUserInteractionEnabled = false
        view.accessibilityElementsHidden = true
        super.init()
        view.navigationDelegate = self
    }

    /// Has WebKit start all it draws with, by a drawing of nothing; whether it did.
    func start() async -> Bool {
        let nothing = Data(#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#.utf8)
        return await draw(SvgPainter.page(nothing, width: 1, height: 1), width: 1, height: 1) != nil
    }

    /// The drawing on `page`, `width` by `height` pixels; nil where it could not be drawn.
    func draw(_ page: String, width: Int, height: Int) async -> CGImage? {
        guard !closed else { return nil }
        let area = CGRect(x: 0, y: 0, width: width, height: height)
        view.frame = area
        let came: Bool = await withCheckedContinuation { done in
            loaded = done
            view.loadHTMLString(page, baseURL: nil)
        }
        guard came, !closed, !Task.isCancelled,
              (try? await view.callAsyncJavaScript(Self.came, contentWorld: .defaultClient)) as? Bool == true,
              !closed, !Task.isCancelled else { return nil }
        let shot = WKSnapshotConfiguration()
        shot.rect = area
        shot.snapshotWidth = NSNumber(value: width)
        // (Drawn anew by WebKit for the picture: a web view in no window has no screen to wait for.)
        shot.afterScreenUpdates = false
        guard let image = try? await view.takeSnapshot(configuration: shot), let drawn = image.cgImage,
              !closed, !Task.isCancelled else { return nil }
        return Self.exactly(drawn, width: width, height: height)
    }

    /// Done with: what waits for it is told it failed.
    func close() {
        closed = true
        view.stopLoading()
        finish(false)
    }

    /// `image` at exactly `width` by `height` pixels, where WebKit gave it at another scale.
    private static func exactly(_ image: CGImage, width: Int, height: Int) -> CGImage? {
        guard image.width != width || image.height != height else { return image }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = false
        let area = CGRect(x: 0, y: 0, width: width, height: height)
        return UIGraphicsImageRenderer(size: area.size, format: format).image { _ in
            UIImage(cgImage: image).draw(in: area)
        }.cgImage
    }

    private func finish(_ came: Bool) {
        loaded?.resume(returning: came)
        loaded = nil
    }

    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction) async -> WKNavigationActionPolicy {
        // Its own page alone, as given here (`loadHTMLString`, which is about:blank): nothing
        // that page might lead to.
        navigationAction.request.url?.absoluteString == "about:blank" && navigationAction.targetFrame?.isMainFrame == true
            ? .allow : .cancel
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { finish(true) }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { finish(false) }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        finish(false)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { close() }
}
