import XCTest

// How the rows of a list are measured (ListRow.swift, SectionHeader.swift): by their frames,
// and where their pictures and words begin and their badges end, from a picture of the
// screen. To VoiceOver, and so to XCTest, a row is one thing (in a form, the whole of its
// card's row), so what is inside it is found by its colour. What was measured is written
// beside the pictures, in sizes.txt. For PeopleTests, RoomsLookTests and ActionsLookTests.

extension AppTest {
    /// Where the sheet whose bar is `bar` begins, and how much smaller than the screen it is
    /// drawn (iOS 26 draws a sheet that is half up so).
    func drawn(_ bar: XCUIElement) -> (edge: CGFloat, scale: CGFloat) {
        XCTAssertTrue(bar.waitForExistence(timeout: 15), "the sheet's bar")
        return (bar.frame.minX, bar.frame.width / app.windows.firstMatch.frame.width)
    }

    /// That `row` is `high` points high, to within one.
    func row(_ row: XCUIElement, high: CGFloat, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard there(row, what, file: file, line: line) else { return }
        let frame = row.frame
        note("\(what): \(frame.height) high, from \(frame.minX) to \(frame.maxX)")
        XCTAssertEqual(frame.height, high, accuracy: 1, "\(what) is \(frame.height) high", file: file, line: line)
    }

    /// That the picture of `colour` in `row` begins `at` points from the screen's edge (16:
    /// a list of its own; a field's start: in a form), to within a point and a half.
    func picture(in row: XCUIElement, of colour: Colour, at: CGFloat, _ what: String,
                 file: StaticString = #filePath, line: UInt = #line) {
        guard there(row, what, file: file, line: line) else { return }
        guard let begins = firstPixel(at: row.frame.midY, { colour.near($0) }) else {
            XCTFail("\(what): no such picture in the row", file: file, line: line)
            return
        }
        note("\(what): from \(begins), where \(at) was looked for")
        XCTAssertEqual(begins, at, accuracy: 1.5, "\(what) begins at \(begins), not \(at)", file: file, line: line)
    }

    /// That the first thing drawn in `row` (its picture, where it has one) begins `at` points
    /// from the screen's edge, to within a point and a half: for a picture of a colour not
    /// known beforehand (a room's, from its ID, whose light ground is near the list's own).
    /// Looked for along the row's middle (or `down` points from its top: a row of three lines
    /// has its picture at its top), from `from` on, as different from the ground there.
    func drawing(in row: XCUIElement, at: CGFloat, from: CGFloat? = nil, down: CGFloat? = nil, _ what: String,
                 file: StaticString = #filePath, line: UInt = #line) {
        guard there(row, what, file: file, line: line) else { return }
        let y = down.map { row.frame.minY + $0 } ?? row.frame.midY
        let start = from ?? row.frame.minX + 1
        let ground = pixel(at: CGPoint(x: start, y: y))
        guard let ground, let begins = firstPixel(at: y, from: start, { ground.differs($0) }) else {
            XCTFail("\(what): nothing drawn in the row", file: file, line: line)
            return
        }
        note("\(what): drawn from \(begins), where \(at) was looked for")
        XCTAssertEqual(begins, at, accuracy: 1.5, "\(what) begins at \(begins), not \(at)", file: file, line: line)
    }

    /// That the words in `row` (dark ink, past `past` points from the screen's edge, as its
    /// picture ends) begin `at` points from the screen's edge, to within two (a letter's own
    /// room before it). Of all its lines, the leftmost ink.
    func words(in row: XCUIElement, past: CGFloat, at: CGFloat, _ what: String,
               file: StaticString = #filePath, line: UInt = #line) {
        guard there(row, what, file: file, line: line) else { return }
        let frame = row.frame
        let lines = stride(from: frame.minY + 4, through: frame.maxY - 4, by: 1).map { $0 }
        let begins = ink(along: lines, from: past, to: frame.maxX - 90)
        note("\(what): words from \(begins ?? -1), where \(at) was looked for")
        XCTAssertEqual(begins ?? -1, at, accuracy: 2, "\(what): its words at \(begins ?? -1), not \(at)", file: file, line: line)
    }

