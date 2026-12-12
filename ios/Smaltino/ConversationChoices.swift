import Observation
import SwiftUI

/// What was chosen on this device about what a conversation shows besides words: whether
/// messages play their effects, whether links from encrypted rooms get previews, and
/// whether places sent in encrypted rooms are drawn on a map. Kept on this device, as on
/// Android (`Effects`, `Previews` and `Maps` in ui/) and the web; read by whatever draws,
/// which is drawn again when a choice changes.
@Observable
final class ConversationChoices: @unchecked Sendable {
    static let shared = ConversationChoices()

    /// Whether messages may play their effects (they do unless switched off).
    private(set) var effects: Bool
    /// Whether links from encrypted rooms may be shown to the homeserver, for their previews.
    private(set) var previewsSealed: Bool
    /// Whether places sent in encrypted rooms are drawn on a map, which shows whoever
    /// draws the map roughly where they are.
    private(set) var mapsSealed: Bool

    private static let effectsKey = "effects"
    private static let previewsKey = "previews-sealed"
    private static let mapsKey = "maps-sealed"

    private init() {
        let kept = UserDefaults.standard
        effects = kept.object(forKey: Self.effectsKey) as? Bool ?? true
        previewsSealed = kept.bool(forKey: Self.previewsKey)
        mapsSealed = kept.bool(forKey: Self.mapsKey)
    }

    func playEffects(_ on: Bool) {
        effects = on
        UserDefaults.standard.set(on, forKey: Self.effectsKey)
    }

    func previewSealed(_ allowed: Bool) {
        previewsSealed = allowed
        UserDefaults.standard.set(allowed, forKey: Self.previewsKey)
    }

    func mapSealed(_ allowed: Bool) {
        mapsSealed = allowed
        UserDefaults.standard.set(allowed, forKey: Self.mapsKey)
    }
}

/// In the settings: whether links from encrypted rooms get previews too (the homeserver
/// fetches the page of a preview and so learns the link, which in an encrypted room it
/// otherwise would not), and whether places sent there are drawn on a map (Apple, which
/// draws the map, then learns roughly where they are). With Android's words (ui/Account.kt,
/// `LinkPreviews` and `MapsInEncrypted`), but for who draws the map.
struct SealedRoomSettings: View {
    var body: some View {
        let choices = ConversationChoices.shared
        Section {
            Setting(t("Link previews in encrypted rooms"),
                    choices.previewsSealed
                        ? t("On: your homeserver fetches the page of every link, also from encrypted rooms, and so learns those links.")
                        : t("Off: your homeserver is not asked about links in encrypted rooms, and does not learn them; a preview their sender sent along still shows. Other rooms always have previews."),
                    on: choices.previewsSealed, id: "previews") { choices.previewSealed($0) }
            Setting(t("Maps in encrypted rooms"),
                    choices.mapsSealed
                        ? t("On: a place sent in an encrypted room is shown on a map. Apple, which draws the map, then learns roughly where it is.")
                        : t("Off: a place sent in an encrypted room is shown in words, with a way to open it on a map. Other rooms always show the map."),
                    on: choices.mapsSealed, id: "maps") { choices.mapSealed($0) }
        }
    }
}

/// In the settings: whether messages may play their effects (confetti and the like) over
/// the conversation. As on Android (ui/Account.kt, `EffectsSetting`).
struct EffectsSetting: View {
    var body: some View {
        let choices = ConversationChoices.shared
        Section {
            Setting(t("Effects"),
                    t("A message with 🎉, 🎆, ❄️, 💝, 🎈 or 🫧 plays confetti, fireworks, snow, hearts, balloons or bubbles over the conversation as it arrives. Also with /confetti, /fireworks, /snow, /hearts, /balloons and /bubbles. Never where the device asks for less motion."),
                    on: choices.effects, id: "effects") { choices.playEffects($0) }
        }
    }
}
