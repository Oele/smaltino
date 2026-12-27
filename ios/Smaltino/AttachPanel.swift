import Photos
import SwiftUI
import UIKit

// What the plus beside the box opens, as the other chat apps have it: a
// panel from below, the device's newest photos and videos at its top to pick a few of at a
// touch, and under them round buttons with their names under them for the rest. Drawn up,
// the photos are a grid. A sheet, swiped down or touched beside to go. The same on Android
// (a ModalBottomSheet, ui/AttachPanel.kt) and the web (a sheet when narrow, a panel by the
// plus when wide), which has no photos of the device to show.
//
// The photos are asked for where the user touches the tile in their place ("Show recent photos
// here"), never before: the panel opens at once with all its ways, as most of them need none
// (chosen on 26 December 2026; before, its first opening asked). iOS's question, with
// the user's own photos only (limited access) allowed too. What is picked here is laid ready
// as iOS's own picker's photos are (Attachments.swift), and nothing leaves the device unless
// it is sent.

/// What a round button of the panel does: what the menu behind the plus did before.
enum AttachChoice: String, CaseIterable, Identifiable {
    case gallery, camera, video, file, poll, location, formatting

    var id: String { rawValue }

    var title: String {
        switch self {
        case .gallery: t("Gallery")
        case .camera: t("Camera")
        case .video: t("Video")
        case .file: t("File")
        case .poll: Making.poll.title
        case .location: Making.location.title
        case .formatting: t("Formatting")
        }
    }

    var symbol: String {
        switch self {
        case .gallery: "photo.on.rectangle"
        case .camera: "camera"
        case .video: "video"
        case .file: "doc"
        case .poll: Making.poll.symbol
        case .location: Making.location.symbol
        case .formatting: "textformat"
        }
    }

    /// What the tests know it by: the names its item in the menu had.
    var identifier: String {
        switch self {
        case .gallery: "attach-pictures"
        case .camera: "attach-photo"
        case .video: "attach-video"
        case .file: "attach-file"
        case .poll: "attach-poll"
        case .location: "attach-location"
        case .formatting: "attach-formatting"
        }
    }
}

/// The panel behind the plus. For a new message or a reply: the newest photos and videos (the camera
/// first among them), a few of which are chosen and added at once; and the buttons, four to a
/// row, in this order: Gallery, Camera, Video, File, Poll, Location, Formatting.
/// A correction offers Formatting alone.
struct AttachPanel: View {
    let editing: Bool
    /// Whether the formatting bar is up: its button is then lit.
    let formatting: Bool
    /// Called with a button touched; the panel is to go, and what the button does follows.
    let chosen: (AttachChoice) -> Void
    /// Called with the photos and videos chosen here, in the order they were chosen.
    let add: ([PHAsset]) -> Void

    @State private var photos = RecentPhotos()
    @State private var detent = PresentationDetent.medium
    @Environment(\.dynamicTypeSize) private var typeSize
    /// The photos and videos chosen, by their IDs in the library, in the order chosen.
    @State private var picked: [String] = []
    /// The correction panel fits its one button.
    @State private var high: CGFloat = 160
    /// Drawn up: how high the buttons are, and the room left them under the grid (`DrawnUp`).
    @State private var buttonsHigh: CGFloat = 0
    @State private var buttonsRoom: CGFloat = 0

    /// Whether the buttons, drawn up, are higher than their room, and scroll in it.
    private var buttonsScroll: Bool { buttonsHigh > buttonsRoom + 0.5 }

    private var choices: [AttachChoice] {
        guard !editing else { return [.formatting] }
        return AttachChoice.allCases.filter { Camera.offered || ($0 != .camera && $0 != .video) }
    }

