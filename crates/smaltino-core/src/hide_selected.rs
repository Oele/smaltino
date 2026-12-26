//! What the button "Spoiler" of the formatting bar does with what is selected in the box: marks
//! around it that hide it, or taken away where it is hidden already.
//!
//! The other marks an app puts there by itself (`formatting.ts`, `Formatting.kt`,
//! `FormattingBar.swift`). Of this one it matters that it does what it says: whoever chose it
//! and sees marks takes the words for hidden. And `||` hides nothing in the middle of a word, in
//! the cell of a table, in code, over an empty line or around other such marks. So this is
//! done here, once for the three apps, where it can be seen what comes of it: a way to write it
//! is taken only if a message with it hides all that was selected.

use std::ops::Range;

use serde::Serialize;

use crate::{
    as_typed::hides_as_much,
    spoilers::{CLOSES, MARK, OPENS, blocks, hiding, uncovered},
};

/// The words of the box after a mark, and what is selected then, counted as the box counts:
/// in units of UTF-16.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MarkedText {
    pub text: String,
    pub start: u32,
    pub end: u32,
}

/// `text` with what lies between `start` and `end` hidden, or hidden no more if all of it is:
/// see the top of this file. More of it where not less can be hidden: a whole word, a
/// whole block of code. With nothing selected, marks to write between.
pub fn hide_selected(text: &str, start: u32, end: u32) -> MarkedText {
    let (start, end) = (start.min(end), start.max(end));
    let chosen = said_in(text, place(text, start)..place(text, end));
    let (text, chosen) = hidden_or_not(text, chosen);
    let units = |to: usize| u32::try_from(text[..to].encode_utf16().count()).unwrap_or(u32::MAX);
    MarkedText {
        start: units(chosen.start),
        end: units(chosen.end),
        text,
    }
}

fn hidden_or_not(text: &str, mut chosen: Range<usize>) -> (String, Range<usize>) {
    // Marks with nothing between them yet.
    for (opens, closes) in [(MARK, MARK), (OPENS, CLOSES)] {
        if chosen.is_empty()
            && text[..chosen.start].ends_with(opens)
            && text[chosen.end..].starts_with(closes)
        {
            let at = chosen.start - opens.len();
            let text = [&text[..at], &text[chosen.end + closes.len()..]].concat();
            return (text, at..at);
        }
    }
    if let Some(shown) = without_marks_in(text, &chosen) {
        if shown.all_hidden {
            return (shown.text, shown.at);
        }
        return hidden(&shown.text, shown.at).unwrap_or_else(|| (text.to_owned(), chosen));
    }
    if chosen.is_empty() && !is_in_a_word(text, chosen.start) {
        if let Some(marks) = marks_to_write_between(text, chosen.start) {
            return marks;
        }
        // (Nothing can be hidden among what is there, as in code: all of that is.)
        let around = blocks(text)
            .into_iter()
            .find(|block| block.start <= chosen.start && chosen.start <= block.end);
        let Some(around) = around else {
            return around_it(text, &[chosen], MARK, MARK);
        };
        chosen = trimmed(text, around);
    }
    // (Marks that hide nothing would only say that they do.)
    hidden(text, chosen.clone()).unwrap_or_else(|| (text.to_owned(), chosen))
}

/// The words of the box without marks that were there.
struct Shown {
    text: String,
    /// What was asked about, and all that was hidden of it and right beside it.
    at: Range<usize>,
    /// Whether all that was asked about was hidden.
    all_hidden: bool,
}

/// `text` without the marks that hide any of what is `chosen`; `None` where nothing of it is
/// hidden.
fn without_marks_in(text: &str, chosen: &Range<usize>) -> Option<Shown> {
    let hiding = hiding(text, false).filter(|hiding| !hiding.open_ended)?;
    let mut parts = hiding.parts;
    parts.retain(|part| {
        let within = part.start < chosen.start && chosen.end < part.end;
        within || (part.start < chosen.end && chosen.start < part.end)
    });
    let whole = chosen.start.min(parts.first()?.start)..chosen.end.max(parts.last()?.end);
    let mut marks = hiding.marks;
    marks.retain(|mark| whole.start <= mark.start && mark.end <= whole.end);
    // (A mark on a line of its own ends a table or a paragraph. Without it, what follows would
    // be of that: an empty line stays then.)
    let same = uncovered(text);
    let (shown, whole) = Some(without(text, &marks, &whole, false))
        .filter(|(text, _)| uncovered(text) == same)
        .unwrap_or_else(|| without(text, &marks, &whole, true));
    Some(Shown {
        at: said_in(&shown, whole),
        text: shown,
        all_hidden: is_all_in(text, chosen, &parts),
    })
}

