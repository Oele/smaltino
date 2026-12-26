//! Hiding something in a message as it is written (a spoiler), for which Markdown has no mark:
//! `||words||`, as in other chat apps, becomes the element Matrix has for it,
//! `<span data-mx-spoiler>words</span>`, which apps cover until their reader asks for it.
//!
//! The marks are looked for in what Markdown makes of the message, with where in it each part
//! was typed: so not in code, in the address of a link or among the cells of a table, and
//! never behind a `\`. Whether one opens or closes goes by what stands before and after it, by
//! Markdown's own rule for `**` ([`roles`]): with a space on both sides (`a || b`) it does
//! neither. Nor does it between two letters or digits of ASCII, where it is what programs have
//! for "or" (`true||false`). On a line of its own it hides whole lines, with what is in them: a
//! list, a block of code, a table. Marks that are not in pairs stay as they were typed, and a
//! pair does not reach over an empty line, unless both stand on lines of their own. Where
//! marks can be read in two ways, it is the one that hides more: words that were meant to be
//! hidden are not to be told. `||reason|words||` is no way to say why something is hidden:
//! whoever hides `yes|no` would show the first of the two to everyone.
//!
//! The message's plain text, which apps without formatting show, and many a notification, has
//! [`STANDS_IN`] in the place of what is hidden. (The specification proposes a link to a file
//! with the words there. We put them nowhere: in an encrypted room that file would be the one
//! thing its server can read.) So the words are in the HTML alone, and what goes back into the
//! box to be corrected is written from that (`as_typed.rs`).

use std::{borrow::Cow, collections::HashMap, ops::Range};

use pulldown_cmark::{
    CowStr, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd, html::push_html,
};

use crate::one_line::{AMONG_WORDS, name_of};

/// What the plain text has in the place of something hidden: as the specification has it,
/// without its link.
pub(crate) const STANDS_IN: &str = "[Spoiler]";

/// The mark, before and after what it hides.
pub(crate) const MARK: &str = "||";

/// The element that hides, for where the mark cannot stand.
pub(crate) const OPENS: &str = "<span data-mx-spoiler>";
pub(crate) const CLOSES: &str = "</span>";

/// What `ruma` reads a message with.
const OPTIONS: Options = Options::ENABLE_TABLES.union(Options::ENABLE_STRIKETHROUGH);

/// A message that hides something, as it goes. (Every place is one in what was typed, and all
/// of them are in order.)
pub(crate) struct Hiding {
    pub(crate) html: String,
    /// Where the hidden parts are, marks and all.
    pub(crate) parts: Vec<Range<usize>>,
    /// What else leaves the plain text: the addresses that hidden links refer to.
    pub(crate) cuts: Vec<Range<usize>>,
    /// The marks that hide those parts, those in one another too, and the tags that do.
    pub(crate) marks: Vec<Range<usize>>,
    /// Whether what is hidden cannot be told from what was typed: an element typed as HTML
    /// that ends elsewhere than in its own paragraph, or nowhere, hides what an app makes of it.
    /// Its one part is the whole message then, so that the plain text says nothing of it.
    pub(crate) open_ended: bool,
}

/// `text`, typed as Markdown, with what stands between marks hidden, or all of it (`all`,
/// which is what `/spoiler` asks for); `None` where it hides nothing.
pub(crate) fn hiding(text: &str, all: bool) -> Option<Hiding> {
    if !all && !text.contains(MARK) && !names_the_element(text) {
        return None;
    }
    let (ended, added) = crate::quotes::ended_where(text);
    let typed = Typed::of(&added);
    // The lines that hold a mark and nothing else are read as an empty heading (`##`), which is
    // as long, and stands by itself wherever a mark on its own line does: in a quote or a
    // list, right under words or a table. Where it is none (in code), the line is no mark.
    let alone = lines_with_a_mark(&ended);
    let headed = with_headings(&ended, &alone);
    let first = Read::of(&headed);
    let marks = marks(&headed, &first.events, &alone, &empty_lines(&ended, &added));
    let pairs = pairs(&marks);
    let lines: Vec<usize> = {
        let mut lines: Vec<usize> = pairs
            .iter()
            .flat_map(|(opens, closes)| [*opens, *closes])
            .filter(|n| marks[*n].alone)
            .map(|n| marks[n].run.start)
            .collect();
        lines.sort_unstable();
        lines
    };
    // The others are what was typed after all.
    let again;
    let Read { events, refers } = if lines.len() == alone.len() {
        first
    } else {
        again = with_headings(&ended, &lines);
        Read::of(&again)
    };
    let (events, refers) = without_headings(events, refers, &lines);
    let tags = Tags::of(&events);
    let mut cuts = Vec::new();
    let mut found = Vec::new();
    for (opens, closes) in pairs {
        let (opens, closes) = (marks[opens].opening(), marks[closes].closing());
        found.push(Part {
            at: opens.start..closes.end,
            opens: OPENS.to_owned(),
        });
        cuts.extend([opens, closes]);
    }
    found.extend(tags.hiding(&events, &mut cuts));
    cuts.sort_by_key(|cut| cut.start);
    if all {
        found.push(Part {
            at: 0..ended.len(),
            opens: OPENS.to_owned(),
        });
    }
    let parts = with_whole_links(&events, outermost(found));
    let open_ended = tags.open_ended(&events);
    if parts.is_empty() && !open_ended {
        return None;
    }
    let addresses = told_nowhere(&ended, &events, &refers, &parts);
    let html = written(&hidden(&ended, events, &tags, &cuts, &parts));
    let all_typed = |places: Vec<Range<usize>>| places.into_iter().map(|at| typed.range(&at));
    Some(Hiding {
        html,
        parts: if open_ended {
            std::iter::once(0..text.len()).collect()
        } else {
            all_typed(parts.into_iter().map(|part| part.at).collect()).collect()
        },
        cuts: all_typed(addresses).collect(),
        marks: all_typed(cuts).collect(),
        open_ended,
    })
}

/// The HTML that is made of `text` with nothing hidden: what its marks hide is there as any
/// other words.
pub(crate) fn uncovered(text: &str) -> String {
    let html = if let Some(hiding) = hiding(text, false) {
        hiding.html
    } else {
        let (ended, _) = crate::quotes::ended_where(text);
        let events = Read::of(&ended).events.into_iter();
        written(&events.map(|(event, _)| event).collect::<Vec<_>>())
    };
    html.replace(OPENS, "").replace(CLOSES, "")
}