    var body: some View {
        if !editing {
            panel
                .presentationDetents([.medium, .large], selection: $detent)
                .presentationDragIndicator(.visible)
                .task { await photos.start() }
                .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
                    photos.refresh()
                }
                .onChange(of: photos.assets) { _, _ in
                    if !picked.isEmpty { picked = selectedAssets.map(\.localIdentifier) }
                }
        } else {
            buttons
                .padding(.top, Space.xl)
                .padding(.bottom, Space.l)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
                .frame(maxHeight: .infinity, alignment: .top)
                .surfaces()
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("attach-panel")
                .presentationDetents([.height(high)])
                .presentationDragIndicator(.visible)
        }
    }

    private var panel: some View {
        VStack(spacing: 0) {
            // Drawn up, a grid of them that scrolls, the buttons under it (scrolling on their
            // own where there is not room enough for both: `DrawnUp`); else a row of them that
            // scrolls sideways, over the buttons.
            if detent == .large && photos.shows {
                DrawnUp(least: typeSize.isAccessibilitySize ? stripSide / 2 : 0) {
                    heading
                        .padding(.top, Space.xl)
                        .padding(.bottom, Space.s)
                    ScrollView {
                        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Space.xxs), count: 4), spacing: Space.xxs) {
                            tiles(side: nil)
                        }
                        .padding(.horizontal, Space.l)
                    }
                    .accessibilityIdentifier("recent-grid")
                    ScrollView {
                        buttons
                            .padding(.vertical, Space.l)
                            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { buttonsHigh = $0 }
                    }
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { buttonsRoom = $0 }
                    // (Where they fit, as below the accessibility sizes, it neither scrolls nor
                    // holds a drag that the sheet had; where they do not, that it scrolls is
                    // shown as it begins to.)
                    .scrollDisabled(!buttonsScroll)
                    .scrollIndicatorsFlash(trigger: buttonsScroll)
                }
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: Space.l) {
                        heading
                        strip
                        buttons
                    }
                    .padding(.top, Space.xl)
                    .padding(.bottom, Space.l)
                }
            }
            if !picked.isEmpty { adding }
        }
        .surfaces()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("attach-panel")
    }

    private var heading: some View {
        Text(t("Photos & videos"))
            .font(.titleSmall)
            .foregroundStyle(Theme.onSurfaceVariant)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Space.l)
            .accessibilityAddTraits(.isHeader)
    }

    /// The newest of them in a row that scrolls sideways. Where they are not the app's to show,
    /// beside the camera's tile, a tile in their place that asks for them.
    @ViewBuilder private var strip: some View {
        if photos.shows {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: Space.xs) {
                    tiles(side: stripSide)
                }
                .padding(.horizontal, Space.l)
            }
            .frame(height: stripSide)
            .accessibilityIdentifier("recent-strip")
        } else {
            HStack(spacing: Space.xs) {
                tiles(side: stripSide)
                allowTile
            }
            .padding(.horizontal, Space.l)
            .frame(height: typeSize.isAccessibilitySize ? nil : stripSide)
        }
    }

    /// The tiles of the row or the grid: the camera's first, then, where only some photos are
    /// the app's, the way to choose more of them; then the photos and videos, newest first
    /// (in the row, the newest `stripCount` of them). `side` is a tile's side in the row; in the
    /// grid, the column's width.
    @ViewBuilder private func tiles(side: CGFloat?) -> some View {
        if Camera.offered {
            OwnTile(title: t("Take a photo"), symbol: "camera", side: side) { chosen(.camera) }
                .accessibilityIdentifier("recent-camera")
        }
        if photos.status == .limited {
            OwnTile(title: t("Choose more"), symbol: "plus", side: side, named: true) { photos.chooseMore() }
                .accessibilityIdentifier("photos-more")
        }
        if let assets = photos.assets {
            ForEach(0..<(side == nil ? assets.count : min(assets.count, stripCount)), id: \.self) { at in
                let asset = assets.object(at: at)
                RecentTile(asset: asset, images: photos.images, side: side,
                           order: picked.firstIndex(of: asset.localIdentifier).map { $0 + 1 }) {
                    if let was = picked.firstIndex(of: asset.localIdentifier) {
                        picked.remove(at: was)
                    } else {
                        picked.append(asset.localIdentifier)
                    }
                }
                .id(asset.localIdentifier)
            }
        }
    }

    /// In the row's place where the photos are not the app's: a touch has iOS ask for them, or
    /// opens the app's settings where it will not ask again.
    private var allowTile: some View {
        let large = typeSize.isAccessibilitySize
        return Button {
            Task { await photos.allow() }
        } label: {
            // At an accessibility size of text the drawing beside them left the words room for
            // only "Sho…": there they have the tile's width, and the row grows with them.
            HStack(spacing: Space.m) {
                if !large {
                    Image(systemName: "photo.on.rectangle")
                        .font(.titleLarge)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .accessibilityHidden(true)
                }
                Text(t("Show recent photos here"))
                    .font(.bodyMedium)
                    .foregroundStyle(Theme.onSurface)
                    .multilineTextAlignment(.leading)
                    .lineLimit(nil)
                    .fixedSize(horizontal: false, vertical: large)
                if !large { Spacer(minLength: 0) }
            }
            .padding(.horizontal, Space.l)
            .padding(.vertical, large ? Space.s : 0)
            .frame(maxWidth: .infinity, minHeight: stripSide, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: Radius.s).fill(Theme.surfaceContainerHigh))
            .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(t("Show recent photos here"))
        .accessibilityIdentifier("photos-allow")
    }

    /// The round buttons, four to a row; at an accessibility size of text (LargeText.swift) as
    /// many as fit with their names whole, two at least (`Rounds`). The same buttons at every
    /// size, in the one layout (LargeText.swift, `BesideOrUnder`, says why).
    private var buttons: some View {
        Rounds(spacing: Space.s, lineSpacing: Space.l, large: typeSize.isAccessibilitySize) {
            ForEach(choices) { choice in
                RoundChoice(choice: choice, lit: choice == .formatting && formatting) { chosen(choice) }
            }
        }
        .padding(.horizontal, Space.l)
    }

    /// Only assets still visible to this app can be added, in the order they were selected.
    private var selectedAssets: [PHAsset] {
        guard photos.shows else { return [] }
        var byId: [String: PHAsset] = [:]
        PHAsset.fetchAssets(withLocalIdentifiers: picked, options: nil).enumerateObjects { asset, _, _ in
            byId[asset.localIdentifier] = asset
        }
        return picked.compactMap { byId[$0] }
    }

    /// Under it all once some are chosen: the way to add them to the message.
    private var adding: some View {
        Button {
            add(selectedAssets)
        } label: {
            Text(t("Add {count}", ["count": picked.count]))
                .frame(maxWidth: .infinity)
        }
        .buttonStyle(.filledPrimary)
        .controlSize(.large)
        .accessibilityIdentifier("attach-add")
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
    }
}

