import Observation
import SwiftUI
import UIKit

// Developer mode, as Element has its /devtools: read-only. With it on,
// what can be done with a message offers "View source", and a room's info "Developer tools":
// what a message and a room are made of, as JSON, to read and to copy. What each holds is the
// core's to say (sources.rs); the same on the web (Sources.tsx) and Android (ui/Sources.kt),
// in the same words.

/// Whether developer mode is on: kept on this device, off unless switched on in the settings.
@Observable
final class DeveloperMode: @unchecked Sendable {
    static let shared = DeveloperMode()

    private(set) var on: Bool

    private static let key = "developer-mode"

    private init() {
        on = UserDefaults.standard.bool(forKey: Self.key)
    }

    func choose(_ on: Bool) {
        self.on = on
        UserDefaults.standard.set(on, forKey: Self.key)
    }
}

/// In the settings: the switch for developer mode, with what it adds. A part of its own.
struct DeveloperSetting: View {
    var body: some View {
        let mode = DeveloperMode.shared
        Section {
            Setting(t("Developer mode"),
                    t("Adds View source to what can be done with a message, and Developer tools to a room's info: the events as the server sent them, to read and to copy. Nothing is changed there."),
                    on: mode.on, id: "developer-mode") { mode.choose($0) }
        }
    }
}

/// A block of JSON as it came: in letters of one width, its lines kept and broken at the
/// block's edge, selectable, on a ground of its own; what it is and the way to copy it over
/// it. Known to tests as `id` (its words as "`id`-json", its button as "`id`-copy").
struct SourceBlock: View {
    let label: String?
    let json: String
    let id: String

    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            HStack(spacing: Space.s) {
                if let label {
                    Text(label)
                        .font(.titleSmall)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .accessibilityAddTraits(.isHeader)
                }
                Spacer(minLength: 0)
                Button {
                    UIPasteboard.general.string = json
                    copied = true
                } label: {
                    Label(copied ? t("Copied") : t("Copy"), systemImage: "doc.on.doc")
                }
                .buttonStyle(.borderless)
                .accessibilityIdentifier("\(id)-copy")
            }
            Text(json)
                .font(.bodySmall)
                .monospaced()
                .foregroundStyle(Theme.onSurface)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(Space.m)
                .background(Theme.surfaceContainerHighest, in: RoundedRectangle(cornerRadius: Radius.s))
                .accessibilityIdentifier("\(id)-json")
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(id)
    }
}

/// A message's source, from "View source" among what can be done with it: its event ID, who
/// sent it and the room's ID (each a fact, to read and to copy), then the event as the server
/// sent it, and for an encrypted one that this device could read, the event as decrypted.
struct EventSourcePage: View {
    let source: EventSource

    var body: some View {
        List {
            Section {
                Fact(t("Event ID"), source.eventId).accessibilityIdentifier("source-event-id")
                Fact(t("Sender"), source.sender).accessibilityIdentifier("source-sender")
                Fact(t("Room ID"), source.roomId).accessibilityIdentifier("source-room-id")
            }
            .raised()
            Section {
                SourceBlock(label: t("As the server sent it"), json: source.original, id: "source-original")
            }
            .raised()
            if let decrypted = source.decrypted {
                Section {
                    SourceBlock(label: t("Decrypted"), json: decrypted, id: "source-decrypted")
                }
                .raised()
            }
        }
        .surfaces()
        .navigationTitle(t("View source"))
        .navigationBarTitleDisplayMode(.inline)
        .accessibilityIdentifier("event-source")
    }
}

/// One piece of state or of account data, opened: what it is, and all of it.
struct OpenedSource: Hashable, Identifiable {
    let title: String
    let subtitle: String?
    let json: String
    var id: String { "\(title)\u{0}\(subtitle ?? "")" }
}

/// One piece of state or account data by itself: its kind as the title, its state key over
/// its JSON where it has one.
struct SourcePage: View {
    let opened: OpenedSource