/// `text` with `chosen` hidden, in the first way that hides it and leaves the message what it is
/// otherwise; or else in the first that hides it. `None` where nothing does (between tags of
/// HTML that hide something themselves, say).
fn hidden(text: &str, chosen: Range<usize>) -> Option<(String, Range<usize>)> {
    let mut chosen = chosen;
    while chosen.start > 0 && is_in_a_word(text, chosen.start) {
        chosen.start = text.floor_char_boundary(chosen.start - 1);
    }
    while chosen.end < text.len() && is_in_a_word(text, chosen.end) {
        chosen.end = text.ceil_char_boundary(chosen.end + 1);
    }
    let lines = whole_lines(text, &chosen);
    let paragraphs = pieces(text, &chosen, false);
    let each_line = pieces(text, &chosen, true);
    let blocks: Vec<Range<usize>> = blocks(text)
        .into_iter()
        .filter(|block| block.start < chosen.end && chosen.start < block.end)
        .collect();
    let blocks = blocks
        .first()
        .zip(blocks.last())
        .map(|(first, last)| whole_lines(text, &trimmed(text, first.start..last.end)));

    let one = std::slice::from_ref(&chosen);
    let mut ways: Vec<(String, Range<usize>)> = Vec::new();
    if lines == chosen && text[chosen.clone()].contains('\n') {
        ways.push(around_it(text, one, "||\n", "\n||"));
    }
    for pieces in [one, &paragraphs, &each_line] {
        ways.push(around_it(text, pieces, MARK, MARK));
        ways.push(around_it(text, pieces, OPENS, CLOSES));
    }
    // More than was selected: all with one pair of marks, or around those that are in it, which
    // words may need (`は||_a_||で`). Where a block of code is not ended yet, it is ended too.
    let in_all = trimmed(text, 0..text.len());
    for (lines, ends) in [
        (Some(lines), None),
        (blocks, None),
        (Some(in_all.clone()), None),
        (Some(in_all.clone()), Some("```")),
        (Some(in_all), Some("~~~")),
    ] {
        let Some(lines) = lines else { continue };
        let fence = ends.map_or_else(String::new, |fence| {
            let long = longest_row(text, &fence[..1]).div_ceil(fence.len());
            format!("\n{}", fence.repeat(long.max(1)))
        });
        let closes = format!("{fence}\n||");
        if let Some(shown) = without_marks_in(text, &lines) {
            let lines = whole_lines(&shown.text, &shown.at);
            ways.push(around_it(&shown.text, &[lines], "||\n", &closes));
        }
        ways.push(around_it(text, &[lines], "||\n", &closes));
    }

    let (before, same) = (html_of(text), uncovered(text));
    let mut other = None;
    for way in ways {
        // (It says the same words, and nothing that was hidden is shown by it.)
        if !hides(&way.0, &way.1) || !hides_as_much(&before, &html_of(&way.0)) {
            continue;
        }
        if uncovered(&way.0) == same {
            return Some(way);
        }
        other = other.or(Some(way));
    }
    other
}

/// The HTML of a message `text`, as it is once it was made safe: with a value for the attribute
/// that hides something, without which it is not seen (`one_line.rs`).
fn html_of(text: &str) -> String {
    hiding(text, false).map_or_else(
        || uncovered(text),
        |hiding| hiding.html.replace(OPENS, "<span data-mx-spoiler=\"\">"),
    )
}

/// How many times `c` stands in a row, at most.
fn longest_row(text: &str, c: &str) -> usize {
    let rows = text.split(|other| !c.contains(other)).map(str::len);
    rows.max().unwrap_or_default()
}

