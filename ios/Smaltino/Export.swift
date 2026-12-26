import SwiftUI
import UniformTypeIdentifiers

// Exporting a conversation, from its start or over the days the user chooses: as text,
// written here in the user's language and time, or as JSON as the core describes messages;
// saved where the user says, in the system's own "save" page. As on Android (ui/Export.kt)
// and the web.

/// A moment as it is written in an export: date and time of day, here.
private func stamp(_ when: Date) -> String {
    let parts = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: when)
    return String(format: "%04d-%02d-%02d %02d:%02d", locale: Locale(identifier: "en_US_POSIX"),
                  parts.year ?? 0, parts.month ?? 0, parts.day ?? 0, parts.hour ?? 0, parts.minute ?? 0)
}

/// A place in degrees, as an export names it.
private func degrees(_ place: Place) -> String {
    let posix = Locale(identifier: "en_US_POSIX")
    let latitude = String(format: "%.5f° %@", locale: posix, abs(place.latitude), place.latitude < 0 ? "S" : "N")
    let longitude = String(format: "%.5f° %@", locale: posix, abs(place.longitude), place.longitude < 0 ? "W" : "E")
    return "\(latitude), \(longitude)"
}

/// A file, by what it is and its name.
private func bracketed(_ file: EventBody) -> String? {
    guard case let .media(kind, _, _, filename, _, _, _, _, _, _, _, voice, _) = file else { return nil }
    let called = voice ? t("Voice message") : kind == .image ? t("Picture") : kind == .video ? t("Video")
        : kind == .audio ? t("Sound") : t("File")
    return "[\(called): \(filename)]"
}

/// What an event says, in a line of text; nothing for what is not shown in a conversation.
private func line(_ event: ExportedEvent, _ name: String) -> String? {
    switch event.body {
    case let .text(text, _), let .notice(text, _): return "\(name): \(text)"
    case let .emote(text, _): return "* \(name) \(text)"
    case let .media(_, text, _, filename, _, _, _, _, _, _, _, _, _):
        let words = !text.isEmpty && text != filename ? " \(text)" : ""
        return "\(name): \(bracketed(event.body) ?? "")\(words)"
    case let .gallery(text, _, files):
        return "\(name): " + (files.compactMap(bracketed) + [text]).filter { !$0.isEmpty }.joined(separator: " ")
    case let .location(_, place, description, senderWasThere):
        let what = description ?? (senderWasThere ? t("Location") : t("Place"))
        return "\(name): [\(what)]" + (place.map { " " + degrees($0) } ?? "")
    case let .liveLocation(place, _, _, _, _):
        return "\(name): [\(t("Live location"))]" + (place.map { " " + degrees($0) } ?? "")
    case let .poll(question, answers, _, _, _):
        return "\(name): [\(t("Poll: {question}", ["question": question]))] " + answers.map(\.text).joined(separator: " / ")
    case .redacted: return "\(name): [\(t("Message deleted"))]"
    case .unableToDecrypt: return "\(name): [\(t("Not readable on this device"))]"
    case .unsupported: return nil
    default: return narration(event.body, sender: name).map { "— \($0)" }
    }
}

/// A conversation as text: a line on top, then each event with when and who.
func exportText(roomName: String, events: [ExportedEvent], now: Date = .now) -> String {
    var text = t("{room}, exported by Smaltino on {time}", ["room": roomName, "time": stamp(now)]) + "\n\n"
    for event in events {
        guard let words = line(event, event.senderName ?? localpart(event.sender)) else { continue }
        // An answer in a thread is set apart; what was changed says so.
        text += "[\(stamp(date(event.timestamp)))] \(event.inThread ? "↳ " : "")\(words)\(event.edited ? " " + t("(edited)") : "")\n"
    }
    return text
}

