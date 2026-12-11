import SwiftUI

// A table in a message as the web draws it (styles.css, `.formatted table`) and Android
// (Formatted.kt, `TableGrid`): a grid of its cells, each column as wide as its widest cell,
// a thin line of the conversation's outline-variant around every cell (as thin as Material's
// dividers), and room in a cell of Space.xxs over and under its words and Space.s either
// side of them. A heading's words are bold and stand in the middle unless their writer
// aligned them, as in a browser; every cell's words stand as their writer aligned them, in
// the middle of their row's height. A cell's words are drawn as the message's other words
// are (`MessageWords`): code, links and mentions in them as anywhere. Until 3 December 2026
// iOS wrote a table out as lines, its cells set apart by a dot.
//
// A table wider than the message is not squeezed into it: it scrolls sideways inside the
// message. No cell is wider than the message, so that each of its lines is seen whole: a
// long cell's words break there.
//
// Read out as its words, row by row, its cells apart by commas and its rows by semicolons,
// as one part of the message's words (MessageWords.swift), which is read out whole: a
// message read out as one leaves out what is in a view that scrolls.

/// A table among the words of a message (`WordsPart.table`), drawn as a grid (see above).
/// `drawn` draws a cell's words.
struct MessageTableView<Cell: View>: View {
    let table: MessageTable
    let drawn: (AttributedString) -> Cell
    /// How wide the message lets the table be, once the table has been laid out in it where
    /// it scrolls: what a cell may be wide at most there (where it does not, the room it is
    /// offered says that).
    @State private var room: CGFloat?

    init(table: MessageTable, drawn: @escaping (AttributedString) -> Cell) {
        self.table = table
        self.drawn = drawn
    }

    /// The lines around the cells.
    private static var rule: CGFloat { 1 }

    var body: some View {
        // As wide as its columns where the message has room for that; else as wide as the
        // message, scrolling sideways. (In its scroll view either way, which then does not
        // scroll: one view at every width, rather than a ViewThatFits of the grid and of the
        // grid in a scroll view, which chooses again as what it measures changes, LargeText.swift,
        // `BesideOrUnder`.)
        AsWideAsItsContent {
            ScrollView(.horizontal, showsIndicators: false) {
                grid
            }
            .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { room = $0 }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(said))
    }

    /// The table's words as they are read out (see above): code's without the room at its ends.
    private var said: String {
        table.rows.map { row in
            row.map { cell in
                cell.words.runs.filter { $0[InlineCodeKey.self]?.edge != true }.map { String(cell.words[$0.range].characters) }.joined()
            }.joined(separator: ", ")
        }.joined(separator: "; ")
    }

    private var grid: some View {
        let cells = table.rows.flatMap { $0 }
        return TableLayout(shape: table.rows.map(\.count), room: room, rule: Self.rule) {
            ForEach(cells.indices, id: \.self) { index in
                let cell = cells[index]
                drawn(cell.words)
                    .multilineTextAlignment(cell.align)
                    .padding(.horizontal, Space.s)
                    .padding(.vertical, Space.xxs)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: Alignment(horizontal: across(cell.align), vertical: .center))
                    // The lines around it, in the room left between the cells: the same line
                    // of two cells is drawn by both, in the same place.
                    .background {
                        Rectangle().strokeBorder(InChat.outlineVariant, lineWidth: Self.rule).padding(-Self.rule)
                    }
            }
        }
    }

    private func across(_ align: TextAlignment) -> HorizontalAlignment {
        align == .center ? .center : align == .trailing ? .trailing : .leading
    }
}

/// A view as wide as it would be (a scroll view: as its content), where it is offered that
/// much room, else as wide as it is offered; and as high as it then is.
private struct AsWideAsItsContent: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let only = subviews.first else { return .zero }
        let width = min(only.sizeThatFits(.unspecified).width, proposal.width ?? .infinity)
        return CGSize(width: width, height: only.sizeThatFits(ProposedViewSize(width: width, height: nil)).height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

/// How a table's cells are laid out (see `MessageTableView`): row by row, in their columns,
/// `rule` apart and in from the edges, where the lines are drawn. A column is as wide as the
/// widest of its cells' words, or as a cell may be (`room`, or the room offered); a row as
/// high as its highest cell at its column's width. Each cell is given its place whole.
private struct TableLayout: Layout {
    /// How many cells each row has, in order.
    let shape: [Int]
    let room: CGFloat?
    let rule: CGFloat

    private func measured(_ proposal: ProposedViewSize, _ cells: Subviews) -> (widths: [CGFloat], heights: [CGFloat]) {
        let most = max(min(room ?? .infinity, proposal.width ?? .infinity) - 2 * rule, 1)
        var widths = [CGFloat](repeating: 0, count: shape.max() ?? 0)
        var n = 0
        for count in shape {
            for column in 0..<count {
                widths[column] = max(widths[column], min(ceil(cells[n].sizeThatFits(.unspecified).width), most))
                n += 1
            }
        }
        n = 0
        var heights: [CGFloat] = []
        for count in shape {
            var high: CGFloat = 0
            for column in 0..<count {
                high = max(high, ceil(cells[n].sizeThatFits(ProposedViewSize(width: widths[column], height: nil)).height))
                n += 1
            }
            heights.append(high)
        }
        return (widths, heights)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let (widths, heights) = measured(proposal, subviews)
        return CGSize(width: widths.reduce(0, +) + CGFloat(widths.count + 1) * rule,
                      height: heights.reduce(0, +) + CGFloat(heights.count + 1) * rule)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (widths, heights) = measured(proposal, subviews)
        var n = 0
        var y = bounds.minY + rule
        for (row, count) in shape.enumerated() {
            var x = bounds.minX + rule
            for column in 0..<count {
                subviews[n].place(at: CGPoint(x: x, y: y), anchor: .topLeading,
                                  proposal: ProposedViewSize(width: widths[column], height: heights[row]))
                x += widths[column] + rule
                n += 1
            }
            y += heights[row] + rule
        }
    }
}