/// A tile's side in the row, in points; and how many of the newest the row shows.
private let stripSide: CGFloat = 96
private let stripCount = 60
/// The size, in pixels, the tiles' pictures are asked for at: a tile of the row or the grid,
/// three pixels to the point.
private let tilePixels = CGSize(width: 300, height: 300)

/// A tile of the row or the grid that is no photo: the camera, or the way to choose more.
/// `named`: with its words under its drawing.
private struct OwnTile: View {
    let title: String
    let symbol: String
    let side: CGFloat?
    var named = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: Space.xs) {
                Image(systemName: symbol)
                    .font(.titleLarge)
                    .accessibilityHidden(true)
                if named {
                    Text(title)
                        .font(.labelMedium)
                        .lineLimit(2)
                        .multilineTextAlignment(.center)
                }
            }
            .foregroundStyle(Theme.onSecondaryContainer)
            .padding(Space.xs)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .frame(width: side, height: side)
            .aspectRatio(1, contentMode: .fit)
            .background(RoundedRectangle(cornerRadius: Radius.s).fill(Theme.secondaryContainer))
            .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(title)
    }
}

/// A photo or a video of the device's: a touch chooses it, or no longer. Chosen, its circle
/// is filled and holds its place among those chosen; a video says how long it is.
private struct RecentTile: View {
    let asset: PHAsset
    let images: PHCachingImageManager
    let side: CGFloat?
    /// Its place among those chosen, from 1; nil while it is not chosen.
    let order: Int?
    let toggle: () -> Void

    @State private var picture: UIImage?

    private var video: Bool { asset.mediaType == .video }