    /// That a section's header has its words `at` points in from the edge (16; 44 where a
    /// chevron of 20 that folds it stands before them): where its first letter's ink
    /// begins, a little over the foot of its line. `heading` is the header, or what says
    /// `title` where it is not given.
    func header(_ title: String, _ heading: XCUIElement? = nil, at: CGFloat = 16,
                file: StaticString = #filePath, line: UInt = #line) {
        let heading = heading ?? app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", title)).firstMatch
        guard there(heading, title, file: file, line: line) else { return }
        // (Its words stand 4 points over its foot; a little higher, the foot of their
        // letters. Past where a chevron before them would be.)
        let foot = heading.frame.maxY - 9
        let begins = ink(along: [foot - 2, foot, foot + 1], from: at > 30 ? at - 6 : 0, to: heading.frame.maxX)
        note("header \(title): \(heading.frame.height) high, its words from \(begins ?? -1)")
        XCTAssertEqual(begins ?? -1, at, accuracy: 2, "\(title): its words at \(begins ?? -1)", file: file, line: line)
    }

    /// Whether `element` is there to be measured (waited for a moment); a failure where not.
    func there(_ element: XCUIElement, _ what: String, file: StaticString = #filePath, line: UInt = #line) -> Bool {
        if element.waitForExistence(timeout: 15) { return true }
        XCTFail("\(what): not there", file: file, line: line)
        return false
    }