/// Where in `text` each thing is that stands by itself: a paragraph, a list, a table and so on.
pub(crate) fn blocks(text: &str) -> Vec<Range<usize>> {
    let (ended, added) = crate::quotes::ended_where(text);
    let typed = Typed::of(&added);
    let mut deep = 0_usize;
    let mut all = Vec::new();
    for (event, at) in Read::of(&ended).events {
        match event {
            Event::Start(_) => {
                if deep == 0 {
                    all.push(typed.range(&at));
                }
                deep += 1;
            }
            Event::End(_) => deep = deep.saturating_sub(1),
            _ => {}
        }
    }
    all
}

/// `text` without what it hides, for what is asked about while it is written: nobody is asked
/// for the page of a link that is hidden.
pub(crate) fn in_sight(text: &str) -> Cow<'_, str> {
    let Some(hiding) = hiding(text, false) else {
        return Cow::Borrowed(text);
    };
    Cow::Owned(replaced(text, &hiding.parts, &hiding.cuts))
}

/// From the places in a message whose quotes were ended to those in what was typed.
struct Typed {
    /// Of each piece that was put in: where it ends, and how much was put in up to there.
    added: Vec<(Range<usize>, usize)>,
}

impl Typed {
    fn of(added: &[Range<usize>]) -> Self {
        let mut sum = 0;
        let added = added.iter().map(|piece| {
            sum += piece.len();
            (piece.clone(), sum)
        });
        Self {
            added: added.collect(),
        }
    }

    fn place(&self, at: usize) -> usize {
        let before = self.added.partition_point(|(piece, _)| piece.end <= at);
        let whole = before.checked_sub(1).map_or(0, |n| self.added[n].1);
        let within = self
            .added
            .get(before)
            .map_or(0, |(piece, _)| at.saturating_sub(piece.start));
        at - whole - within
    }

    fn range(&self, at: &Range<usize>) -> Range<usize> {
        self.place(at.start)..self.place(at.end)
    }
}

/// `text` with [`STANDS_IN`] in the place of each of `parts`, and without each of `cuts` (what
/// else is left out of the plain text); both in order.
pub(crate) fn replaced(text: &str, parts: &[Range<usize>], cuts: &[Range<usize>]) -> String {
    let mut all: Vec<(&Range<usize>, &str)> = parts.iter().map(|part| (part, STANDS_IN)).collect();
    all.extend(cuts.iter().map(|cut| (cut, "")));
    all.sort_by_key(|(at, _)| at.start);
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, instead) in all {
        // (What is left out of a hidden part went with it.)
        if at.start < done && at.end <= done {
            continue;
        }
        out.push_str(&text[done..at.start.max(done)]);
        out.push_str(instead);
        done = at.end;
    }
    out.push_str(&text[done..]);
    out
}

/// Something of the message as Markdown reads it, with where that was typed.
type Placed<'a> = (Event<'a>, Range<usize>);

/// A message as Markdown reads it.
struct Read<'a> {
    events: Vec<Placed<'a>>,
    /// The links and pictures whose address stands elsewhere (`[words][1]`): which event begins
    /// each, and where its address was typed (`[1]: https://…`).
    refers: Vec<(usize, Range<usize>)>,
}

impl<'a> Read<'a> {
    fn of(text: &'a str) -> Self {
        let mut parser = Parser::new_ext(text, OPTIONS).into_offset_iter();
        let events: Vec<Placed> = parser
            .by_ref()
            .map(|(event, at)| match event {
                Event::SoftBreak => (Event::HardBreak, at),
                _ => (event, at),
            })
            .collect();
        let refers = events.iter().enumerate().filter_map(|(n, (event, _))| {
            let Event::Start(Tag::Link { id, .. } | Tag::Image { id, .. }) = event else {
                return None;
            };
            let definition = parser.reference_definitions().get(id)?;
            (!id.is_empty()).then(|| (n, definition.span.clone()))
        });
        let refers = refers.collect();
        Self { events, refers }
    }
}

/// Something that is hidden: where it was typed, marks and all, and the tag that hides it.
struct Part {
    at: Range<usize>,
    opens: String,
}

/// The parts in order, those in or over one another as one.
fn outermost(mut found: Vec<Part>) -> Vec<Part> {
    found.sort_by_key(|part| (part.at.start, std::cmp::Reverse(part.at.end)));
    let mut parts: Vec<Part> = Vec::with_capacity(found.len());
    for part in found {
        match parts.last_mut() {
            Some(before) if part.at.start < before.at.end => {
                before.at.end = before.at.end.max(part.at.end);
            }
            _ => parts.push(part),
        }
    }
    parts
}

/// The parts with all of each link that ends in one: where that begins among the words of the
/// link (`[a ||b](https://example.org) c||`), its address is behind the mark and is hidden, which
/// takes the link.
fn with_whole_links(events: &[Placed], mut parts: Vec<Part>) -> Vec<Part> {
    let mut links = events
        .iter()
        .filter(|(event, _)| matches!(event, Event::Start(Tag::Link { .. })))
        .map(|(_, at)| at)
        .peekable();
    for part in &mut parts {
        while links.next_if(|link| link.end <= part.at.start).is_some() {}
        if let Some(link) = links.peek()
            && link.start < part.at.start
            && link.end <= part.at.end
        {
            part.at.start = link.start;
        }
    }
    outermost(parts)
}

/// Where in `text` a mark may stand on a line of its own: with nothing after it, and before it
/// at most what begins a quote or a thing in a list.
fn lines_with_a_mark(text: &str) -> Vec<usize> {
    let mut all = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if let Some(before) = line.trim_end().strip_suffix(MARK)
            && (before.is_empty() || before.ends_with([' ', '\t', '>']))
            && before.chars().all(|c| {
                c.is_ascii_digit() || matches!(c, ' ' | '\t' | '>' | '-' | '+' | '*' | '.' | ')')
            })
        {
            all.push(at + before.len());
        }
        at += line.len();
    }
    all
}