/// A name for the file: the room's name and the day, without what file names may not hold.
private func fileName(_ roomName: String) -> String {
    let safe = roomName.replacing(/[\\\/:*?"<>|\x00-\x1f]+/, with: " ").trimmed
    return "\(safe.isEmpty ? t("Conversation") : safe) \(stamp(.now).prefix(10))"
}

/// What was exported, as the file it is saved as.
private struct Exported: FileDocument {
    static let readableContentTypes: [UTType] = [.plainText, .json]
    let contents: String

    init(contents: String) { self.contents = contents }

    init(configuration: ReadConfiguration) throws {
        contents = String(decoding: configuration.file.regularFileContents ?? Data(), as: UTF8.self)
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(contents.utf8))
    }
}

private final class ProgressHeard: ExportListener, @unchecked Sendable {
    private let heard: @Sendable (ExportProgress) -> Void
    init(_ heard: @escaping @Sendable (ExportProgress) -> Void) { self.heard = heard }
    func onProgress(progress: ExportProgress) { heard(progress) }
}

/// How far an export has come, told by the core as it gathers.
@Observable @MainActor
private final class Gathering {
    /// What the core said last (before it says anything: none gathered, and no telling how
    /// far); nil while nothing is being exported.
    var progress: ExportProgress?
}

/// A day as the progress names it: "3 Mar 2024", in the app's language.
private func day(_ timestamp: UInt64) -> String {
    date(timestamp).formatted(Date.FormatStyle(date: .abbreviated, time: .omitted).locale(Locale(identifier: Language.current)))
}

/// Exporting a room's conversation: which form, and everything or the days chosen, then
/// gathered while this says how far it is, and then where to save it.
struct ExportView: View {
    let session: Session
    let roomId: String
    let roomName: String
    @Environment(\.dismiss) private var dismiss
    @State private var json = false
    /// Whether only the days from `first` to `last` are exported, rather than all of it.
    @State private var some = false
    @State private var first = Calendar.current.date(byAdding: .month, value: -1, to: .now) ?? .now
    @State private var last = Date.now
    @State private var gathering = Gathering()
    @State private var problem: String?
    /// What was gathered, ready to be saved.
    @State private var contents: String?
    @State private var saving = false

    #if DEBUG
    /// For the tests: what was exported is shown here, in place of being saved.
    private static let shown = ProcessInfo.processInfo.arguments.contains("--show-exports")
    #else
    private static let shown = false
    #endif

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    ChoiceRow(label: t("Text, to read"), chosen: !json, id: "export-text") { json = false }
                    ChoiceRow(label: t("JSON, for programs"), chosen: json, id: "export-json") { json = true }
                } footer: {
                    Text(t("Everything from the start of this conversation that this device can read, saved as a file. Pictures and other files are named, not included."))
                        .formNote()
                }
                .disabled(gathering.progress != nil)
                .raised()
                Section {
                    ChoiceRow(label: t("All of it"), chosen: !some, id: "export-period-all") { some = false }
                    ChoiceRow(label: t("Only a period"), chosen: some, id: "export-period-some") { some = true }
                    if some {
                        // (Up to today, as on the web and Android: nothing was said after it.
                        // The wrong way round is said under them, and stops the export.)
                        DateField(t("First day"), date: $first, in: Date.distantPast...Date.now, id: "export-first-day")
                        DateField(t("Last day"), date: $last, in: Date.distantPast...Date.now, id: "export-last-day")
                    }
                } header: {
                    SettingsHeader(t("Period"), id: "period-head")
                } footer: {
                    if backwards {
                        ErrorText(t("The first day comes after the last."), kind: .field, id: "export-period-problem")
                    }
                }
                .disabled(gathering.progress != nil)
                .raised()
                if let progress = gathering.progress {
                    // (One row: the words belong to the bar.)
                    VStack(alignment: .leading, spacing: Space.s) {
                        if let done = progress.done {
                            let percent = "\(Int((done * 100).rounded(.down)))%" // (never 100% before it is done)
                            HStack(spacing: Space.m) {
                                ProgressView(value: done)
                                    .accessibilityLabel(t("Export conversation"))
                                    .accessibilityValue(Text(verbatim: percent))
                                    .accessibilityIdentifier("export-progress")
                                // (The bar says it to those who hear it.)
                                Text(verbatim: percent).monospacedDigit().foregroundStyle(Theme.onSurfaceVariant).accessibilityHidden(true)
                            }
                        } else {
                            // How far is not known (yet): only that it goes on.
                            ProgressView()
                                .accessibilityLabel(t("Export conversation"))
                                .accessibilityIdentifier("export-progress")
                        }
                        Text(progress.reached.map { t("Gathered {n} events, back to {date}…", ["n": progress.gathered, "date": day($0)]) }
                            ?? t("Gathered {n} events…", ["n": progress.gathered]))
                            .foregroundStyle(Theme.onSurfaceVariant)
                            .accessibilityIdentifier("export-gathered")
                    }
                    .padding(.vertical, Space.xs)
                    .raised()
                }
                if let problem {
                    ErrorText(problem, id: "export-problem").raised()
                }
                if Self.shown, let contents {
                    Text(contents).font(.bodySmall.monospaced()).accessibilityIdentifier("exported").raised()
                }
            }
            .surfaces()
            .navigationTitle(t("Export conversation"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }.onGlass().accessibilityIdentifier("cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Export"), action: export)
                        .disabled(gathering.progress != nil || backwards)
                        .onGlass()
                        .accessibilityIdentifier("export-go")
                }
            }
            .fileExporter(isPresented: $saving, document: Exported(contents: contents ?? ""),
                          contentType: json ? .json : .plainText, defaultFilename: fileName(roomName)) { result in
                switch result {
                case .success: dismiss()
                case let .failure(error): problem = error.localizedDescription
                }
            }
            // The system's page is gone, saved or not: the form is as it was.
            .onChange(of: saving) { if !saving { gathering.progress = nil } }
        }
    }

    /// Whether the days chosen run backwards, which holds nothing to export.
    private var backwards: Bool {
        some && Calendar.current.startOfDay(for: first) > Calendar.current.startOfDay(for: last)
    }

    /// What to export, as the core takes it: everything; or from the start of the first day
    /// to the last moment of the last, here.
    private var period: ExportPeriod {
        guard some else { return ExportPeriod(from: nil, until: nil) }
        let calendar = Calendar.current
        let start = calendar.startOfDay(for: first)
        // (The next day's start: a day of 23 or 25 hours where the clocks change.)
        let after = calendar.date(byAdding: .day, value: 1, to: calendar.startOfDay(for: last)) ?? last
        return ExportPeriod(from: UInt64(max(0, start.timeIntervalSince1970 * 1000)),
                            until: UInt64(max(1, after.timeIntervalSince1970 * 1000)) - 1)
    }

    /// Gathers what was chosen, and then asks where to save it.
    private func export() {
        gathering.progress = ExportProgress(gathered: 0, reached: nil, done: nil)
        problem = nil
        contents = nil
        let asJson = json
        let period = period
        let gathering = gathering
        Task {
            do {
                let told = ProgressHeard { [weak gathering] progress in
                    onMain { if gathering?.progress != nil { gathering?.progress = progress } }
                }
                contents = asJson
                    ? try await session.client.exportRoomJson(roomId: roomId, period: period, listener: told)
                    : exportText(roomName: roomName, events: try await session.client.exportRoom(roomId: roomId, period: period, listener: told))
                if Self.shown {
                    gathering.progress = nil
                } else {
                    saving = true
                }
            } catch {
                problem = said(error)
                gathering.progress = nil
            }
        }
    }
}
