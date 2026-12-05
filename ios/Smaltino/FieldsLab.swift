import SwiftUI

/// For the tests (FieldsLookTests), started with `--fields-lab` in a build for testing: the
/// fields and searches (Fields.swift) of each kind and state, over everything else, as
/// Android's FieldsTest draws them without a server. Light, dark or black as the settings
/// would have it (`-brightness dark` among the launch arguments). "lab-wrong" gives one field
/// an error and takes it away again. With `--choices-lab`, the chips (Choices.swift) of each
/// kind, chosen and not, and a segmented choice. Started otherwise, and in every build that is
/// not for testing: nothing.
struct FieldsLabForTests: ViewModifier {
    func body(content: Content) -> some View {
        #if DEBUG
        let arguments = ProcessInfo.processInfo.arguments
        if arguments.contains("--fields-lab") {
            content.overlay { FieldsLab() }
        } else if arguments.contains("--choices-lab") {
            content.overlay { ChoicesLab() }
        } else {
            content
        }
        #else
        content
        #endif
    }
}

#if DEBUG
private struct FieldsLab: View {
    @State private var sought = ""
    @State private var soughtEmoji = ""
    @State private var server = ""
    @State private var password = ""
    @State private var why = "the kiln is full"
    @State private var wrong = false
    /// Eight of ten: the count shows from 80% of the limit.
    @State private var counted = "12345678"
    @State private var code = ""
    @State private var key = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                SearchField(t("Search"), text: $sought, id: "lab-search")
                SearchField(t("Search emoji"), text: $soughtEmoji, id: "lab-search-compact", size: .compact)
                Field(t("Server"), text: $server, prompt: "example.org", id: "lab-words",
                      supporting: "Words of help under the field.", keyboard: .URL, asTyped: true)
                Field(t("Password"), text: $password, id: "lab-password", kind: .password)
                Field(t("Why (optional)"), text: $why, id: "lab-error",
                      error: wrong ? "That is not a reason the server takes." : nil, errorId: "lab-error-words")
                Field(t("Status"), text: $counted, id: "lab-count", limit: 10)
                Field(t("Code"), text: $code, id: "lab-code", kind: .code(digits: 4, hidden: false))
                    .frame(maxWidth: 280)
                Field(t("Recovery key"), text: $key, prompt: "EsTc 5oNy …", id: "lab-lines", kind: .lines(3, monospaced: true))
            }
            .padding(Space.l)
        }
        .safeAreaInset(edge: .top) {
            Button {
                wrong.toggle()
            } label: {
                Text(verbatim: "Wrong")
            }
            .accessibilityIdentifier("lab-wrong")
        }
        .background(Palette.page)
    }
}

/// The chips of each kind, as the settings, the list and the search have them: two choices of
/// which one is chosen (a touch chooses the other), a filter that opens its menu and one that
/// narrows down, a keyword of one's own that a touch takes out, a suggestion, a chip that
/// cannot be touched, and a segmented choice.
private struct ChoicesLab: View {
    @State private var chosen = "all"
    @State private var period: String?
    @State private var keywords = ["kiln"]
    @State private var taken = ""
    @State private var lasting = 15

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.xl) {
                Flow(spacing: Space.s) {
                    Chip(t("All messages"), chosen: chosen == "all") { chosen = "all" }
                        .accessibilityIdentifier("lab-chip-all")
                    Chip(t("Mentions and keywords"), chosen: chosen == "mentions") { chosen = "mentions" }
                        .accessibilityIdentifier("lab-chip-mentions")
                }
                HStack(spacing: Space.s) {
                    Chip(filter: period ?? t("Any time"), chosen: period != nil, menu: {
                        Button(t("Any time")) { period = nil }.accessibilityIdentifier("lab-any-time")
                        Button(t("Last 7 days")) { period = t("Last 7 days") }.accessibilityIdentifier("lab-last-week")
                    })
                    .accessibilityIdentifier("lab-filter")
                    Chip(t("From anyone"), kind: .filter, chosen: true) {}
                        .accessibilityIdentifier("lab-filter-chosen")
                }
                Flow(spacing: Space.s) {
                    ForEach(keywords, id: \.self) { keyword in
                        Chip(keyword, kind: .input) { keywords.removeAll { $0 == keyword } }
                            .accessibilityIdentifier("lab-input")
                    }
                    Chip("At the kiln", kind: .suggestion) { taken = "At the kiln" }
                        .accessibilityIdentifier("lab-suggestion")
                    Chip("Nederlands", chosen: false) {}
                        .disabled(true)
                        .accessibilityIdentifier("lab-chip-off")
                }
                Text(verbatim: taken).accessibilityIdentifier("lab-taken")
                Picker(t("For how long"), selection: $lasting) {
                    ForEach([15, 60, 480], id: \.self) { Text(verbatim: "\($0)").tag($0) }
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("lab-segments")
            }
            .padding(Space.l)
            .padding(.top, Space.xxl)
        }
        .background(Palette.page)
    }
}
#endif
