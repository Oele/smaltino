import Photos
import SwiftUI
import UIKit

// The photo just taken with the device's camera, offered above the box as a conversation
// opens or comes back to the front, as WhatsApp does; the same on Android (the website build,
// JustTakenPhotos.kt and JustTakenChip.kt). Only with all the photos allowed: with some of
// them allowed (limited access) a photo taken since is not among them, and none is offered.
// Nothing here asks for the photos (the panel behind the plus does, AttachPanel.swift).
// Touched, it is laid ready as one chosen in that panel is; it is never sent by itself, and
// nothing leaves the device unless the user sends it. Each one offered is remembered on the
// device, for every conversation and over a new start of the app, so that it is offered once.

/// The newest photo of the device, if it was taken in the last two minutes, is no screenshot
/// and was not offered before.
@MainActor @Observable
final class JustTaken {
    /// How long after it was taken a photo still counts as just taken.
    static let fresh: TimeInterval = 120
    /// How many offered photos are remembered: the last few are enough.
    private static let remembered = 20
    private static let offeredKey = "just-taken-offered"

    private(set) var asset: PHAsset?
    private(set) var picture: UIImage?

    /// Looks again: as the conversation opens, and as the app comes back to the front.
    func look() async {
        #if DEBUG && targetEnvironment(simulator)
        await TestJustTaken.addIfAsked()
        #endif
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
            asset = nil
            return
        }
        let options = PHFetchOptions()
        options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        options.predicate = NSPredicate(format: "mediaType == %d AND creationDate >= %@",
                                        PHAssetMediaType.image.rawValue, Date.now.addingTimeInterval(-Self.fresh) as NSDate)
        let found = PHAsset.fetchAssets(with: options)
        var newest: PHAsset?
        found.enumerateObjects { one, _, stop in
            if !one.mediaSubtypes.contains(.photoScreenshot) {
                newest = one
                stop.pointee = true
            }
        }
        guard let newest, !Self.offered.contains(newest.localIdentifier) else {
            asset = nil
            return
        }
        if newest.localIdentifier != asset?.localIdentifier {
            picture = await Self.small(newest)
            asset = newest
        }
    }

    /// Laid ready or waved away: not offered again, here or in another conversation.
    func done() {
        guard let asset else { return }
        Self.offered = Array((Self.offered.filter { $0 != asset.localIdentifier } + [asset.localIdentifier]).suffix(Self.remembered))
        self.asset = nil
        picture = nil
    }

    private static var offered: [String] {
        get { UserDefaults.standard.stringArray(forKey: offeredKey) ?? [] }
        set { UserDefaults.standard.set(newValue, forKey: offeredKey) }
    }

    /// Its small picture, from the device alone.
    private static func small(_ asset: PHAsset) async -> UIImage? {
        let options = PHImageRequestOptions()
        options.deliveryMode = .highQualityFormat
        options.resizeMode = .fast
        options.isNetworkAccessAllowed = false
        return await withCheckedContinuation { done in
            PHImageManager.default().requestImage(for: asset, targetSize: CGSize(width: 120, height: 120), contentMode: .aspectFill,
                                                  options: options) { picture, _ in
                done.resume(returning: picture)
            }
        }
    }
}

/// The offer above the box: the photo small, what it is, and the way to wave it away.
struct JustTakenChip: View {
    let picture: UIImage?
    let add: () -> Void
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: Space.xs) {
            Button(action: add) {
                HStack(spacing: Space.s) {
                    Group {
                        if let picture {
                            Image(uiImage: picture).resizable().scaledToFill()
                        } else {
                            InChat.surfaceContainerHighest
                        }
                    }
                    .frame(width: 36, height: 36)
                    .clipShape(RoundedRectangle(cornerRadius: Radius.xs))
                    Text(t("Photo just taken"))
                        .font(.labelLarge)
                        .foregroundStyle(InChat.onSurface)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.vertical, Space.xs)
                .padding(.leading, Space.xs)
                .padding(.trailing, Space.m)
                .frame(minHeight: 44)
                .background(RoundedRectangle(cornerRadius: Radius.s).fill(InChat.surfaceContainerHigh))
                .contentShape(RoundedRectangle(cornerRadius: Radius.s))
            }
            .buttonStyle(.pressed)
            .accessibilityLabel(t("Photo just taken: add to message"))
            .accessibilityIdentifier("just-taken")
            Button(action: dismiss) {
                Image(systemName: "xmark.circle.fill").foregroundStyle(InChat.onSurfaceVariant).touchArea()
            }
            .accessibilityLabel(t("Not this one"))
            .accessibilityIdentifier("just-taken-close")
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Space.m)
        .padding(.top, Space.s)
    }
}

#if DEBUG && targetEnvironment(simulator)
/// For the tests (`--test-just-taken`): a photo "just taken" in the device's library, put
/// there once in a run of the app, where it may add one (all photos allowed, or some). Its
/// ID is kept, and with `--test-just-taken-gone` the app takes those it put there out again
/// as it starts (iOS asks first): a photo of now would be the newest for the tests that
/// follow, which take the simulator's own to be.
enum TestJustTaken {
    private static let asked = ProcessInfo.processInfo.arguments.contains("--test-just-taken")
    private static let key = "test-just-taken"
    @MainActor private static var added = false

    @MainActor static func addIfAsked() async {
        guard asked, !added else { return }
        let status = PHPhotoLibrary.authorizationStatus(for: .readWrite)
        guard status == .authorized || status == .limited else { return }
        added = true
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        guard let photo = UIGraphicsImageRenderer(size: CGSize(width: 1200, height: 900), format: format).image(actions: { context in
            UIColor(red: 0.86, green: 0.3, blue: 0.2, alpha: 1).setFill()
            context.fill(CGRect(x: 0, y: 0, width: 1200, height: 900))
        }).jpegData(compressionQuality: 0.9) else { return }
        let made = Made()
        do {
            try await PHPhotoLibrary.shared().performChanges {
                let request = PHAssetCreationRequest.forAsset()
                request.addResource(with: .photo, data: photo, options: nil)
                request.creationDate = .now
                made.id = request.placeholderForCreatedAsset?.localIdentifier
            }
        } catch {
            NSLog("smaltino: the test's photo just taken was not added: \(error.localizedDescription)")
        }
        if let made = made.id {
            UserDefaults.standard.set((UserDefaults.standard.stringArray(forKey: key) ?? []) + [made], forKey: key)
        }
    }

    /// The ID of the photo added, told from Photos' own queue.
    private final class Made: @unchecked Sendable {
        var id: String?
    }

    static func removeIfAsked() async {
        guard ProcessInfo.processInfo.arguments.contains("--test-just-taken-gone") else { return }
        let ours = UserDefaults.standard.stringArray(forKey: key) ?? []
        let found = PHAsset.fetchAssets(withLocalIdentifiers: ours, options: nil)
        if found.count > 0 {
            do {
                try await PHPhotoLibrary.shared().performChanges { PHAssetChangeRequest.deleteAssets(found) }
            } catch {
                NSLog("smaltino: the test's photos just taken were not taken out: \(error.localizedDescription)")
                return
            }
        }
        UserDefaults.standard.removeObject(forKey: key)
    }
}
#endif
