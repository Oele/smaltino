import SwiftUI

/// What a corrected message said before: as it was sent, then each correction, with when.
/// A page of a navigation stack, which whoever shows it gives a way out. As on Android
/// (ui/MessageActions.kt).
struct EarlierVersions: View {
    let versions: [MessageVersion]

    var body: some View {
        List {
            ForEach(Array(versions.enumerated()), id: \.offset) { index, version in
                let time = Self.when(version.timestamp)
                VStack(alignment: .leading, spacing: Space.xxs) {
                    Text(index == 0 ? t("Sent {time}", ["time": time]) : t("Corrected {time}", ["time": time]))
                        .font(.bodySmall)
                        .foregroundStyle(Theme.onSurfaceVariant)
                    Text(version.text)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("version")
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(t("Earlier versions"))
        .navigationBarTitleDisplayMode(.inline)
        .accessibilityIdentifier("versions")
    }

    /// A day and a time in full, in the language chosen: when a version was written.
    private static func when(_ timestamp: UInt64) -> String {
        date(timestamp).formatted(Date.FormatStyle(date: .abbreviated, time: .shortened).locale(Locale(identifier: Language.current)))
    }
}