    var body: some View {
        List {
            if let subtitle = opened.subtitle {
                Section {
                    Fact(t("State key"), subtitle).accessibilityIdentifier("source-key")
                }
                .raised()
            }
            Section {
                SourceBlock(label: nil, json: opened.json, id: "source-json")
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(opened.title)
        .navigationBarTitleDisplayMode(.inline)
        .accessibilityIdentifier("source-opened")
    }
}

/// The events of one kind of state, by state key, each leading to its JSON.
struct StateKeysPage: View {
    let kind: StateKind

    @State private var opened: OpenedSource?

    var body: some View {
        List {
            Section {
                ForEach(kind.events, id: \.stateKey) { one in
                    ListRow(one.stateKey.isEmpty ? " " : one.stateKey, trailing: .chevron(), density: .oneLine, highlight: .card) {
                        opened = OpenedSource(title: one.eventType, subtitle: one.stateKey, json: one.json)
                    }
                    .accessibilityIdentifier("state-key")
                }
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(kind.type)
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(item: $opened) { SourcePage(opened: $0) }
    }
}

/// The state events of one kind.
struct StateKind: Hashable, Identifiable {
    let type: String
    let events: [StateSource]
    var id: String { type }

    static func == (one: StateKind, other: StateKind) -> Bool { one.type == other.type }
    func hash(into hasher: inout Hasher) { hasher.combine(type) }
}

/// The room's developer tools, a page behind its info: its ID, version and creator; its state,
/// by kind (a kind with several events leads to the list of their state keys first), and the
/// account data, the room's and the account's, by kind; each leads to its JSON. Asked for once
/// as the page opens (the state of the server, the account data as sync brought it), and again
/// by "Try again" after a failure.
struct RoomDeveloperTools: View {
    let session: Session
    let roomId: String

    @State private var sources: RoomSources?
    @State private var problem: String?
    @State private var kind: StateKind?
    @State private var opened: OpenedSource?

    var body: some View {
        List {
            if let problem {
                ErrorText(problem, id: "developer-problem") { Task { await load() } }
                    .stateInset()
                    .listRowSeparator(.hidden)
            }
            if let sources {
                Section {
                    Fact(t("Room ID"), sources.roomId).accessibilityIdentifier("room-id")
                    Fact(t("Room version"), sources.version).accessibilityIdentifier("room-version")
                    Fact(t("Creator"), sources.creator ?? t("None")).accessibilityIdentifier("room-creator")
                }
                .raised()
                Section {
                    ForEach(kinds(sources.state)) { kind in
                        let single = kind.events.count == 1 ? kind.events[0] : nil
                        let supporting: String? = if let single {
                            single.stateKey.isEmpty ? nil : single.stateKey
                        } else {
                            t("{n} events", ["n": kind.events.count])
                        }
                        ListRow(kind.type, supporting: supporting, trailing: .chevron(), highlight: .card) {
                            if let single {
                                opened = OpenedSource(title: single.eventType, subtitle: single.stateKey.isEmpty ? nil : single.stateKey, json: single.json)
                            } else {
                                self.kind = kind
                            }
                        }
                        .accessibilityIdentifier("state-\(kind.type)")
                    }
                } header: {
                    SectionHeader(t("Room state"), count: sources.state.count, inCards: true)
                }
                .raised()
                accountData(t("Account data in this room"), sources.roomAccountData, id: "room")
                accountData(t("Account data"), sources.accountData, id: "account")
            } else if problem == nil {
                LoadingRows(shape: .twoLine, words: t("Loading…")).stateRow()
            }
        }
        .surfaces()
        .navigationTitle(t("Developer tools"))
        .navigationBarTitleDisplayMode(.inline)
        .accessibilityIdentifier("developer-tools")
        .navigationDestination(item: $kind) { StateKeysPage(kind: $0) }
        .navigationDestination(item: $opened) { SourcePage(opened: $0) }
        .task { await load() }
    }

    /// The account data of one kind of place, under its header, by kind; "None" where there is none.
    private func accountData(_ title: String, _ data: [AccountDataSource], id: String) -> some View {
        Section {
            if data.isEmpty {
                ListRow(t("None"), density: .oneLine, highlight: .card)
            }
            ForEach(data, id: \.eventType) { one in
                ListRow(one.eventType, trailing: .chevron(), density: .oneLine, highlight: .card) {
                    opened = OpenedSource(title: one.eventType, subtitle: nil, json: one.json)
                }
                .accessibilityIdentifier("\(id)-data-\(one.eventType)")
            }
        } header: {
            SectionHeader(title, count: data.count, inCards: true)
        }
        .raised()
    }

    /// The state by kind, in the order the core gives it (by kind, then by state key).
    private func kinds(_ state: [StateSource]) -> [StateKind] {
        var order: [String] = []
        var events: [String: [StateSource]] = [:]
        for one in state {
            if events[one.eventType] == nil { order.append(one.eventType) }
            events[one.eventType, default: []].append(one)
        }
        return order.map { StateKind(type: $0, events: events[$0] ?? []) }
    }

    private func load() async {
        problem = nil
        do {
            sources = try await session.client.roomSources(roomId: roomId)
        } catch {
            guard !Task.isCancelled else { return }
            problem = said(error)
        }
    }
}