    /// Where the last thing drawn along the lines `lines` ends, from the screen's edge: the
    /// furthest point not of the ground at the right end of the line. For badges and times
    /// that are to end in line.
    func lastDrawn(along lines: [CGFloat], before: CGFloat? = nil) -> CGFloat? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        var end: CGFloat?
        for y in lines {
            guard let pixels = line(of: image, at: y, scale: scale) else { continue }
            let last = min(image.width - 1, Int((before ?? CGFloat(image.width) / scale) * scale) - 2)
            let ground = pixels[last]
            for x in stride(from: last, through: 0, by: -1) where ground.differs(pixels[x]) {
                end = max(end ?? 0, CGFloat(x + 1) / scale)
                break
            }
        }
        return end
    }

    /// The leftmost dark ink (words) along `lines`, between `from` and `to` points from the
    /// screen's edge.
    func ink(along lines: [CGFloat], from: CGFloat, to: CGFloat) -> CGFloat? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        var begins: CGFloat?
        for y in lines {
            guard let pixels = line(of: image, at: y, scale: scale) else { continue }
            let range = max(0, Int(from * scale))..<min(image.width, Int(to * scale))
            if let x = range.first(where: { pixels[$0].dark }) { begins = min(begins ?? .infinity, CGFloat(x) / scale) }
        }
        return begins
    }

    /// The first point from `from` (from the screen's left edge), along the line `y` points
    /// from its top, whose colour `fits`.
    func firstPixel(at y: CGFloat, from: CGFloat = 0, _ fits: (Colour) -> Bool) -> CGFloat? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        guard let pixels = line(of: image, at: y, scale: scale) else { return nil }
        for x in max(0, Int(from * scale))..<image.width where fits(pixels[x]) {
            return CGFloat(x) / scale
        }
        return nil
    }

    /// Where dark ink (words, a drawing) stands along the band `rect` (in points from the
    /// screen's top left), from left to right: each run of it, from where it begins to where
    /// it ends, in points from the screen's edge; ink less than `gap` apart is one run (the
    /// letters and words of a line, the parts of a drawing). From one picture of the screen.
    /// Ink, not "other than the ground": on iOS 26 a sheet that is not all the way up is of
    /// glass, through which what is under it shows.
    func inkRuns(in rect: CGRect, gap: CGFloat = 6) -> [ClosedRange<CGFloat>] {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return [] }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let range = max(0, Int(rect.minX * scale))..<min(image.width, Int(rect.maxX * scale))
        var inked = Set<Int>()
        for y in stride(from: rect.minY, through: rect.maxY, by: 1) {
            guard let pixels = line(of: image, at: y, scale: scale) else { continue }
            for x in range where pixels[x].dark { inked.insert(x) }
        }
        var runs: [ClosedRange<Int>] = []
        for x in inked.sorted() {
            if let last = runs.last, CGFloat(x - last.upperBound) < gap * scale {
                runs[runs.count - 1] = last.lowerBound...x
            } else {
                runs.append(x...x)
            }
        }
        return runs.map { CGFloat($0.lowerBound) / scale...CGFloat($0.upperBound + 1) / scale }
    }

    /// Whether some point in `rect` (in points from the screen's top left) has a colour that
    /// `fits`. From one picture of the screen, a line to a point.
    func anyPixel(in rect: CGRect, _ fits: (Colour) -> Bool) -> Bool {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return false }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        for y in stride(from: rect.minY, through: rect.maxY, by: 1) {
            guard let pixels = line(of: image, at: y, scale: scale) else { continue }
            let range = max(0, Int(rect.minX * scale))..<min(image.width, Int(rect.maxX * scale))
            if range.contains(where: { fits(pixels[$0]) }) { return true }
        }
        return false
    }

    /// Where `colour` is drawn in `rect` (in points from the screen's top left): the box around
    /// all of it, or nil where it is not. From one picture of the screen, a line to a point.
    /// (A room's badge, inside a row, which is one thing to XCTest.)
    func box(of colour: Colour, in rect: CGRect) -> CGRect? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let range = max(0, Int(rect.minX * scale))..<min(image.width, Int(rect.maxX * scale))
        var found: CGRect?
        for y in stride(from: rect.minY, through: rect.maxY, by: 1) {
            guard let pixels = line(of: image, at: y, scale: scale),
                  let first = range.first(where: { colour.near(pixels[$0]) }),
                  let last = range.last(where: { colour.near(pixels[$0]) }) else { continue }
            let here = CGRect(x: CGFloat(first) / scale, y: y, width: CGFloat(last + 1 - first) / scale, height: 1)
            found = found.map { $0.union(here) } ?? here
        }
        return found
    }

    /// That the rows of a card from `first` to `last` touch: no line of the page's ground shows
    /// between two of them. (On a person's page and a room's info a row stood a pixel below
    /// the one above it, until design step 10.) Looked for down a line 8 points into the card,
    /// from the middle of the first row to the middle of the last, in one picture of the
    /// screen; the rows' frames are noted beside it.
    func rowsTouch(from first: XCUIElement, to last: XCUIElement, _ what: String,
                   file: StaticString = #filePath, line: UInt = #line) {
        guard there(first, what, file: file, line: line), there(last, what, file: file, line: line),
              let image = XCUIScreen.main.screenshot().image.cgImage else { return }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let top = first.frame.midY, bottom = last.frame.midY
        // (The card's edge: where the page's ground ends along the first row.)
        guard let across = self.line(of: image, at: top, scale: scale),
              let edge = across.indices.first(where: { across[$0].differs(across[0]) }) else {
            XCTFail("\(what): no card along \(first.identifier)", file: file, line: line)
            return
        }
        let x = edge + Int(8 * scale)
        let card = across[x]
        let down = column(of: image, at: x)
        var seams: [CGFloat] = []
        for row in Int(top * scale)...min(Int(bottom * scale), down.count - 1) where down[row].differs(card) {
            seams.append(CGFloat(row) / scale)
        }
        let frames = app.cells.allElementsBoundByIndex.map { "\($0.frame.minY)-\($0.frame.maxY)" }
        note("\(what): rows from \(first.frame) to \(last.frame), cells at \(frames.joined(separator: ", ")); seams at \(seams)")
        XCTAssertTrue(seams.isEmpty, "\(what): the page's ground shows between the rows at \(seams) points", file: file, line: line)
    }

    /// The colour of the screen at `point`.
    func pixel(at point: CGPoint) -> Colour? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        guard let pixels = line(of: image, at: point.y, scale: scale) else { return nil }
        return pixels[min(max(Int(point.x * scale), 0), image.width - 1)]
    }

    /// How light the lightest and how dark the darkest point is of `part` of the screen, 0 to 255:
    /// for words over one ground (the device's clock).
    func lightAndDark(in part: CGRect) -> (light: Int, dark: Int)? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        var light = 0, dark = 255
        for y in stride(from: part.minY, to: part.maxY, by: 1) {
            guard let pixels = line(of: image, at: y, scale: scale) else { return nil }
            for x in Int(part.minX * scale)..<min(Int(part.maxX * scale), pixels.count) {
                let one = (pixels[x].red + pixels[x].green + pixels[x].blue) / 3
                light = max(light, one)
                dark = min(dark, one)
            }
        }
        return (light, dark)
    }

    /// The colours of the picture's line `y` points from its top.
    private func line(of image: CGImage, at y: CGFloat, scale: CGFloat) -> [Colour]? {
        let row = min(max(Int(y * scale), 0), image.height - 1)
        var bytes = [UInt8](repeating: 0, count: image.width * 4)
        let drawn: Bool = bytes.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: image.width, height: 1, bitsPerComponent: 8,
                                          bytesPerRow: image.width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return false }
            // (That line of the picture onto the one line of the context.)
            context.draw(image, in: CGRect(x: 0, y: -(image.height - 1 - row), width: image.width, height: image.height))
            return true
        }
        guard drawn else { return nil }
        return (0..<image.width).map { Colour(red: Int(bytes[$0 * 4]), green: Int(bytes[$0 * 4 + 1]), blue: Int(bytes[$0 * 4 + 2])) }
    }

    /// The colours of the picture's column `x` (in its own pixels), from its top down.
    func column(of image: CGImage, at x: Int) -> [Colour] {
        var bytes = [UInt8](repeating: 0, count: image.height * 4)
        let drawn: Bool = bytes.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: 1, height: image.height, bitsPerComponent: 8,
                                          bytesPerRow: 4, space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return false }
            // (That column of the picture onto the one column of the context.)
            context.draw(image, in: CGRect(x: -x, y: 0, width: image.width, height: image.height))
            return true
        }
        guard drawn else { return [] }
        return (0..<image.height).map { Colour(red: Int(bytes[$0 * 4]), green: Int(bytes[$0 * 4 + 1]), blue: Int(bytes[$0 * 4 + 2])) }
    }

    /// A line in sizes.txt, beside the pictures.
    func note(_ line: String) {
        guard let folder = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"], !folder.isEmpty else { return }
        let url = URL(fileURLWithPath: folder, isDirectory: true).appendingPathComponent("sizes.txt")
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let text = Data("\(name): \(line)\n".utf8)
        if let handle = try? FileHandle(forWritingTo: url) {
            handle.seekToEndOfFile()
            handle.write(text)
            try? handle.close()
        } else {
            try? text.write(to: url)
        }
    }

    /// A moment for what came on screen to come to rest (a sheet rises, a list moves).
    func settle() {
        Thread.sleep(forTimeInterval: 1)
    }
}

