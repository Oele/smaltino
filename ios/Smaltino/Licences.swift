import SwiftUI

extension ProjectSite {
    /// What the project does with what it learns of its users.
    static let privacy = URL(string: "https://smaltino.org/privacy/")!
    /// The source code, with the full texts of the licences (NOTICE, and each part's own).
    static let source = URL(string: "https://github.com/Oele/smaltino")!
}

/// What the app holds that others made, with the licence each part comes under: made when the
/// app is built (scripts/licences.py, from the lists the build itself goes by: the core's
/// crates, the Swift packages, the fonts, emoji and pictures), and kept in the app as
/// licences.json.
struct Licences: Decodable {
    struct Part: Decodable, Hashable {
        let name: String
        let version: String
        let licence: String
    }

    let core: [Part]
    let libraries: [Part]
    let material: [Part]

    /// What this build holds; nil where it was built without the list.
    static let shipped: Licences? = {
        guard let url = Bundle.main.url(forResource: "licences", withExtension: "json"),
              let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(Licences.self, from: data)
    }()
}

/// The open-source licences, from the settings' page About and help, as Element X has them in its
/// settings: that the app is open source and under which licence, the way to its source code,
/// and every part of others' with its version and licence, a group at a time. As on Android
/// and the web.
struct LicencesView: View {
    private let shipped = Licences.shipped

    var body: some View {
        List {
            Group {
                Section {
                    Text(t("Smaltino is open source, under the Apache License 2.0. It is built with the work of others: what the app holds of it is listed here, each part with the licence it comes under. Their full texts come with the source code."))
                        .font(.bodyMedium)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("licences-intro")
                    LinkFact(t("Source code"), "github.com/Oele/smaltino", symbol: "chevron.left.forwardslash.chevron.right",
                             to: ProjectSite.source)
                        .accessibilityIdentifier("licences-source")
                }
                if let shipped {
                    group(t("The core (Rust)"), shipped.core, id: "licences-core")
                    group(t("Libraries of the app"), shipped.libraries, id: "licences-libraries")
                    group(t("Fonts, emoji and pictures"), shipped.material, id: "licences-material")
                }
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(t("Open-source licences"))
        .navigationBarTitleDisplayMode(.inline)
    }

    /// One group of parts under its header: each its name, with its version and licence under it.
    private func group(_ title: String, _ parts: [Licences.Part], id: String) -> some View {
        Section {
            ForEach(parts, id: \.self) { part in
                ListRow(part.name, supporting: part.version.isEmpty ? part.licence : "\(part.version) · \(part.licence)",
                        highlight: .card, wrap: true)
                    .accessibilityIdentifier("licence-\(part.name)")
            }
        } header: {
            SectionHeader(title, tone: .primary, inCards: true).accessibilityIdentifier(id)
        }
    }
}
