import SwiftUI

/// A day chosen in a form (the export's first and last day, the search's two days): a row that
/// is one button, its name at the start and, at its end, the day as the app's language writes it
/// ("Dec 18, 2026") on a capsule; a touch anywhere on it opens iOS's calendar in a popover beside
/// the capsule. The calendar stays open as a day is chosen in it, as iOS's own does, and closes
/// with a touch beside it.
///
/// In place of iOS's compact date picker, which opens the same calendar but writes the day in
/// its field in the calendar's accent while the calendar is open. One accent could not serve
/// both: the theme's own, light by night, is too light for the white iOS writes over today
/// chosen in the calendar (1.7:1 on the gold), and the accent that holds that white
/// (`Palette.accentUnderWhite`) too dark for the field's words on the field's ground by night
/// (1.9-3.0:1). Here the field's words are always the words' colour, on a faint fill of that
/// colour (a little stronger while the calendar is open), and the calendar has the accent that
/// keeps its days readable (`calendarAccent(holding:)`, Palette.swift).
///
/// To VoiceOver one button: its name, the day as its value, and that it opens a calendar, whose
/// days are iOS's own. (The name is in the button: a name beside it, hidden from VoiceOver,
/// was still there in a form's row, heard a second time.) At the accessibility sizes of text the
/// day stands under its name, and the calendar comes as a sheet with Done, where it has the
/// room to grow. The tests know the row as `id` and Done as `<id>-done`.
struct DateField: View {
    let label: String
    @Binding var date: Date
    /// The days that can be chosen, if not all.
    var range: ClosedRange<Date>?
    let id: String
    @State private var open = false
    /// Where the capsule stands in the row (`space`): the popover points at it.
    @State private var capsule = CGRect.zero
    @Environment(\.dynamicTypeSize) private var typeSize

    /// The row's own space, in which the capsule is found.
    private static let space = "date-field"

    /// How wide the calendar stands in its popover, as iOS's compact picker has it: a popover
    /// asks its content how wide it would be by itself, and iOS's calendar says next to
    /// nothing (one column of days, 44 wide, was all that showed).
    static let calendarWidth: CGFloat = 320

    init(_ label: String, date: Binding<Date>, in range: ClosedRange<Date>? = nil, id: String) {
        self.label = label
        _date = date
        self.range = range
        self.id = id
    }

    /// The day as the field writes it and VoiceOver says it: in the app's language, as the
    /// rest of the app writes a day, not the device's.
    private var shown: String {
        date.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted).locale(Locale(identifier: Language.current)))
    }

    var body: some View {
        let large = typeSize.isAccessibilitySize
        let layout = large
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: Space.s))
            : AnyLayout(HStackLayout(spacing: Space.m))
        Button { open = true } label: {
            layout {
                Text(label)
                    .font(.bodyLarge)
                    .foregroundStyle(Theme.onSurface)
                    .multilineTextAlignment(.leading)
                if !large { Spacer(minLength: 0) }
                Text(shown)
                    .font(.bodyLarge)
                    .foregroundStyle(Theme.onSurface)
                    .multilineTextAlignment(.leading)
                    .padding(.horizontal, Space.m)
                    .padding(.vertical, Space.s)
                    .background(Capsule().fill(Self.ground(open: open)))
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Self.space)) } action: { capsule = $0 }
            }
            .contentShape(Rectangle())
            .coordinateSpace(.named(Self.space))
        }
        .buttonStyle(.pressed)
        .motion(Motion.standard(Motion.short), value: open)
        .accessibilityLabel(label)
        .accessibilityValue(shown)
        .accessibilityHint(t("Opens a calendar"))
        .accessibilityIdentifier(id)
        // (Beside the capsule, where the day is.)
        .popover(isPresented: $open, attachmentAnchor: .rect(.rect(capsule))) { calendar(large: large) }
    }

    /// iOS's calendar of the day, with the accent that keeps the day chosen readable: in a
    /// popover beside the field (also on an iPhone, as iOS's compact picker opens it), or at
    /// the accessibility sizes of text in a sheet.
    @ViewBuilder private func calendar(large: Bool) -> some View {
        if large {
            NavigationStack {
                ScrollView {
                    days.padding(.horizontal, Space.l)
                }
                .surfaces()
                .navigationTitle(label)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("Done")) { open = false }.onGlass().accessibilityIdentifier("\(id)-done")
                    }
                }
            }
            .presentationCompactAdaptation(.sheet)
            .presentationDetents([.large])
        } else {
            days
                .frame(width: Self.calendarWidth)
                .fixedSize(horizontal: false, vertical: true)
                .padding(Space.s)
                .presentationCompactAdaptation(.popover)
                .presentationBackground(Theme.surfaceContainer)
        }
    }

    private var days: some View {
        Group {
            if let range {
                DatePicker(label, selection: $date, in: range, displayedComponents: .date)
            } else {
                DatePicker(label, selection: $date, displayedComponents: .date)
            }
        }
        .datePickerStyle(.graphical)
        // (Today readable while it is the day chosen: Palette.swift.)
        .calendarAccent(holding: date)
        .environment(\.locale, Locale(identifier: Language.current))
    }

    /// The capsule's ground: the words' colour over the row's ground, faintly (12%, Material's
    /// state layer), more so while its calendar is open (20%): a step lighter than the row by
    /// night and darker by day, whatever the row's ground is (iOS's sheet's rows by night,
    /// lighter than the theme's surface containers; black's; a known scheme's), as iOS's own
    /// fill of its compact picker is. (The words on it, measured in each look: LookTests.)
    static func ground(open: Bool) -> Color {
        Theme.onSurface.opacity(open ? 0.2 : 0.12)
    }
}