// How buttons and their answers are measured (Buttons.swift, design step 6): red words for
// danger and never a red ground; the way out before the main answer, which ends the line;
// a sheet's main answer at its bar's end, its way out at the bar's start.

/// Whether the looks of buttons are asserted as well as noted (false only to take pictures
/// of the look before them, on the code before it).
let buttonLooksChecked = true

extension AppTest {
    /// What a look found: asserted where the looks are checked, noted either way.
    func looks(_ holds: Bool, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        if !holds { note("not so: \(what)") }
        if buttonLooksChecked { XCTAssertTrue(holds, what, file: file, line: line) }
    }

    /// Whether a colour of the screen is red: iOS's (light or dark) or the theme's error
    /// colour, in words or a ground: by day #BA1A1A, by night the paler #FFB4AB, whose green
    /// and blue are as near each other as a red's (not the orange accent's, #FFB68B).
    private func isRed(_ colour: Colour) -> Bool {
        let over = colour.red - max(colour.green, colour.blue)
        return over > 90 || (colour.red > 0xF0 && over > 60 && abs(colour.green - colour.blue) < 20)
    }

    /// The ground of `button`'s own, where it has one (filled, or bordered with a tinted
    /// ground): the colour most of a line across it has, a fifth of the way down and between
    /// where a capsule's round ends would be, where that is other than just above it. Words
    /// alone leave the ground they stand on there (their line begins above their capitals, and
    /// what ink crosses it is the lesser part). (More than twice a picture's noise apart: a
    /// chosen row's ground was seen 23 apart from the white over a button of words in it.)
    func ownGround(_ button: XCUIElement) -> Colour? {
        let frame = button.frame
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        guard let across = line(of: image, at: frame.minY + max(3, frame.height / 5), scale: scale),
              let over = line(of: image, at: frame.minY - 3, scale: scale) else { return nil }
        let from = max(0, Int((frame.minX + frame.height / 2) * scale))
        let to = min(across.count, Int((frame.maxX - frame.height / 2) * scale))
        guard from < to else { return nil }
        // (The middle one of them by how light it is: the ground, where ink is the lesser part.)
        let inside = across[from..<to].sorted { $0.red + $0.green + $0.blue < $1.red + $1.green + $1.blue }[(to - from) / 2]
        let outside = over[min(max(Int(frame.midX * scale), 0), over.count - 1)]
        note("\(button.identifier): its ground \(inside.red),\(inside.green),\(inside.blue); above it \(outside.red),\(outside.green),\(outside.blue)")
        let apart = abs(inside.red - outside.red) + abs(inside.green - outside.green) + abs(inside.blue - outside.blue)
        return apart > 30 ? inside : nil
    }