/// Whether a message `text` hides all that is said `inside`.
fn hides(text: &str, inside: &Range<usize>) -> bool {
    hiding(text, false)
        .is_some_and(|hiding| !hiding.open_ended && is_all_in(text, inside, &hiding.parts))
}

/// Marks at `at`, to write between, that hide what will be written there.
fn marks_to_write_between(text: &str, at: usize) -> Option<(String, Range<usize>)> {
    [(MARK, MARK), (OPENS, CLOSES)]
        .into_iter()
        .find_map(|(opens, closes)| {
            let with = |words: &str| [&text[..at], opens, words, closes, &text[at..]].concat();
            let inside = at + opens.len();
            hides(&with("x"), &(inside..inside + 1)).then(|| (with(""), inside..inside))
        })
}

/// `text` with marks around each of `pieces`, and from the first to the last of them.
fn around_it(
    text: &str,
    pieces: &[Range<usize>],
    opens: &str,
    closes: &str,
) -> (String, Range<usize>) {
    let mut out = String::with_capacity(text.len() + pieces.len() * (opens.len() + closes.len()));
    let mut done = 0;
    let mut inside = None;
    for piece in pieces {
        out.push_str(&text[done..piece.start]);
        out.push_str(opens);
        let start = inside.map_or(out.len(), |(start, _)| start);
        out.push_str(&text[piece.clone()]);
        inside = Some((start, out.len()));
        out.push_str(closes);
        done = piece.end;
    }
    out.push_str(&text[done..]);
    let (start, end) = inside.unwrap_or_default();
    (out, start..end)
}

/// `text` without `marks`, and where `at` is then. One on a line of its own goes with the line,
/// or leaves an empty one (`apart`) if there are others before and after it.
fn without(
    text: &str,
    marks: &[Range<usize>],
    at: &Range<usize>,
    apart: bool,
) -> (String, Range<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    let (mut start, mut end) = (None, None);
    for mark in marks {
        let line = with_its_line(text, mark);
        let cut = if apart && !is_empty_line(&text[..line.start]) && line.end < text.len() {
            mark.clone()
        } else {
            line
        };
        let (from, to) = (cut.start.max(done), cut.end.max(done));
        // (Both ends of what was selected are at a mark, or outside of all.)
        for (place, new) in [(at.start, &mut start), (at.end, &mut end)] {
            if new.is_none() && place <= to {
                *new = Some(out.len() + place.clamp(done, from) - done);
            }
        }
        out.push_str(&text[done..from]);
        done = to;
    }
    let after = |place: usize| out.len() + place.max(done) - done;
    let (start, end) = (
        start.unwrap_or_else(|| after(at.start)),
        end.unwrap_or_else(|| after(at.end)),
    );
    out.push_str(&text[done..]);
    (out, start..end.max(start))
}

/// Whether a line, or what it begins with, or several say nothing: that of a quote (`>`) too.
fn is_empty_line(line: &str) -> bool {
    line.chars().all(|c| c.is_whitespace() || c == '>')
}