/// `text` with an empty heading in the place of the mark at each of `marks`.
fn with_headings<'a>(text: &'a str, marks: &[usize]) -> Cow<'a, str> {
    if marks.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for mark in marks {
        out.push_str(&text[done..*mark]);
        out.push_str("##");
        done = mark + MARK.len();
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

/// Whether an event begins the heading that a mark on its own line was made into.
fn is_heading_at(event: &Event, at: &Range<usize>, marks: &[usize]) -> bool {
    matches!(
        event,
        Event::Start(Tag::Heading {
            level: HeadingLevel::H2,
            ..
        }) | Event::End(TagEnd::Heading(HeadingLevel::H2))
    ) && marks.binary_search(&at.start).is_ok()
}

/// The events without the headings that stand for a mark, and `refers` as it is then.
fn without_headings<'a>(
    events: Vec<Placed<'a>>,
    refers: Vec<(usize, Range<usize>)>,
    marks: &[usize],
) -> (Vec<Placed<'a>>, Vec<(usize, Range<usize>)>) {
    if marks.is_empty() {
        return (events, refers);
    }
    let mut kept: Vec<Placed<'a>> = Vec::with_capacity(events.len());
    let mut places = refers.into_iter().peekable();
    let mut refers = Vec::new();
    // The mark that stood right before.
    let mut mark = None;
    for (n, (event, at)) in events.into_iter().enumerate() {
        if is_heading_at(&event, &at, marks) {
            mark = Some(at);
            continue;
        }
        // Words on both sides of it, in a list whose things are no paragraphs.
        if let Some(mark) = mark.take()
            && is_words(&event, false)
            && kept
                .last()
                .is_some_and(|(before, _)| is_words(before, true))
        {
            kept.push((Event::HardBreak, mark));
        }
        if let Some((_, address)) = places.next_if(|(of, _)| *of == n) {
            refers.push((kept.len(), address));
        }
        kept.push((event, at));
    }
    (kept, refers)
}

/// Whether an event is words, or the first or the last (`last`) of an element among words.
fn is_words(event: &Event, last: bool) -> bool {
    match event {
        Event::Text(_) | Event::Code(_) | Event::InlineHtml(_) => true,
        Event::Start(tag) => !last && is_among_words(tag),
        Event::End(tag) => last && ends_among_words(*tag),
        _ => false,
    }
}

/// Where the empty lines of `text` begin, those of a quote (`>`) too, but not those that were
/// put in (`added`): a quote ends where its `>` does without one.
fn empty_lines(text: &str, added: &[Range<usize>]) -> Vec<usize> {
    let mut all = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.chars().all(|c| c.is_whitespace() || c == '>')
            && added
                .binary_search_by_key(&at, |piece| piece.start)
                .is_err()
        {
            all.push(at);
        }
        at += line.len();
    }
    all
}

/// A row of `|` that may hide something.
#[derive(Debug)]
struct Mark {
    run: Range<usize>,
    /// Whether it stands on a line of its own, where it opens or closes.
    alone: bool,
    /// What it does by Markdown's rule for `**`, and what it could do: open where there is
    /// something right after it, close where there is before it.
    does: Roles,
    could: Roles,
    /// How many empty lines are before it.
    paragraph: usize,
    /// Whether something was said since the mark before it.
    said: bool,
}

/// Whether a mark opens, and whether it closes.
#[derive(Clone, Copy, Debug)]
struct Roles {
    opens: bool,
    closes: bool,
}

impl Mark {
    /// Its own two of the row. (The third in a row is of the words.)
    fn opening(&self) -> Range<usize> {
        self.run.start..self.run.start + MARK.len()
    }

    fn closing(&self) -> Range<usize> {
        self.run.end - MARK.len()..self.run.end
    }
}

/// Whether a row of marks between these two characters opens, and whether it closes: by
/// Markdown's rule for `**`. After a space, a bracket or a quote, right before a word it opens,
/// and the other way around it closes; between two words, or two brackets, it can do both. So
/// it can between a bracket and a word of a script that has no spaces between its words
/// (`犯人は||「ヤス」||です`), for which that rule tells nothing. Where it can do both, a bracket
/// says which: words are in it, not beside it.
fn roles(before: Option<char>, after: Option<char>) -> Roles {
    let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let sign = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace() && !c.is_alphanumeric());
    let any = |c: Option<char>| space(c) || sign(c) || c.is_some_and(is_of_no_spaces);
    let opens = !space(after) && (!sign(after) || any(before));
    let closes = !space(before) && (!sign(before) || any(after));
    if opens && closes {
        let is_one = |of: &str| {
            [before, after]
                .into_iter()
                .flatten()
                .any(|c| of.contains(c))
        };
        match (
            is_one("([{<«“‘「『《〈【〔（［｛"),
            is_one(")]}>»”’」』》〉】〕）］｝"),
        ) {
            (true, false) => {
                return Roles {
                    opens,
                    closes: false,
                };
            }
            (false, true) => {
                return Roles {
                    opens: false,
                    closes,
                };
            }
            _ => {}
        }
    }
    Roles { opens, closes }
}

/// Whether a letter is of a script whose words have no spaces between them, or are written
/// right before others: those of Asia to the east of India.
fn is_of_no_spaces(c: char) -> bool {
    c.is_alphanumeric() && c >= '\u{e00}' && !('\u{1e00}'..'\u{2000}').contains(&c)
}

/// The marks of the message, in order: those on lines of their own (`alone`, as far as Markdown
/// reads them so), and those among its words.
fn marks(text: &str, events: &[Placed], alone: &[usize], empty_lines: &[usize]) -> Vec<Mark> {
    let either = Roles {
        opens: true,
        closes: true,
    };
    let lines = events
        .iter()
        .filter(|(event, at)| matches!(event, Event::Start(_)) && is_heading_at(event, at, alone))
        .map(|(_, at)| Mark {
            run: at.start..at.start + MARK.len(),
            alone: true,
            does: either,
            could: either,
            paragraph: 0,
            said: false,
        });
    let mut all: Vec<Mark> = lines.collect();
    let mut address = Address::default();
    // Whether something may be open, which is where what is hidden can end.
    let mut open = false;
    for (run, since) in runs(text, events) {
        let before = text[..run.start].chars().next_back();
        let after = text[run.end..].chars().next();
        let does = roles(before, after);
        let could = Roles {
            opens: after.is_some_and(|c| !c.is_whitespace()),
            closes: before.is_some_and(|c| !c.is_whitespace()),
        };
        // An address that is no link to Markdown is made one by the app that shows it.
        let in_address = address.before(text, run.start, since);
        let is_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
        let mut mark = |run: Range<usize>, first: bool, last: bool| {
            let here = |roles: Roles| Roles {
                opens: roles.opens && last && !in_address,
                closes: roles.closes && first,
            };
            let mark = Mark {
                run,
                alone: false,
                does: here(does),
                could: here(could),
                paragraph: 0,
                said: false,
            };
            if mark.does.closes && open {
                (address, open) = (Address::from(mark.run.end), false);
            }
            open |= mark.does.opens;
            all.push(mark);
        };
        match run.len() {
            2 | 3 if is_word(before) && is_word(after) => {}
            // Three of them: one is of the words.
            2 | 3 => mark(run, true, true),
            // Four: the end of one thing and the beginning of the next, or two in one another.
            4 => {
                let (one, other) = (run.start..run.start + 2, run.start + 2..run.end);
                let both = does.opens && does.closes;
                mark(one, true, !both);
                mark(other, !both, true);
            }
            _ => {}
        }
    }
    all.sort_by_key(|mark| mark.run.start);
    let mut end = 0;
    for mark in &mut all {
        mark.paragraph = empty_lines.partition_point(|line| *line < mark.run.start);
        mark.said = text[end..mark.run.start].contains(|c: char| !c.is_whitespace() && c != '>');
        end = mark.run.end;
    }
    all
}