    var body: some View {
        Button(action: toggle) {
            Theme.surfaceContainerHigh
                .frame(width: side, height: side)
                .aspectRatio(1, contentMode: .fit)
                .overlay {
                    if let picture {
                        Image(uiImage: picture).resizable().scaledToFill()
                    }
                }
                .overlay(alignment: .topTrailing) { circle }
                .overlay(alignment: .bottomLeading) {
                    if video {
                        // Keep the seconds even in a narrow grid tile at the largest text.
                        Text(verbatim: length)
                            .font(.labelSmall)
                            .lineLimit(1).minimumScaleFactor(0.35)
                            .foregroundStyle(.white)
                            .padding(.horizontal, Space.xs)
                            .padding(.vertical, Space.xxs)
                            .background(Capsule().fill(.black.opacity(0.55)))
                            .padding(Space.xs)
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: Radius.s))
                .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(video ? t("Video, {length}", ["length": length]) : t("Photo"))
        .accessibilityValue(taken)
        .accessibilityAddTraits(order != nil ? .isSelected : [])
        .accessibilityIdentifier(video ? "recent-video" : "recent-photo")
        .task(id: asset.localIdentifier) { picture = await images.tile(of: asset) }
    }

    /// The circle in its corner: empty on the picture, filled with its place once chosen.
    private var circle: some View {
        ZStack {
            if let order {
                Circle().fill(Theme.primary)
                Text(verbatim: "\(order)")
                    .font(.labelMedium)
                    .foregroundStyle(Theme.onPrimary)
            } else {
                Circle().fill(.black.opacity(0.2))
                Circle().strokeBorder(.white, lineWidth: 2)
            }
        }
        .frame(width: 24, height: 24)
        .padding(Space.xs)
        .accessibilityHidden(true)
    }

    /// How long a video is, as a player says it (m:ss).
    private var length: String { played(asset.duration.rounded()) }

    /// When it was taken, read out after what it is (as iOS's own picker says it).
    private var taken: String {
        (asset.creationDate ?? .now).formatted(
            Date.FormatStyle(date: .abbreviated, time: .shortened).locale(Locale(identifier: Language.current)))
    }
}

/// A round button of the panel: its drawing in a tonal circle 56 across, its name under it, the
/// whole column one button (as on Android and the web). Lit, the circle is the primary's.
/// Its name, a word (in every language the app speaks), on one line, made smaller where it
/// must be, down to 0.8, rather than cut short or broken: at an accessibility size of text a
/// word wider than its button, half a line wide ("Formatting" at AX5), as below them.
private struct RoundChoice: View {
    let choice: AttachChoice
    /// Lit: what it switches on is on (the formatting bar).
    let lit: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: Space.s) {
                Image(systemName: choice.symbol)
                    .resizable()
                    .scaledToFit()
                    .frame(width: 24, height: 24)
                    .foregroundStyle(lit ? Theme.onPrimary : Theme.onSecondaryContainer)
                    .frame(width: 56, height: 56)
                    .background(Circle().fill(lit ? Theme.primary : Theme.secondaryContainer))
                    .accessibilityHidden(true)
                // (One view of it at every size of text: one of two, chosen by the size or by
                // what fits, was found cut off by the accessibility audit, LargeText.swift.)
                name.lineLimit(1).minimumScaleFactor(0.8)
            }
            .frame(maxWidth: .infinity)
            .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(choice.title)
        .accessibilityAddTraits(lit ? .isSelected : [])
        .accessibilityIdentifier(choice.identifier)
    }

    private var name: some View {
        Text(choice.title)
            .font(.labelMedium)
            .foregroundStyle(Theme.onSurface)
            .multilineTextAlignment(.center)
    }
}

/// The panel's round buttons: four to a row, each as wide as the others, `spacing` apart, rows
/// `lineSpacing` apart, as a grid of four columns has them. At an accessibility size of text
/// (`large`), as many to a row as the widest of them fits, its name whole, and two at least.
/// Four that shared the width cut their names short ("Format…"), made smaller first. As
/// Android's and the web's panels have them. (The round buttons at the head of a room's info too,
/// as many to a row as there are: `most`, RoomInfo.swift.)
struct Rounds: Layout {
    let spacing: CGFloat
    let lineSpacing: CGFloat
    var large = true
    /// How many to a row at most, and at the usual sizes of text.
    var most = 4

    /// How many to a row in `width`, and how wide each is.
    private func columns(_ width: CGFloat, _ subviews: Subviews) -> (count: Int, width: CGFloat) {
        let count: Int
        if large {
            let widest = subviews.map { $0.sizeThatFits(.unspecified).width }.max() ?? 0
            count = min(most, max(min(2, most), Int((width + spacing) / (widest + spacing))))
        } else {
            count = most
        }
        return (count, (width - spacing * CGFloat(count - 1)) / CGFloat(count))
    }

    /// The height of each row, each as tall as its tallest.
    private func heights(_ columns: (count: Int, width: CGFloat), _ subviews: Subviews) -> [CGFloat] {
        stride(from: 0, to: subviews.count, by: columns.count).map { first in
            subviews[first..<min(first + columns.count, subviews.count)]
                .map { $0.sizeThatFits(ProposedViewSize(width: columns.width, height: nil)).height }.max() ?? 0
        }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil }
            ?? subviews.map { $0.sizeThatFits(.unspecified).width }.reduce(0) { $0 + $1 + spacing }
        let rows = heights(columns(width, subviews), subviews)
        return CGSize(width: width, height: rows.reduce(0, +) + lineSpacing * CGFloat(max(rows.count - 1, 0)))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let fit = columns(bounds.width, subviews)
        let rows = heights(fit, subviews)
        var y = bounds.minY
        for (row, height) in rows.enumerated() {
            for column in 0..<fit.count where row * fit.count + column < subviews.count {
                subviews[row * fit.count + column].place(
                    at: CGPoint(x: bounds.minX + CGFloat(column) * (fit.width + spacing), y: y),
                    proposal: ProposedViewSize(width: fit.width, height: height))
            }
            y += height + lineSpacing
        }
    }
}