/// Where a mark stands with the line it is on, if it is there alone. What begins a thing in a
/// list stays before what follows.
fn with_its_line(text: &str, mark: &Range<usize>) -> Range<usize> {
    let line = text[..mark.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[mark.end..]
        .find('\n')
        .map_or(text.len(), |at| mark.end + at);
    let before = &text[line..mark.start];
    if !text[mark.end..end].trim().is_empty() || text[mark.clone()] != *MARK {
        return mark.clone();
    }
    if is_empty_line(before) {
        return match (end < text.len(), line) {
            // (With what the next line of a quote begins with, and not its own: where the mark
            // was is where the words are then.)
            (true, _) if text[end + 1..].starts_with(before) => mark.start..end + 1 + before.len(),
            (true, _) => line..end + 1,
            (false, 0) => line..end,
            (false, _) => line - 1..end,
        };
    }
    if line + block_marks(&text[line..mark.start]) < mark.start || end == text.len() {
        return mark.clone();
    }
    let next = &text[end + 1..];
    mark.start..end + 1 + next.len() - next.trim_start_matches([' ', '\t']).len()
}

/// Whether all that `chosen` says is in `parts`.
fn is_all_in(text: &str, chosen: &Range<usize>, parts: &[Range<usize>]) -> bool {
    let mut done = chosen.start;
    for part in parts {
        if part.start > done && !said(&text[done..part.start.min(chosen.end)]).is_empty() {
            return false;
        }
        done = done.max(part.end);
        if done >= chosen.end {
            return true;
        }
    }
    said(&text[done..chosen.end]).is_empty()
}

/// What is said in `text`: without white space, and what begins a quote, a heading or a thing
/// in a list.
fn said(text: &str) -> String {
    text.split('\n')
        .flat_map(|line| line[block_marks(line)..].chars())
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// How much of the beginning of a line says what kind of a line it is: `> `, `- `, `1. `, `# `.
fn block_marks(line: &str) -> usize {
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches([' ', '\t', '>']);
        let mark = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let after = if mark.len() < rest.len() {
            mark.strip_prefix(['.', ')'])
        } else if rest.starts_with('#') {
            Some(rest.trim_start_matches('#'))
        } else {
            rest.strip_prefix(['-', '+', '*'])
        };
        match after {
            Some(after) if after.is_empty() || after.starts_with([' ', '\t']) => rest = after,
            _ => return line.len() - rest.len(),
        }
    }
}

/// `chosen` in pieces that marks among words can go around: each paragraph of it, or each line
/// after what says what kind of a line it is.
fn pieces(text: &str, chosen: &Range<usize>, by_line: bool) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = Vec::new();
    let mut at = chosen.start;
    let mut goes_on = false;
    for line in text[chosen.clone()].split_inclusive('\n') {
        let mut piece = trimmed(text, at..at + line.len());
        at += line.len();
        if by_line {
            piece.start = piece
                .end
                .min(piece.start + block_marks(&text[piece.clone()]));
        }
        if is_empty_line(&text[piece.clone()]) {
            goes_on = false;
            continue;
        }
        match all.last_mut().filter(|_| goes_on) {
            Some(before) => before.end = piece.end,
            None => all.push(piece),
        }
        goes_on = !by_line;
    }
    all
}

/// The lines that `chosen` has a part of, from the start of the first to the end of the last.
fn whole_lines(text: &str, chosen: &Range<usize>) -> Range<usize> {
    let start = text[..chosen.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[chosen.end..]
        .find('\n')
        .map_or(text.len(), |at| chosen.end + at);
    start..end
}

/// `at` without the white space at both ends of it, and without lines at its end that say
/// nothing.
fn said_in(text: &str, at: Range<usize>) -> Range<usize> {
    let mut at = trimmed(text, at);
    while let Some(last) = text[at.clone()].rfind('\n')
        && is_empty_line(&text[at.start + last..at.end])
    {
        at.end = at.start + last;
    }
    at
}

/// `at` without the white space at both ends of it.
fn trimmed(text: &str, at: Range<usize>) -> Range<usize> {
    let words = &text[at.clone()];
    let start = at.start + words.len() - words.trim_start().len();
    start..start + words.trim().len()
}

/// Whether `at` is in the middle of a word, of an alphabet whose words have spaces between
/// them. (In others a mark can stand anywhere.)
fn is_in_a_word(text: &str, at: usize) -> bool {
    let of_one = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() && c < '\u{530}');
    of_one(text[..at].chars().next_back()) && of_one(text[at..].chars().next())
}