/// Whether an address that is no link to Markdown is being written, followed through the
/// message from its start to its end.
#[derive(Default)]
struct Address {
    /// Where the word begins that is being written, and how far it was looked at.
    word: usize,
    seen: usize,
    is_one: bool,
}

impl Address {
    /// Nothing was written yet at `at`.
    fn from(at: usize) -> Self {
        Self {
            word: at,
            seen: at,
            is_one: false,
        }
    }

    /// Whether the word that ends at `at` is an address, where `since` is where there have been
    /// only words.
    fn before(&mut self, text: &str, at: usize, since: usize) -> bool {
        if since > self.word {
            *self = Self::from(since.min(at));
        }
        if let Some((space, c)) = text[self.seen..at]
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
        {
            *self = Self::from(self.seen + space + c.len_utf8());
        }
        // (The beginning of it may have been looked at already.)
        let from = text
            .floor_char_boundary(self.seen.saturating_sub(2))
            .max(self.word);
        self.is_one |= text[from..at].contains("://") || text[self.word..].starts_with("www.");
        self.seen = at;
        self.is_one
    }
}

/// Which of `marks` hide what stands between them: each that opens with the one that closes it.
fn pairs(marks: &[Mark]) -> Vec<(usize, usize)> {
    let all: Vec<usize> = (0..marks.len()).collect();
    let mut found = best_pairs(marks, &all, false);
    // What is left, by what it could be: a word in quotes that is hidden right before another
    // word (`||"so"||ne`) ends in a mark that by the rule can only open. None in a hidden part.
    let mut within = found.clone();
    within.sort_unstable();
    let mut end = None;
    let mut within = within.into_iter().peekable();
    let left: Vec<usize> = all
        .into_iter()
        .filter(|n| {
            while let Some((_, closes)) = within.next_if(|(opens, _)| opens <= n) {
                end = end.max(Some(closes));
            }
            end.is_none_or(|end| *n > end)
        })
        .collect();
    found.extend(best_pairs(marks, &left, true));
    found
}

/// The pairs among those of `marks` that are in `of`. A mark on a line of its own that is open
/// can be closed by the next such line, or by one at the end of words before that: which
/// leaves the fewest marks alone, and hides the most if that is the same.
fn best_pairs(marks: &[Mark], of: &[usize], by_what_could_be: bool) -> Vec<(usize, usize)> {
    let to_the_line = pairs_of(marks, of, by_what_could_be, true);
    let at_once = pairs_of(marks, of, by_what_could_be, false);
    if at_once.len() > to_the_line.len() {
        at_once
    } else {
        to_the_line
    }
}

fn pairs_of(
    marks: &[Mark],
    of: &[usize],
    could_be: bool,
    to_the_line: bool,
) -> Vec<(usize, usize)> {
    let last_line = of.iter().copied().rfind(|n| marks[*n].alone);
    let mut found = Vec::new();
    // The line that is open, and whether there is something in it; and the marks among words
    // that are, all in this paragraph.
    let mut line: Option<(usize, bool)> = None;
    let mut open: Vec<usize> = Vec::new();
    let mut paragraph = 0;
    for &n in of {
        let mark = &marks[n];
        if mark.paragraph != paragraph {
            open.clear();
            paragraph = mark.paragraph;
        }
        if let Some((_, said)) = &mut line {
            *said |= mark.said;
        }
        if mark.alone {
            match line {
                Some((opens, true)) => {
                    found.push((opens, n));
                    line = None;
                    open.clear();
                }
                // (Nothing between them: the lines that follow are what is hidden.)
                Some(_) => {}
                None => match open.first() {
                    Some(opens) => {
                        found.push((*opens, n));
                        open.clear();
                    }
                    None => line = Some((n, false)),
                },
            }
            continue;
        }
        if let Some((_, said)) = &mut line {
            *said = true;
        }
        let roles = if could_be { mark.could } else { mark.does };
        if roles.closes {
            if let Some(opens) = open.pop() {
                found.push((opens, n));
                continue;
            }
            if let Some((opens, _)) = line
                && marks[opens].paragraph == mark.paragraph
                && !(to_the_line && last_line > Some(n))
            {
                found.push((opens, n));
                line = None;
                continue;
            }
        }
        if roles.opens {
            open.push(n);
        }
    }
    found
}

/// Where the addresses are that only hidden links refer to, outside of what is hidden, with the
/// lines before them: the plain text goes without.
fn told_nowhere(
    text: &str,
    events: &[Placed],
    refers: &[(usize, Range<usize>)],
    parts: &[Part],
) -> Vec<Range<usize>> {
    let is_hidden = |at: &Range<usize>| {
        let n = parts.partition_point(|part| part.at.end < at.end);
        parts.get(n).is_some_and(|part| part.at.start <= at.start)
    };
    let mut all: Vec<(Range<usize>, bool)> = refers
        .iter()
        .map(|(n, address)| (address.clone(), is_hidden(&events[*n].1)))
        .collect();
    all.sort_by_key(|(address, hidden)| (address.start, *hidden));
    // (One that a link in sight refers to as well comes first, and stays.)
    all.dedup_by_key(|(address, _)| address.start);
    all.into_iter()
        .filter(|(address, hidden)| *hidden && !is_hidden(address))
        .map(|(address, _)| {
            let start = text[..address.start].trim_end().len();
            if start > 0 {
                return start..address.end;
            }
            let after = &text[address.end..];
            0..address.end + after.len() - after.trim_start().len()
        })
        .collect()
}

/// Whether a tag, or any of `text`, may be of the element that hides something.
fn names_the_element(text: &str) -> bool {
    const NAME: &[u8] = b"data-mx-spoiler";
    text.as_bytes()
        .windows(NAME.len())
        .any(|some| some.eq_ignore_ascii_case(NAME))
}