/// The panel drawn up: its heading, the grid of photos and the buttons, one under the other as
/// a stack has them, the grid taking what the other two leave. Where that is less than `least`
/// (at an accessibility size of text, half a tile of the row: the tops of the photos, with the
/// circles that say which are chosen), the grid keeps `least`, and the buttons, in a view of
/// their own that scrolls, what is left. On an iPhone SE at AX4 and AX5 with a photo chosen,
/// the grid had no room at all, and the panel reached past the screen at both ends, its
/// heading under the sheet's handle and its Add cut off at the foot (2026-12-11). Where all
/// of it fits, as on the larger iPhones and below the accessibility sizes, as before.
private struct DrawnUp: Layout {
    let least: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        proposal.replacingUnspecifiedDimensions()
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        // (A view that scrolls, asked how high it would be, says how high what it holds is.)
        let width = ProposedViewSize(width: bounds.width, height: nil)
        let heading = subviews[0].sizeThatFits(width).height
        let buttons = min(subviews[2].sizeThatFits(width).height, max(0, bounds.height - heading - least))
        var y = bounds.minY
        for (subview, height) in zip(subviews, [heading, max(0, bounds.height - heading - buttons), buttons]) {
            subview.place(at: CGPoint(x: bounds.minX, y: y), proposal: ProposedViewSize(width: bounds.width, height: height))
            y += height
        }
    }
}

/// The device's photos and videos as the panel shows them: whether the app may see them
/// (all, or those the user chose), and which there are, newest first, kept up to date while
/// the panel is open.
@MainActor @Observable
final class RecentPhotos {
    private(set) var status = PHPhotoLibrary.authorizationStatus(for: .readWrite)
    private(set) var assets: PHFetchResult<PHAsset>?
    /// Fetches the tiles' pictures, the first of them ahead.
    @ObservationIgnored let images = PHCachingImageManager()
    @ObservationIgnored private var watcher: LibraryWatcher?

    /// Whether there are photos of the device's to show: all of them, or those chosen.
    var shows: Bool { status == .authorized || status == .limited }

    /// Fetches the photos where they are the app's to see, and follows what changes. (Asks for
    /// nothing: `allow`.)
    func start() async {
        #if DEBUG && targetEnvironment(simulator)
        if PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized { await TestPhotos.addIfAsked() }
        #endif
        refresh()
    }

    /// Settings can change photo access while the sheet stays open in the background.
    func refresh() {
        status = PHPhotoLibrary.authorizationStatus(for: .readWrite)
        guard shows else {
            watcher = nil
            assets = nil
            images.stopCachingImagesForAllAssets()
            return
        }
        if watcher == nil {
            watcher = LibraryWatcher { [weak self] change in self?.changed(change) }
        }
        fetch()
    }

    /// For the tile in the row's place: iOS asks, where it has not yet; else the app's page in
    /// the settings, where photos are allowed.
    func allow() async {
        if status == .notDetermined {
            _ = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
            await start()
        } else if let settings = URL(string: UIApplication.openSettingsURLString) {
            await UIApplication.shared.open(settings)
        }
    }

    /// iOS's own sheet to choose which photos the app may see, over the panel.
    func chooseMore() {
        var top = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first?.rootViewController
        while let over = top?.presentedViewController, !over.isBeingDismissed { top = over }
        guard let top else { return }
        PHPhotoLibrary.shared().presentLimitedLibraryPicker(from: top) { [weak self] _ in
            onMain { self?.refresh() }
        }
    }

    private func fetch() {
        let options = PHFetchOptions()
        options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        options.predicate = NSPredicate(format: "mediaType == %d OR mediaType == %d",
                                        PHAssetMediaType.image.rawValue, PHAssetMediaType.video.rawValue)
        let found = PHAsset.fetchAssets(with: options)
        assets = found
        images.stopCachingImagesForAllAssets()
        images.startCachingImages(for: found.objects(at: IndexSet(integersIn: 0..<min(found.count, stripCount))),
                                  targetSize: tilePixels, contentMode: .aspectFill, options: PHCachingImageManager.tileOptions)
    }