/// The place in `text` that is `units` of UTF-16 from its start.
fn place(text: &str, units: u32) -> usize {
    let mut left = usize::try_from(units).unwrap_or(usize::MAX);
    for (at, c) in text.char_indices() {
        if left < c.len_utf16() {
            return at;
        }
        left -= c.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::{MarkedText, hide_selected};
    use crate::{
        spoilers::made::{Made, chance, told},
        timeline::{made_of, with_formatting},
    };

    /// What the button makes of `text`, in which `‹` and `›` are the ends of what is selected
    /// (`‹` alone where nothing is); written in the same way.
    fn pressed(text: &str) -> String {
        let start = text.find('‹').unwrap();
        let typed = text.replace('‹', "");
        let end = typed.find('›').unwrap_or(start);
        let typed = typed.replace('›', "");
        let units = |at: usize| u32::try_from(typed[..at].encode_utf16().count()).unwrap();
        written(&hide_selected(&typed, units(start), units(end)))
    }

    fn written(marked: &MarkedText) -> String {
        let units: Vec<u16> = marked.text.encode_utf16().collect();
        let of = |at: std::ops::Range<u32>| {
            String::from_utf16(&units[at.start as usize..at.end as usize]).unwrap()
        };
        let all = u32::try_from(units.len()).unwrap();
        let mut out = format!("{}‹", of(0..marked.start));
        if marked.end > marked.start {
            let _ = write!(out, "{}›", of(marked.start..marked.end));
        }
        out.push_str(&of(marked.end..all));
        out
    }

    #[test]
    fn what_is_selected_is_hidden() {
        for (text, pressed_then) in [
            ("the ‹red› pot", "the ||‹red›|| pot"),
            ("the ‹ red ›pot", "the  ||‹red›|| pot"),
            ("😀 ‹é›!", "😀 ||‹é›||!"),
            // With nothing selected: marks to write between.
            ("‹", "||‹||"),
            ("so ‹", "so ||‹||"),
            ("犯人は‹です", "犯人は||‹||です"),
            // In the middle of a word nothing could be hidden: all of it is.
            ("the r‹e›d pot", "the ||‹red›|| pot"),
            ("the r‹ed po›t", "the ||‹red pot›||"),
            ("the re‹d pot", "the ||‹red›|| pot"),
            ("犯人は‹ヤス›です", "犯人は||‹ヤス›||です"),
            ("a.‹b›.c", "a.||‹b›||.c"),
            // Whole lines go between lines with a mark.
            ("‹- a\n- b›\n\nc", "||\n‹- a\n- b›\n||\n\nc"),
            ("‹a\n\nb›", "||\n‹a\n\nb›\n||"),
            // Parts of paragraphs, of a list and of a quote each have their own.
            ("a ‹b\n\nc› d", "a ||‹b||\n\n||c›|| d"),
            ("- a ‹b\n- c› d", "- a ||‹b\n- c›|| d"),
            ("‹# title›", "# ||‹title›||"),
            ("‹- a›", "- ||‹a›||"),
            // In a table the mark would be the end of a cell.
            (
                "| a | b |\n|---|---|\n| ‹c› | d |",
                "| a | b |\n|---|---|\n| <span data-mx-spoiler>‹c›</span> | d |",
            ),
            (
                "| a | b |\n|---|---|\n| ‹c | d› |",
                "||\n‹| a | b |\n|---|---|\n| c | d |›\n||",
            ),
            (
                "| a |\n|---|\n| ‹ |",
                "| a |\n|---|\n| <span data-mx-spoiler>‹</span> |",
            ),
            // In code there is no mark: all of the block is hidden.
            ("```\na ‹b› c\n```", "||\n‹```\na b c\n```›\n||"),
            ("```\na ‹b› c", "||\n‹```\na b c›\n```\n||"),
            ("a `b ‹c› d` e", "||\n‹a `b c d` e›\n||"),
            // In an address.
            (
                "https://example.org/‹a›",
                "https://example.org/<span data-mx-spoiler>‹a›</span>",
            ),
            ("‹https://example.org/a›", "||‹https://example.org/a›||"),
        ] {
            assert_eq!(pressed(text), pressed_then, "{text}");
        }
    }

    #[test]
    fn what_is_hidden_already_is_hidden_no_more() {
        for (text, pressed_then) in [
            // With the marks in the selection, and without them.
            ("a ||‹red pot›|| b", "a ‹red pot› b"),
            ("a ‹||red pot||› b", "a ‹red pot› b"),
            ("‹||red pot||›", "‹red pot›"),
            ("‹||red|| ||pot||›", "‹red pot›"),
            ("a ||re‹d pot|| b", "a ‹red pot› b"),
            ("a ||‹|| b", "a ‹ b"),
            ("||\n‹- a\n- b›\n||\n\nc", "‹- a\n- b›\n\nc"),
            ("‹||\n- a\n- b\n||›", "‹- a\n- b›"),
            ("a ||‹b||\n\n||c›|| d", "a ‹b\n\nc› d"),
            // What stands apart stays apart.
            (
                "> ||\n> ‹| a |\n> |---|›\n> ||\n> b",
                "> ‹| a |\n> |---|›\n> \n> b",
            ),
            (
                "| <span data-mx-spoiler>‹c›</span> |\n|---|",
                "| ‹c› |\n|---|",
            ),
            ("<span data-mx-spoiler>‹</span>", "‹"),
        ] {
            assert_eq!(pressed(text), pressed_then, "{text}");
        }
    }

    /// Hiding more never shows what was hidden.
    #[test]
    fn marks_in_and_around_what_is_selected_become_one_pair() {
        for (text, pressed_then) in [
            ("‹it was \"||Fin||\"›", "||‹it was \"Fin\"›||"),
            ("‹(||Fin||)›", "||‹(Fin)›||"),
            ("‹犯人は||ヤス||です›", "||‹犯人はヤスです›||"),
            ("a ||b ‹c|| d› e", "a ||‹b c d›|| e"),
            ("‹||red||, ||pot||›", "||‹red, pot›||"),
            ("‹a ||b›|| c", "||‹a b›|| c"),
            ("‹a\n||\nb\n||\nc›", "||\n‹a\n\nb\n\nc›\n||"),
        ] {
            assert_eq!(pressed(text), pressed_then, "{text}");
        }
    }

    /// Whatever is selected in whatever message: it is hidden, or shown again if all of it was
    /// hidden; what else was hidden stays so; and nothing else changes.
    #[test]
    fn the_button_does_what_it_says_anywhere() {
        let mut made = Made::by(chance());
        let mut one_of = chance();
        for _ in 0..3_000 {
            let text = made.message();
            // (Not the addresses that links refer to: those are part of links elsewhere.)
            let words = text.rfind("\n\n[").map_or(text.as_str(), |at| &text[..at]);
            let units: Vec<u16> = words.encode_utf16().collect();
            let mut ends = [one_of(units.len() + 1), one_of(units.len() + 1)];
            ends.sort_unstable();
            let selected = String::from_utf16_lossy(&units[ends[0]..ends[1]]);
            let [start, end] = ends.map(|at| u32::try_from(at).unwrap());
            let marked = hide_selected(&text, start, end);

            let [hidden, _] = told(&made_of(&text));
            let [hidden_then, seen_then] = told(&made_of(&marked.text));
            let (plain, _) = with_formatting(marked.text.clone(), &marked.text, false);
            let chosen: Vec<&str> = selected
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|w| w.starts_with(['h', 'v']) && w.ends_with('x') && w.len() > 2)
                .collect();
            let is_one = |words: &[String], word: &str| words.iter().any(|one| one == word);
            let shows = !chosen.is_empty() && chosen.iter().all(|word| is_one(&hidden, word));
            for word in &chosen {
                assert!(
                    shows || (is_one(&hidden_then, word) && !is_one(&seen_then, word)),
                    "{text}\n\n{selected}\n\n{}\n\n{word}",
                    marked.text
                );
            }
            if shows || chosen.is_empty() {
                continue;
            }
            for word in &hidden {
                assert!(
                    !seen_then.contains(word) && !plain.contains(word.as_str()),
                    "{text}\n\n{selected}\n\n{}\n\n{word}",
                    marked.text
                );
            }
        }
    }

    #[test]
    fn places_that_are_none_do_no_harm() {
        assert_eq!(written(&hide_selected("ab ", 7, 9)), "ab ||‹||");
        assert_eq!(written(&hide_selected("ab", 2, 0)), "||‹ab›||");
        // (Where nothing can be hidden: all of it is already, as this element never ends.)
        let open = "<span data-mx-spoiler>a b";
        assert_eq!(hide_selected(open, 22, 23).text, open);
        // (In the middle of what is one character.)
        assert_eq!(written(&hide_selected("😀", 1, 1)), "||‹||😀");
    }
}