/// The rows of `|` in the words of the message, in order: not in code, in a picture's name, in
/// a table or in an address written as a link (`<https://…>`), and none that has a `\` before it.
/// With each, since where there have been only words before it.
fn runs(text: &str, events: &[Placed]) -> Vec<(Range<usize>, usize)> {
    let mut all: Vec<(Range<usize>, usize)> = Vec::new();
    let mut since = 0;
    let mut passed_over = 0_usize;
    let mut words_end = 0;
    for (event, at) in events {
        if matches!(event, Event::End(_) | Event::Code(_) | Event::InlineHtml(_)) {
            since = at.end;
        }
        match event {
            Event::Start(tag) if is_passed_over(tag) => passed_over += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image | TagEnd::Table) => {
                passed_over = passed_over.saturating_sub(1);
            }
            // (Of a link only the address has the kind of link at its start.)
            Event::End(TagEnd::Link) if text[at.clone()].starts_with('<') => {
                passed_over = passed_over.saturating_sub(1);
            }
            // (Words that were written otherwise, `&#124;`, are no marks.)
            Event::Text(words) if passed_over == 0 && text[at.clone()] == **words => {
                let escaped = at.start > words_end && text[..at.start].ends_with('\\');
                for (n, _) in words.match_indices('|') {
                    let place = at.start + n;
                    if n == 0 && escaped {
                        continue;
                    }
                    match all.last_mut() {
                        Some((run, _)) if run.end == place => run.end += 1,
                        _ => all.push((place..place + 1, since)),
                    }
                }
                words_end = at.end;
            }
            _ => {}
        }
    }
    all
}

/// Whether what an element holds is no place for marks.
fn is_passed_over(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::CodeBlock(_)
            | Tag::Image { .. }
            | Tag::Table(_)
            | Tag::Link {
                link_type: LinkType::Autolink | LinkType::Email,
                ..
            }
    )
}

/// The HTML tags that were typed among the words: for each that has the other one of its pair
/// in the same element of Markdown's, where that is.
struct Tags(HashMap<usize, usize>);

impl Tags {
    fn of(events: &[Placed]) -> Self {
        let mut pairs = HashMap::new();
        // What is open: a tag by its name, an element of Markdown's without one.
        let mut open: Vec<(usize, Option<&str>)> = Vec::new();
        for (n, (event, _)) in events.iter().enumerate() {
            match event {
                Event::Start(_) => open.push((n, None)),
                Event::End(_) => while open.pop().is_some_and(|(_, name)| name.is_some()) {},
                Event::InlineHtml(tag) => {
                    let Some(tag) = tag.strip_prefix('<') else {
                        continue;
                    };
                    let name = name_of(tag.trim_end_matches('>'));
                    if !tag.starts_with('/') {
                        open.push((n, Some(name)));
                        continue;
                    }
                    // (No app shows what is in more than a hundred others.)
                    let begun = open
                        .iter()
                        .rev()
                        .take(100)
                        .position(|(_, other)| other.is_none_or(|o| o.eq_ignore_ascii_case(name)))
                        .map(|above| open.len() - 1 - above);
                    if let Some(at) = begun
                        && open[at].1.is_some()
                    {
                        pairs.insert(n, open[at].0);
                        pairs.insert(open[at].0, n);
                        open.truncate(at);
                    }
                }
                _ => {}
            }
        }
        Self(pairs)
    }

    /// What tags that were typed as such hide (`<span data-mx-spoiler="why">`), which are then
    /// not to be seen themselves.
    fn hiding(&self, events: &[Placed], cuts: &mut Vec<Range<usize>>) -> Vec<Part> {
        let mut found = Vec::new();
        for (n, (event, at)) in events.iter().enumerate() {
            let Event::InlineHtml(tag) = event else {
                continue;
            };
            if begins_hiding(tag)
                && let Some(other) = self.0.get(&n)
            {
                let end = &events[*other].1;
                cuts.push(at.clone());
                cuts.push(end.clone());
                found.push(Part {
                    at: at.start..end.end,
                    opens: tag.to_string(),
                });
            }
        }
        cuts.sort_by_key(|cut| cut.start);
        found
    }

    /// Whether a tag that hides something was typed without its end in the same paragraph.
    fn open_ended(&self, events: &[Placed]) -> bool {
        events
            .iter()
            .enumerate()
            .any(|(n, (event, _))| match event {
                Event::Html(tags) => names_the_element(tags),
                Event::InlineHtml(tag) => begins_hiding(tag) && !self.0.contains_key(&n),
                _ => false,
            })
    }
}

/// Whether a tag that was typed as HTML is the first of the element that hides something.
fn begins_hiding(tag: &str) -> bool {
    let name = name_of(tag.trim_start_matches('<').trim_end_matches('>'));
    name.eq_ignore_ascii_case("span") && !tag.starts_with("</") && names_the_element(tag)
}

/// The message without what is in `cuts`, and each of `parts` in the element that hides it: in
/// more than one where it goes on in another paragraph, or in words that are bold from before
/// it on. An element among words holds no paragraphs, and one that ends in the middle of
/// another would hide less than was asked for.
fn hidden<'a>(
    text: &'a str,
    events: Vec<Placed<'a>>,
    tags: &Tags,
    cuts: &[Range<usize>],
    parts: &[Part],
) -> Vec<Event<'a>> {
    let places: Vec<Range<usize>> = events.iter().map(|(_, at)| at.clone()).collect();
    let part_of = |at: &Range<usize>| {
        let n = parts.partition_point(|part| part.at.end < at.end);
        parts
            .get(n)
            .filter(|part| part.at.start <= at.start && at.end <= part.at.end)
            .map(|_| n)
    };
    let mut out: Vec<Event<'a>> = Vec::with_capacity(events.len() + 2 * parts.len());
    // The part whose element is open.
    let mut open: Option<usize> = None;
    let mut say = |event: Event<'a>, part: Option<usize>, words: bool| {
        if open.is_some() && open != part {
            out.push(Event::InlineHtml(CLOSES.into()));
            open = None;
        }
        if open.is_none()
            && words
            && let Some(part) = part
        {
            out.push(Event::InlineHtml(parts[part].opens.clone().into()));
            open = Some(part);
        }
        out.push(event);
    };
    for (n, (event, at)) in events.into_iter().enumerate() {
        match event {
            Event::Text(words) => {
                let mut rest = at.clone();
                let within = cuts.partition_point(|cut| cut.start < at.start);
                for cut in cuts[within..].iter().take_while(|cut| cut.end <= at.end) {
                    let before = rest.start..cut.start;
                    rest.start = cut.end;
                    if !before.is_empty() {
                        let words = &text[before.clone()];
                        let part = part_of(&before);
                        say(Event::Text(words.into()), part, !words.trim().is_empty());
                    }
                }
                let (words, part) = if rest == at {
                    (words, part_of(&at))
                } else {
                    (CowStr::from(&text[rest.clone()]), part_of(&rest))
                };
                if !words.is_empty() {
                    let any = !words.trim().is_empty();
                    say(Event::Text(words), part, any);
                }
            }
            Event::Start(ref tag) => {
                let part = part_of(&at).filter(|_| is_among_words(tag));
                say(event, part, true);
            }
            Event::End(tag) => {
                say(event, part_of(&at).filter(|_| ends_among_words(tag)), false);
            }
            Event::InlineHtml(tag) => {
                if cuts
                    .binary_search_by_key(&at.start, |cut| cut.start)
                    .is_ok()
                {
                    continue;
                }
                let Some(part) = part_of(&at) else {
                    say(Event::InlineHtml(tag), None, false);
                    continue;
                };
                let name = name_of(tag.trim_start_matches('<').trim_end_matches('>'));
                let name = name.to_ascii_lowercase();
                let other = tags.0.get(&n).map(|other| &places[*other]);
                if name == "br" || tag.starts_with("<!--") {
                    say(Event::InlineHtml(tag), Some(part), false);
                } else if let Some(other) = other.filter(|_| among_hidden(&name)) {
                    // (Begun before what is hidden, or ended after it: that is not in it.)
                    let part = part_of(other).filter(|other| *other == part);
                    say(Event::InlineHtml(tag), part, true);
                } else {
                    // A tag that could end the element that hides it is shown as it was typed.
                    say(Event::Text(tag), Some(part), true);
                }
            }
            Event::Html(tag) if part_of(&at).is_some() => {
                say(Event::Text(tag), part_of(&at), true);
            }
            Event::Code(_) => say(event, part_of(&at), true),
            Event::HardBreak => say(event, part_of(&at), false),
            _ => say(event, None, false),
        }
    }
    if open.is_some() {
        out.push(Event::InlineHtml(CLOSES.into()));
    }
    out
}