    /// Whether `button` stands on a red ground of its own: filled red, or bordered with iOS's
    /// red tint. (An alert's grey ground for its buttons leans to no colour.)
    func redGround(_ button: XCUIElement) -> Bool {
        guard let ground = ownGround(button) else { return false }
        return ground.red - max(ground.green, ground.blue) > 20
    }

    /// That `button` is danger as it is to be: red words, without a red ground of its own (no
    /// filled or bordered red).
    func redWords(_ button: XCUIElement, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard there(button, what, file: file, line: line) else { return }
        looks(anyPixel(in: button.frame.insetBy(dx: 1, dy: 1)) { isRed($0) }, "\(what): in red", file: file, line: line)
        looks(!redGround(button), "\(what): red words, not a red ground", file: file, line: line)
    }

    /// That `button` is plain: nothing in it red, as an action that is not danger is.
    func notRed(_ button: XCUIElement, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard there(button, what, file: file, line: line) else { return }
        looks(!anyPixel(in: button.frame.insetBy(dx: 1, dy: 1)) { isRed($0) }, "\(what): not red", file: file, line: line)
    }

    /// That `wayOut` and `answer` stand on one line, the way out first and the answer after
    /// it, ending the line `at` points from the screen's edge where that is given (to within
    /// two).
    func answers(_ wayOut: XCUIElement, then answer: XCUIElement, endsAt at: CGFloat? = nil, _ what: String,
                 file: StaticString = #filePath, line: UInt = #line) {
        guard there(wayOut, what, file: file, line: line), there(answer, what, file: file, line: line) else { return }
        let (out, main) = (wayOut.frame, answer.frame)
        let end = at.map { ", its end looked for at \($0)" } ?? ""
        note("\(what): the way out from \(out.minX) to \(out.maxX), the answer from \(main.minX) to \(main.maxX)\(end)")
        looks(abs(out.midY - main.midY) < 10, "\(what): on one line (\(out.midY), \(main.midY))", file: file, line: line)
        looks(out.maxX <= main.minX + 1, "\(what): the way out before the answer", file: file, line: line)
        if let at { looks(abs(main.maxX - at) < 2, "\(what): the answer ends the line, at \(main.maxX), not \(at)", file: file, line: line) }
    }

    /// The bar of the sheet (or page) that `element` stands in.
    private func barHolding(_ element: XCUIElement) -> XCUIElement? {
        let middle = CGPoint(x: element.frame.midX, y: element.frame.midY)
        return app.navigationBars.allElementsBoundByIndex.last { $0.frame.contains(middle) }
    }