    private func changed(_ change: PHChange) {
        guard status == PHPhotoLibrary.authorizationStatus(for: .readWrite) else {
            refresh()
            return
        }
        // Some photos allowed: fetched again whole at each change, not kept up by the change
        // to what was fetched before. What changes then is mostly which are allowed, and they
        // are few. Once the row stayed empty after iOS's sheet to choose more, both photos
        // chosen, for the 30 s the test looked (AttachPanelTests, 21 December 2026): whatever
        // was fetched as that sheet went away, the next change puts it right.
        if status == .limited {
            fetch()
            return
        }
        if let assets, let after = change.changeDetails(for: assets) {
            self.assets = after.fetchResultAfterChanges
        }
    }
}

/// Tells of changes to the photo library, on the main thread, while it is kept.
private final class LibraryWatcher: NSObject, PHPhotoLibraryChangeObserver {
    private let changed: @MainActor (PHChange) -> Void

    init(_ changed: @escaping @MainActor (PHChange) -> Void) {
        self.changed = changed
        super.init()
        PHPhotoLibrary.shared().register(self)
    }

    deinit { PHPhotoLibrary.shared().unregisterChangeObserver(self) }

    func photoLibraryDidChange(_ change: PHChange) {
        onMain { self.changed(change) }
    }
}

extension PHCachingImageManager {
    /// How a tile's picture is asked for: once, at about its size, from iCloud where it is
    /// only there.
    static var tileOptions: PHImageRequestOptions {
        let options = PHImageRequestOptions()
        options.deliveryMode = .highQualityFormat
        options.resizeMode = .fast
        options.isNetworkAccessAllowed = true
        return options
    }

    /// The picture of a tile of `asset`.
    func tile(of asset: PHAsset) async -> UIImage? {
        await withCheckedContinuation { done in
            requestImage(for: asset, targetSize: tilePixels, contentMode: .aspectFill, options: Self.tileOptions) { picture, _ in
                done.resume(returning: picture)
            }
        }
    }
}

#if DEBUG && targetEnvironment(simulator)
/// For the tests (`--test-photos`): two photos and a short video of the test's own in the
/// device's library, put there once, where the app may see all of it. Taken on a day in
/// 2024: older than the photos scripts/ios.sh puts in every simulator, which other tests take
/// to be the newest.
enum TestPhotos {
    static let asked = ProcessInfo.processInfo.arguments.contains("--test-photos")
    /// When they were taken: the photos a minute apart (14 May 2024, 10:00 UTC), the video a
    /// minute after them.
    static let taken = (0..<3).map { Date(timeIntervalSince1970: 1_715_680_800 + Double($0) * 60) }

    static func addIfAsked() async {
        guard asked else { return }
        let ours = PHFetchOptions()
        ours.predicate = NSPredicate(format: "creationDate >= %@ AND creationDate <= %@", taken[0] as NSDate, taken[2] as NSDate)
        guard PHAsset.fetchAssets(with: ours).count == 0 else { return }
        let colours: [UIColor] = [UIColor(red: 0.16, green: 0.5, blue: 0.48, alpha: 1), UIColor(red: 0.85, green: 0.6, blue: 0.2, alpha: 1)]
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let photos = colours.compactMap { colour in
            UIGraphicsImageRenderer(size: CGSize(width: 1200, height: 900), format: format).image { context in
                colour.setFill()
                context.fill(CGRect(x: 0, y: 0, width: 1200, height: 900))
            }.jpegData(compressionQuality: 0.9)
        }
        let video = Camera.file(.video, "mov")
        guard photos.count == 2, await Camera.film(to: video, width: 640, height: 360, frames: 60) else { return }
        defer { try? FileManager.default.removeItem(at: video) }
        do {
            try await PHPhotoLibrary.shared().performChanges {
                for (at, photo) in photos.enumerated() {
                    let made = PHAssetCreationRequest.forAsset()
                    made.addResource(with: .photo, data: photo, options: nil)
                    made.creationDate = taken[at]
                }
                let made = PHAssetCreationRequest.forAsset()
                made.addResource(with: .video, fileURL: video, options: nil)
                made.creationDate = taken[2]
            }
        } catch {
            NSLog("smaltino: the test's photos were not added: \(error.localizedDescription)")
        }
    }
}
#endif