/// Whether an element of Markdown's stands among the words.
fn is_among_words(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. }
    )
}

/// The same of its end.
fn ends_among_words(tag: TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image
    )
}

/// Whether an element that was typed as HTML can be in something hidden: it ends where its tag
/// does, and takes nothing along that is around it, as a link in a link does.
fn among_hidden(name: &str) -> bool {
    AMONG_WORDS.contains(&name) && !matches!(name, "a" | "img")
}

/// The HTML of what `ruma` makes of a message (`FormattedBody::markdown`): one paragraph goes
/// without the element for it, as the specification has it.
fn written(events: &[Event]) -> String {
    let one_paragraph = matches!(events.first(), Some(Event::Start(Tag::Paragraph)))
        && matches!(events.last(), Some(Event::End(TagEnd::Paragraph)))
        && !events[1..]
            .iter()
            .any(|event| matches!(event, Event::Start(tag) if !is_among_words(tag)));
    let events = if one_paragraph {
        &events[1..events.len() - 1]
    } else {
        events
    };
    let mut html = String::new();
    push_html(&mut html, events.iter().cloned());
    html
}

#[cfg(test)]
pub(crate) mod made;

#[cfg(test)]
mod tests {
    use super::{hiding, in_sight, made::takes_in_proportion, replaced};

    fn sent(text: &str) -> Option<(String, String)> {
        let hiding = hiding(text, false)?;
        Some((replaced(text, &hiding.parts, &hiding.cuts), hiding.html))
    }

    /// Written short: `[…]` for what is hidden.
    fn short(html: &str) -> String {
        html.replace("<span data-mx-spoiler>", "[")
            .replace("</span>", "]")
    }