    /// That `answer`, a sheet's main answer, stands in its bar at the bar's end, and its way
    /// out (`wayOut`, where given) at the bar's start.
    func inTheBar(_ answer: XCUIElement, wayOut: XCUIElement? = nil, _ what: String,
                  file: StaticString = #filePath, line: UInt = #line) {
        guard there(answer, what, file: file, line: line) else { return }
        guard let bar = barHolding(answer) else { return looks(false, "\(what): in the sheet's bar, not at \(answer.frame)", file: file, line: line) }
        note("\(what): from \(answer.frame.minX) to \(answer.frame.maxX), in a bar from \(bar.frame.minX) to \(bar.frame.maxX)")
        looks(answer.frame.minX > bar.frame.midX, "\(what): at the bar's end", file: file, line: line)
        if let wayOut {
            looks(wayOut.exists && wayOut.frame.maxX < bar.frame.midX && bar.frame.contains(CGPoint(x: wayOut.frame.midX, y: wayOut.frame.midY)),
                  "\(what): the way out at the bar's start, at \(wayOut.frame)", file: file, line: line)
        }
    }

    /// That `answer` is not in a bar: a red row at a form's end, for what cannot be undone.
    func notInTheBar(_ answer: XCUIElement, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard there(answer, what, file: file, line: line) else { return }
        looks(barHolding(answer) == nil, "\(what): a row of the form, not in its bar", file: file, line: line)
    }
}

// Pictures of a surface in each look, light, dark and black, for the design system's steps
// (`.lab/design/shots/ios/`): StatesLookTests' (step 7), LookTests' (step 9) and any other.

extension RoomTest {
    /// Pictures of what is on screen now in light, dark and black, as `<name>-<look>`
    /// (`step7-rooms-dark`): the look chosen in the settings for each, so the room list is to
    /// be on screen, or `away` leads from what is there to it and `again` back. Light again
    /// at the end.
    func inEachLook(_ name: String, away: () -> Void = {}, again: () -> Void = {}) {
        shot("\(name)-light")
        for (look, segment) in [("dark", "Dark"), ("black", "Black"), (nil, "Light")] {
            away()
            appearance(segment)
            again()
            if let look {
                settle()
                shot("\(name)-\(look)")
            }
        }
    }

    /// Pictures of what is on screen now in light, then in dark and black, as
    /// `<name>-<look>`: the app started again in each (`-brightness`, which `Look` reads as it
    /// starts), still signed in, and `again` leads from the room list back to it. Light again
    /// at the end, `again` too.
    func inEachLook(startingAgain name: String, again: () async throws -> Void) async throws {
        shot("\(name)-light")
        for look in ["dark", "black", "light"] {
            startAgain(in: look)
            try await again()
            guard look != "light" else { continue }
            settle()
            shot("\(name)-\(look)")
        }
    }

    /// The app started again in `look` (light, dark or black), still signed in, at the room
    /// list.
    func startAgain(in look: String) {
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", look]
        app.launch()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list, in \(look)")
        // (The app opens again the conversation that was open: back to the list from it.)
        if app.buttons["room-title"].waitForExistence(timeout: 5) {
            back()
            _ = app.buttons["room-title"].waitForNonExistence(timeout: 10)
        }
    }

    /// Chooses light, dark or black (`which`, as the segment says it) in the settings, and
    /// comes back to the rooms.
    func appearance(_ which: String) {
        openSettings("appearance")
        let choices = app.segmentedControls["appearance"]
        reach(choices, "the choice of light or dark")
        choices.buttons[which].tap()
        XCTAssertTrue(choices.buttons[which].isSelected, "\(which), chosen")
        closeAccount()
    }
}

/// A colour of the screen, 0 to 255 each.
struct Colour {
    let red: Int
    let green: Int
    let blue: Int

    var ui: UIColor { UIColor(red: CGFloat(red) / 255, green: CGFloat(green) / 255, blue: CGFloat(blue) / 255, alpha: 1) }

    /// Near enough to this one, as a picture of the screen shows it.
    func near(_ other: Colour) -> Bool {
        abs(red - other.red) < 24 && abs(green - other.green) < 24 && abs(blue - other.blue) < 24
    }

    /// Other than this one at all: more than a picture's noise apart.
    func differs(_ other: Colour) -> Bool {
        abs(red - other.red) + abs(green - other.green) + abs(blue - other.blue) > 12
    }

    /// Dark enough to be words in the light: ink.
    var dark: Bool { red + green + blue < 450 }
}