    #[test]
    fn what_stands_between_marks_is_hidden() {
        for (text, plain, html) in [
            ("||the cat||", "[Spoiler]", "[the cat]"),
            ("it was ||Fin||.", "it was [Spoiler].", "it was [Fin]."),
            (
                "||a|| or ||b|| and c",
                "[Spoiler] or [Spoiler] and c",
                "[a] or [b] and c",
            ),
            // Right against other words, as languages without spaces have it.
            (
                "犯人は||ヤス||です",
                "犯人は[Spoiler]です",
                "犯人は[ヤス]です",
            ),
            // Two of them with nothing between.
            ("||a||||b||", "[Spoiler][Spoiler]", "[a][b]"),
            // Formatting inside it, and it in formatting.
            ("||**bold**||", "[Spoiler]", "[<strong>bold</strong>]"),
            (
                "||_a_ ~~b~~ `c`||",
                "[Spoiler]",
                "[<em>a</em> <del>b</del> <code>c</code>]",
            ),
            (
                "**so ||a|| b**",
                "**so [Spoiler] b**",
                "<strong>so [a] b</strong>",
            ),
            (
                "||see [kiln](https://example.org/a||b)||",
                "[Spoiler]",
                "[see <a href=\"https://example.org/a%7C%7Cb\">kiln</a>]",
            ),
            (
                "||https://example.org/a|| b",
                "[Spoiler] b",
                "[https://example.org/a] b",
            ),
            // Right after a link, which has its own end.
            (
                "[a](https://example.org)||b||",
                "[a](https://example.org)[Spoiler]",
                "<a href=\"https://example.org\">a</a>[b]",
            ),
            ("||5 < 6 & 7||", "[Spoiler]", "[5 &lt; 6 &amp; 7]"),
            // One `|` is of the words: there is no way to give a reason.
            ("||yes|no||", "[Spoiler]", "[yes|no]"),
            ("|||x| = 1||", "[Spoiler]", "[|x| = 1]"),
            ("||1 = |x|||", "[Spoiler]", "[1 = |x|]"),
            // One in another is hidden with it.
            ("||a ||b|| c||", "[Spoiler]", "[a b c]"),
            // Of more marks than there are pairs, those that are nearest to each other.
            ("a ||b then ||c||", "a ||b then [Spoiler]", "a ||b then [c]"),
            // What stands before and after a mark says whether it opens or closes: next to a
            // bracket or a quote it is to the side of the words.
            ("x||y (||the cat||)", "x||y ([Spoiler])", "x||y ([the cat])"),
            ("||it was \"||Fin||\"||", "[Spoiler]", "[it was \"Fin\"]"),
            ("||(||Fin||)||", "[Spoiler]", "[(Fin)]"),
            (
                "||so (||「ヤス」||) it was||",
                "[Spoiler]",
                "[so (「ヤス」) it was]",
            ),
            (
                "(||Fin||, ||Ann||)",
                "([Spoiler], [Spoiler])",
                "([Fin], [Ann])",
            ),
            ("||a ||b||||", "[Spoiler]", "[a b]"),
            // Those that could only be the other one, where they would be left over by that.
            ("||(foo)||bar", "[Spoiler]bar", "[(foo)]bar"),
            ("foo||(bar)||", "foo[Spoiler]", "foo[(bar)]"),
            ("||「ヤス」||です", "[Spoiler]です", "[「ヤス」]です"),
            (
                "犯人は||「ヤス」||です、||[a](https://example.org)||です",
                "犯人は[Spoiler]です、[Spoiler]です",
                "犯人は[「ヤス」]です、[<a href=\"https://example.org\">a</a>]です",
            ),
            // Between letters or digits it is "or".
            (
                "if a||b then ||c||d||",
                "if a||b then [Spoiler]",
                "if a||b then [c||d]",
            ),
        ] {
            let (body, formatted) = sent(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(
                (body.as_str(), short(&formatted).as_str()),
                (plain, html),
                "{text}"
            );
        }
    }

    #[test]
    fn what_is_no_pair_of_marks_stays_as_typed() {
        for text in [
            "||",
            "||||",
            "|| ||",
            "a || b",
            "a || b || c",
            "|| a ||",
            "||a ||",
            "|| a||",
            "||a",
            "a||",
            "x ||= y ||",
            "|a| and |b|",
            "|||||a|||||",
            // In code, and in a block of it.
            "`||a||`",
            "`a || b` and `||`",
            "```\n||a||\n```",
            "```\n||\n```\n||",
            "    ||a||",
            // Where it was said to be words.
            r"\||a\||",
            r"\|\|a\|\|",
            "&#124;&#124;a||",
            // In an address, a link to Markdown or not.
            "[a](https://example.org/||b||)",
            "<https://example.org/||b||>",
            "https://example.org/||b||c",
            "www.example.org/a||b||",
            "![||a||](https://example.org/b.png)",
            // In a table, whose lines it has.
            "| a || b |\n|---|---|---|\n| ||c|| | d | e |",
            "a||b||c\n---|---|---|---|---\n||d||",
            // Lines of marks with nothing between.
            "||\n\n||",
            "",
            // What programs have for "or".
            "true||false, or false||true",
            "grep a||echo b; grep c||echo d",
            "if (a||b||c) return",
            "5||6 7||8",
            // Over an empty line, in a quote too.
            "a ||b\n\nc|| d",
            "a ||b\n \t\nc|| d",
            "> a ||b\n>\n> c|| d",
            "||a\n\nb\n||",
            "||\na\n\nb||",
        ] {
            assert_eq!(sent(text), None, "{text}");
        }
    }

    /// An element that hides words holds no paragraphs, and does not end in the middle of
    /// another: all that was asked for is hidden.
    #[test]
    fn nothing_between_the_marks_is_shown() {
        for (text, plain, html) in [
            ("a ||b\nc|| d", "a [Spoiler] d", "a [b<br />\nc] d"),
            (
                "- ||b\n- c||\n- d",
                "- [Spoiler]\n- d",
                "<ul>\n<li>[b]</li>\n<li>[c]</li>\n<li>d</li>\n</ul>\n",
            ),
            (
                "> ||a\n> b|| c\nd",
                "> [Spoiler] c\nd",
                "<blockquote>\n<p>[a<br />\nb] c</p>\n</blockquote>\n<p>d</p>\n",
            ),
            (
                "**a ||b** c||",
                "**a [Spoiler]",
                "<strong>a [b]</strong>[ c]",
            ),
            (
                "||a **b|| c**",
                "[Spoiler] c**",
                "[a ]<strong>[b] c</strong>",
            ),
            (
                "||a\n```\nb\n```\nc||",
                "[Spoiler]",
                "<p>[a]</p>\n<pre><code>[b\n]</code></pre>\n<p>[c]</p>\n",
            ),
            // (A quote that ends without an empty line is no other paragraph.)
            (
                "||a\n> b\nc||",
                "[Spoiler]",
                "<p>[a]</p>\n<blockquote>\n<p>[b]</p>\n</blockquote>\n<p>[c]</p>\n",
            ),
            // The address of a link stands after its words.
            (
                "[a ||b](https://example.org) c|| d",
                "[Spoiler] d",
                "[<a href=\"https://example.org\">a b</a> c] d",
            ),
            // Elements typed as HTML: one that is not whole in it, and those that end more
            // than themselves.
            ("<u>a ||b</u> c||", "<u>a [Spoiler]", "<u>a [b]</u>[ c]"),
            (
                "||a <sub>b</sub><br>c||",
                "[Spoiler]",
                "[a <sub>b</sub><br>c]",
            ),
            (
                "||a </span> <div>b</div>||",
                "[Spoiler]",
                "[a &lt;/span&gt; &lt;div&gt;b&lt;/div&gt;]",
            ),
        ] {
            let (body, formatted) = sent(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(
                (body.as_str(), short(&formatted).as_str()),
                (plain, html),
                "{text}"
            );
        }
    }

    /// On lines of their own the marks hide what stands between them, whatever that is.
    #[test]
    fn marks_on_lines_of_their_own_hide_the_lines_between() {
        for (text, plain, html) in [
            ("||\na\nb\n||", "[Spoiler]", "[a<br />\nb]"),
            (
                "see:\n||\n- a\n- b\n||\nand c",
                "see:\n[Spoiler]\nand c",
                "<p>see:</p>\n<ul>\n<li>[a]</li>\n<li>[b]</li>\n</ul>\n<p>and c</p>\n",
            ),
            (
                "||\n```sh\n||\n```\n||",
                "[Spoiler]",
                "<pre><code class=\"language-sh\">[||\n]</code></pre>\n",
            ),
            (
                "||\n| a |\n|---|\n| b |\n||",
                "[Spoiler]",
                "<table><thead><tr><th>[a]</th></tr></thead><tbody>\n<tr><td>[b]</td></tr>\n</tbody></table>\n",
            ),
            // Over empty lines, and with code that begins a thing in a list.
            (
                "||\na\n\nb\n||\nc",
                "[Spoiler]\nc",
                "<p>[a]</p>\n<p>[b]</p>\n<p>c</p>\n",
            ),
            (
                "||\n- ```\n  the cat\n  ```\n||",
                "[Spoiler]",
                "<ul>\n<li>\n<pre><code>[the cat\n]</code></pre>\n</li>\n</ul>\n",
            ),
            (
                "||\n1. ```\n   the cat\n   ```\n||",
                "[Spoiler]",
                "<ol>\n<li>\n<pre><code>[the cat\n]</code></pre>\n</li>\n</ol>\n",
            ),
            // In a quote, in a list, and with the quote itself in them.
            (
                "> ||\n> a\n>\n> b\n> ||\n> c",
                "> [Spoiler]\n> c",
                "<blockquote>\n<p>[a]</p>\n<p>[b]</p>\n<p>c</p>\n</blockquote>\n",
            ),
            (
                "||\n> ```\n> code\n> ```\n||",
                "[Spoiler]",
                "<blockquote>\n<pre><code>[code\n]</code></pre>\n</blockquote>\n",
            ),
            (
                "- ||\n  a\n  ||\n- b",
                "- [Spoiler]\n- b",
                "<ul>\n<li>[a]</li>\n<li>b</li>\n</ul>\n",
            ),
            (
                "- x\n  ||\n  a\n  ||\n  y",
                "- x\n  [Spoiler]\n  y",
                "<ul>\n<li>x<br />\n[a]<br />\ny</li>\n</ul>\n",
            ),
            // With one of the two at the end of the words, or before them.
            ("||a\nb\n||", "[Spoiler]", "[a<br />\nb]"),
            ("||\na\nb||", "[Spoiler]", "[a<br />\nb]"),
            ("||\na||\n\nb", "[Spoiler]\n\nb", "<p>[a]</p>\n<p>b</p>\n"),
            // Others within them.
            (
                "||\na ||b|| c\n\n||d||\n||",
                "[Spoiler]",
                "<p>[a b c]</p>\n<p>[d]</p>\n",
            ),
            (
                "||\na\n||\nb\n||\nc\n||",
                "[Spoiler]\nb\n[Spoiler]",
                "<p>[a]</p>\n<p>b</p>\n<p>[c]</p>\n",
            ),
        ] {
            let (body, formatted) = sent(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(
                (body.as_str(), short(&formatted).as_str()),
                (plain, html),
                "{text}"
            );
        }
    }

    /// Who types the element itself hides the same, with a reason if they like.
    #[test]
    fn the_element_typed_as_it_is_hides_too() {
        let (plain, html) =
            sent("it was <span data-mx-spoiler=\"who\">the **cat**</span>!").unwrap();
        assert_eq!(plain, "it was [Spoiler]!");
        assert_eq!(
            html,
            "it was <span data-mx-spoiler=\"who\">the <strong>cat</strong></span>!"
        );
        // Over the marks, and half over them.
        assert_eq!(
            sent("<span data-mx-spoiler>a ||b|| c</span>").unwrap().0,
            "[Spoiler]"
        );
        let (plain, html) = sent("||a <span data-mx-spoiler>b|| c</span> d").unwrap();
        assert_eq!(
            (plain.as_str(), short(&html).as_str()),
            ("[Spoiler] d", "[a b c] d")
        );
        assert_eq!(sent("`<span data-mx-spoiler>` hides it"), None);
    }

    /// Where such an element ends elsewhere, or nowhere, each app makes of it what it can: the
    /// plain text tells nothing at all then.
    #[test]
    fn an_element_with_no_end_of_its_own_leaves_nothing_in_the_plain_text() {
        for text in [
            "a <span data-mx-spoiler>never closed",
            "a <SPAN DATA-MX-SPOILER>b\n\nc</SPAN>",
            "<span data-mx-spoiler>\nlines\n</span>",
            "a ||b|| <span\ndata-mx-spoiler='why'>c",
        ] {
            let (plain, html) = sent(text).unwrap();
            assert_eq!(plain, "[Spoiler]", "{text}");
            assert!(html.to_lowercase().contains("data-mx-spoiler"), "{text}");
        }
    }

    #[test]
    fn all_of_it_can_be_hidden() {
        for (text, html) in [
            ("a || b", "[a || b]"),
            ("a ||b|| c", "[a b c]"),
            ("a\n\n- b", "<p>[a]</p>\n<ul>\n<li>[b]</li>\n</ul>\n"),
            (
                "> a\nb",
                "<blockquote>\n<p>[a]</p>\n</blockquote>\n<p>[b]</p>\n",
            ),
        ] {
            let hiding = hiding(text, true).unwrap();
            assert_eq!(short(&hiding.html), html, "{text}");
            assert_eq!(replaced(text, &hiding.parts, &[]), "[Spoiler]");
        }
    }

    #[test]
    fn what_is_in_sight_is_the_rest() {
        assert_eq!(
            in_sight("||https://example.org/a|| by https://example.org/b"),
            "[Spoiler] by https://example.org/b"
        );
        assert_eq!(in_sight("a || b"), "a || b");
    }

    /// The address that a hidden link refers to stands elsewhere, and is not told there; nor
    /// is anybody asked for its page.
    #[test]
    fn the_address_a_hidden_link_refers_to_is_not_told() {
        for (text, plain) in [
            (
                "||see [the proof][1]||\n\n[1]: https://example.org/the-butler",
                "[Spoiler]",
            ),
            (
                "||see [the proof][]|| and\n\n[the proof]: <https://example.org/a> 'b'\n\nc",
                "[Spoiler] and\n\nc",
            ),
            ("[1]: https://example.org/a\n\n||[1]||", "[Spoiler]"),
            ("||\n![a][1]\n\n[1]: https://example.org/a\n||", "[Spoiler]"),
            (
                "||[a][1] [b][2]|| c\n\n[1]: https://example.org/a\n[2]: https://example.org/b",
                "[Spoiler] c",
            ),
            // One that others refer to as well was told already.
            (
                "||[a][1]|| [b][1]\n\n[1]: https://example.org/a",
                "[Spoiler] [b][1]\n\n[1]: https://example.org/a",
            ),
        ] {
            let (body, html) = sent(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(body, plain, "{text}");
            assert_eq!(in_sight(text), plain, "{text}");
            assert!(html.contains("example.org/"), "{text}: {html}");
        }
    }

    /// What it costs to read is in proportion to how long the message is: twice as long takes
    /// about twice as long.
    #[test]
    fn a_message_full_of_marks_is_read_in_proportion() {
        for one in [
            "||a",
            "||a ",
            " ||a",
            "||a||",
            "a|||||",
            "a||||",
            "é||",
            "(||a||)",
            "<u>||",
            "**||a",
            "||\n",
            "||\n\n",
            "a||\n",
            "\n||a\n||",
            "> ||a\n",
            "> ||\n",
            "- ||\n",
            "|| <span data-mx-spoiler>",
            "||[a] ",
            "https://a||",
        ] {
            let text = |length: usize| format!("[a]: b\n\n{}", one.repeat(length / one.len()));
            takes_in_proportion(one, &text, &|text| {
                let _ = sent(text);
            });
        }
    }
}
