//! Hiding something in a message as it is written (a spoiler), for which Markdown has no mark:
//! `||words||`, as in other chat apps, becomes the element Matrix has for it,
//! `<span data-mx-spoiler>words</span>`, which apps cover until their reader asks for it.
//!
//! The marks are looked for in what Markdown makes of the message, with where in it each part
//! was typed: so not in code, in the address of a link or among the cells of a table, and
//! never behind a `\`. They are read once, from the first to the last ([`pairs`]): one with
//! something right after it opens, and so does one at either end of a line; the next closes it,
//! whatever stands beside that and however many lines are between. What programs have for "or"
//! (`a || b`, `true||false`) hides nothing by itself, nor does a mark that is left alone. Where
//! it can be read in two ways, more is hidden: words that were meant to be hidden are not to be
//! told, and whoever wrote them sees what became of the message. Something hidden in what is
//! hidden has no meaning of its own. `||reason|words||` is no way to say why something is
//! hidden: whoever hides `yes|no` would show the first of the two to everyone.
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

use crate::{
    one_line::{AMONG_WORDS, name_of},
    quotes::Fence,
};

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
    /// The marks and the tags that hide those parts.
    pub(crate) marks: Vec<Range<usize>>,
}

/// `text`, typed as Markdown, with what stands between marks hidden, or all of it (`all`,
/// which is what `/spoiler` asks for); `None` where it hides nothing.
pub(crate) fn hiding(text: &str, all: bool) -> Option<Hiding> {
    if !all && !text.contains(MARK) && !names_the_element(text) {
        return None;
    }
    let (apart, typed) = set_apart(text);
    let text: &str = &apart;
    // The lines that hold a mark and nothing else are read as an empty heading (`##`), which is
    // as long, and stands by itself wherever a mark on its own line does: in a quote or a
    // list, right under words or a table. Where it is none (in code), the line is no mark.
    let alone = lines_with_a_mark(text);
    let headed = with_headings(text, &alone);
    let first = Read::of(&headed);
    let lines = first.events.iter();
    let mut lines: Vec<usize> = lines
        .filter(|(event, at)| matches!(event, Event::Start(_)) && is_heading_at(event, at, &alone))
        .map(|(_, at)| at.start)
        .collect();
    let marks = marks(&headed, runs(&headed, &first.events), &lines);
    let pairs = pairs(&marks);
    if pairs.is_empty() {
        lines.clear();
    }
    // The others are what was typed after all.
    let again;
    let Read { events, refers } = if lines.len() == alone.len() {
        first
    } else {
        again = with_headings(text, &lines);
        Read::of(&again)
    };
    let (events, refers) = without_headings(events, refers, &lines);
    let tags = Tags::of(&events);
    let mut cuts = Vec::new();
    let mut found = Vec::new();
    for (opens, closes) in pairs {
        // (Marks that were read as one in another go with them.)
        let within = marks[opens + 1..closes].iter();
        cuts.extend(
            within
                .filter(|mark| !mark.stands.is_or())
                .map(Mark::closing),
        );
        let (opens, closes) = (marks[opens].opening(), marks[closes].closing());
        found.push(Part {
            at: opens.start..closes.end,
            opens: OPENS.to_owned(),
        });
        cuts.extend([opens, closes]);
    }
    found.extend(tags.hiding(&events, &mut cuts));
    cuts.sort_by_key(|cut| cut.start);
    // (An element that ends elsewhere than in its own paragraph, or nowhere, hides what each app
    // makes of it.)
    if all || tags.open_ended(&events) {
        found.push(Part {
            at: 0..text.len(),
            opens: OPENS.to_owned(),
        });
    }
    let parts = with_whole_links(&events, outermost(found));
    if parts.is_empty() {
        return None;
    }
    let addresses = told_nowhere(text, &events, &refers, &parts);
    let html = written(&hidden(text, events, &tags, &cuts, &parts));
    let all_typed = |places: Vec<Range<usize>>| {
        let places = places.into_iter();
        places.map(|at| typed.range(&at)).collect()
    };
    Some(Hiding {
        html,
        parts: all_typed(parts.into_iter().map(|part| part.at).collect()),
        cuts: all_typed(addresses),
        marks: all_typed(cuts),
    })
}

/// The HTML that is made of `text` with nothing hidden: what its marks hide is there as any
/// other words. Where they hide nothing it is read as it goes, or as if they did (`apart`).
pub(crate) fn uncovered(text: &str, apart: bool) -> String {
    let html = if let Some(hiding) = hiding(text, false) {
        hiding.html
    } else {
        let read = if apart {
            set_apart(text).0
        } else {
            crate::quotes::ended(text)
        };
        let events = Read::of(&read).events.into_iter();
        written(&events.map(|(event, _)| event).collect::<Vec<_>>())
    };
    html.replace(OPENS, "").replace(CLOSES, "")
}

/// Where in `text` each thing is that stands by itself: a paragraph, a list, a table and so on.
pub(crate) fn blocks(text: &str) -> Vec<Range<usize>> {
    let (apart, typed) = set_apart(text);
    let mut deep = 0_usize;
    let mut all = Vec::new();
    for (event, at) in Read::of(&apart).events {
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

/// `text` with new lines put in where Markdown needs one to read it as it is meant, and from
/// the places in that to those in what was typed.
fn set_apart(text: &str) -> (Cow<'_, str>, Typed) {
    let (ended, quotes) = crate::quotes::ended_where(text);
    let (apart, lines) = lines_apart(&ended);
    let typed = Typed([Added::of(&lines), Added::of(&quotes)]);
    (apart.map_or(ended, Cow::Owned), typed)
}

/// `text` with a new line between a mark and a block of code that begins or ends on the same
/// line, and with an empty one between a table and a line right under it that is not one of its
/// rows: one that begins with a mark, or not with a bar where the first of them does. (With
/// where that is; `None` where there is nothing of it.)
fn lines_apart(text: &str) -> (Option<String>, Vec<Range<usize>>) {
    let mut out = String::new();
    let mut added = Vec::new();
    let (mut done, mut at) = (0, 0);
    let mut code: Option<Fence> = None;
    let mut never_ends = false;
    // In a table: whether its first line begins with a bar.
    let mut table: Option<bool> = None;
    let mut before = "";
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let (kind, mut said) = line.split_at(block_marks(line));
        let mut put_in = |place: usize, new: &str| {
            out.push_str(&text[done..place]);
            added.push(out.len()..out.len() + new.len());
            out.push_str(new);
            done = place;
        };
        // (In the same quote, and under the same thing in a list.)
        let quote = |c: char| if c == '>' { '>' } else { ' ' };
        let next_line: String = std::iter::once('\n')
            .chain(kind.chars().map(quote))
            .collect();
        if let Some(fence) = &code {
            if let Some(end) = end_of(fence, said).filter(|end| *end < said.len()) {
                put_in(start + kind.len() + end, &next_line);
                said = &said[..end];
            }
        } else {
            if let Some(bars) = table
                && !said.trim().is_empty()
                && (said.starts_with(MARK) || (bars && !said.starts_with('|')))
            {
                put_in(start, &format!("{}\n", kind.replace(|c| c != '>', "")));
                table = None;
            }
            if let Some(first) = said.strip_prefix(MARK).filter(|_| !never_ends)
                && let Some(fence) = Fence::opened_by(first)
            {
                let mut lines = text[at..].lines();
                if lines.any(|line| end_of(&fence, &line[block_marks(line)..]).is_some()) {
                    put_in(start + kind.len() + MARK.len(), &next_line);
                    said = first;
                } else {
                    never_ends = true;
                }
            }
        }
        crate::quotes::follow_code(&mut code, said);
        if said.trim().is_empty() || code.is_some() {
            table = None;
        } else if before.contains('|')
            && said.contains('|')
            && said.contains('-')
            && said.trim().chars().all(|c| "|-: \t".contains(c))
        {
            table = Some(before.starts_with('|'));
        }
        before = said;
    }
    if added.is_empty() {
        return (None, added);
    }
    out.push_str(&text[done..]);
    (Some(out), added)
}

/// How much of what a line says ends this block of code, if it does: all of it, or what stands
/// before a mark.
fn end_of(fence: &Fence, said: &str) -> Option<usize> {
    let end = said.find(MARK).unwrap_or(said.len());
    fence.closed_by(&said[..end]).then_some(end)
}

/// How much of the beginning of a line says what kind of a line it is: `> `, `- `, `1. `, `# `.
pub(crate) fn block_marks(line: &str) -> usize {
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

/// From the places in a message with something put in to those in what was typed: once for each
/// time something was, the last first.
struct Typed([Added; 2]);

impl Typed {
    fn range(&self, at: &Range<usize>) -> Range<usize> {
        let place = |at: usize| self.0.iter().fold(at, |at, added| added.without(at));
        place(at.start)..place(at.end)
    }
}

/// Of each piece that was put in: where it ends, and how much was put in up to there.
struct Added(Vec<(Range<usize>, usize)>);

impl Added {
    fn of(added: &[Range<usize>]) -> Self {
        let mut sum = 0;
        let added = added.iter().map(|piece| {
            sum += piece.len();
            (piece.clone(), sum)
        });
        Self(added.collect())
    }

    fn without(&self, at: usize) -> usize {
        let before = self.0.partition_point(|(piece, _)| piece.end <= at);
        let whole = before.checked_sub(1).map_or(0, |n| self.0[n].1);
        let within = self
            .0
            .get(before)
            .map_or(0, |(piece, _)| at.saturating_sub(piece.start));
        at - whole - within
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
            && block_marks(before) == before.len()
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

/// A mark that may hide something.
struct Mark {
    /// The row of `|` it is in. (Of three in a row one is of the words.)
    run: Range<usize>,
    stands: Stands,
    /// Whether it opens where nothing is open.
    opens: bool,
    /// Whether it stands at the beginning of its line, or at the end of it.
    first: bool,
    last: bool,
    /// How many of the stretches before it, from mark to mark, say something.
    said: usize,
}

/// What stands on both sides of a mark, as far as that says what it is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    /// After a space or an opening bracket, right before something.
    Begins,
    /// Right after something, before a space, a closing bracket or a stop.
    Ends,
    /// Among spaces, or between two letters or digits of ASCII: as programs have it for "or".
    Apart,
    Between,
    /// Right after something and right before something else, or at the end of a line.
    Either,
}

impl Stands {
    fn between(before: &str, after: &str) -> Self {
        let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let is_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
        let is_in = |signs: &str, c: Option<char>| c.is_some_and(|c| signs.contains(c));
        // (A quote, or a mark for bold words, can be on either side of them: what is beyond it
        // says which. Another mark there is after words.)
        let sides = ['"', '\'', '*', '_', '~'];
        let outer = before.trim_end_matches(sides).chars().next_back();
        let inner = after.trim_start_matches(sides).chars().next();
        let begins = space(outer) || is_in("([{<«“‘「『《〈【〔（［｛", outer);
        let ends = space(inner) || is_in(")]}>»”’」』》〉】〕）］｝.,;:!?…、。，！？|", inner);
        let (before, after) = (before.chars().next_back(), after.chars().next());
        match (space(before), space(after)) {
            (true, true) => Self::Apart,
            (false, _) if ends => Self::Ends,
            _ if begins && !ends => Self::Begins,
            _ if is_word(before) && is_word(after) => Self::Between,
            _ => Self::Either,
        }
    }

    /// Whether it may be what programs have for "or".
    fn is_or(self) -> bool {
        matches!(self, Self::Apart | Self::Between)
    }
}

impl Mark {
    /// Its own two of the row.
    fn opening(&self) -> Range<usize> {
        self.run.start..self.run.start + MARK.len()
    }

    fn closing(&self) -> Range<usize> {
        self.run.end - MARK.len()..self.run.end
    }
}

/// The marks of the message, in order: of the `rows` of `|` among its words, and those on `lines`
/// of their own.
fn marks(text: &str, rows: Vec<Range<usize>>, lines: &[usize]) -> Vec<Mark> {
    let mut all: Vec<Range<usize>> = lines.iter().map(|at| *at..at + MARK.len()).collect();
    for row in rows {
        match row.len() {
            2 | 3 => all.push(row),
            // Four: the end of one thing and the beginning of the next.
            4 => {
                let half = row.start + MARK.len();
                all.extend([row.start..half, half..row.end]);
            }
            _ => {}
        }
    }
    all.sort_by_key(|run| run.start);
    let mut marks: Vec<Mark> = Vec::with_capacity(all.len());
    for run in all {
        let (end, said) = marks
            .last()
            .map_or((0, 0), |mark| (mark.run.end, mark.said));
        let since = &text[end..run.start];
        let says = since.contains(|c: char| !c.is_whitespace() && c != '>');
        let line = since.rfind('\n').map(|at| end + at + 1);
        let line = line.or(marks.is_empty().then_some(0));
        let first = line.is_some_and(|at| at + block_marks(&text[at..run.start]) == run.start);
        let below = text[run.end..].trim_start_matches([' ', '\t', '\r']);
        let last = below.is_empty() || below.starts_with('\n');
        let mut stands = Stands::between(&text[..run.start], &text[run.end..]);
        // At either end of a line it can open and close, with a space beside it too.
        if (first && stands == Stands::Ends) || ((first || last) && stands == Stands::Apart) {
            stands = Stands::Either;
        }
        marks.push(Mark {
            stands,
            opens: match stands {
                Stands::Ends if last => !below.is_empty(),
                Stands::Ends => !text[run.end..].starts_with(char::is_whitespace),
                _ => stands != Stands::Apart,
            },
            first,
            last,
            said: said + usize::from(says),
            run,
        });
    }
    marks
}

/// Which of `marks` hide what stands between them: each that opens, with the one that closes
/// it. That is the next one, whatever it stands beside, unless
/// - nothing was said between them;
/// - both stand between letters (`true||false, false||true`). One there also gives way to the
///   next that begins something, if that can be closed (`a||b, ||c||`);
/// - the one that is open ends a line, and one further on begins a line and can only close:
///   marks among the words of the lines between them are of what is hidden then;
/// - it begins a line and what is on it, and others follow: as where each of some paragraphs has
///   a mark before it, and only the last one after it too.
///
/// The one that closes may be what programs have for "or" in what was to be hidden
/// (`||a || b||`). So every other one closes it too then, until one that can only have ended
/// something, or one right after the "or" that begins something (`||a || and ||b||`). And one that only ends something with nothing open, or the last one if it is
/// left open, says that an odd one was read before it (`||a ||b|| c||`): all is hidden up to it
/// then, from the last that can only have begun something, or from the first.
fn pairs(marks: &[Mark]) -> Vec<(usize, usize)> {
    let mut found: Vec<(usize, usize)> = Vec::new();
    let mut open: Option<usize> = None;
    let mut may_be_or = false;
    let ends_lines = |mark: &Mark| mark.first && mark.stands == Stands::Either;
    let last_lines = marks.iter().rposition(ends_lines);
    let left_over = |n: usize, found: &mut Vec<(usize, usize)>| {
        while let Some((opens, _)) = found.pop() {
            if marks[opens].stands == Stands::Begins || found.is_empty() {
                found.push((opens, n));
                break;
            }
        }
    };
    for (n, mark) in marks.iter().enumerate() {
        let follow = n + 1 < marks.len();
        if let Some(opens) = open {
            let between = marks[opens].stands == Stands::Between;
            let begins = mark.stands == Stands::Begins && follow;
            let goes_on = mark.said == marks[opens].said
                || (between && mark.stands == Stands::Between)
                || (marks[opens].last && !ends_lines(mark) && last_lines > Some(n))
                || (!marks[opens].last && mark.first && begins);
            if between && begins {
                open = Some(n);
            } else if !goes_on {
                found.push((opens, n));
                open = None;
                may_be_or = mark.stands.is_or();
            }
        } else if may_be_or
            && let Some((_, closes)) = found.last_mut()
            && (mark.stands != Stands::Begins || !marks[*closes].stands.is_or())
        {
            *closes = n;
            may_be_or = mark.stands != Stands::Ends;
        } else if mark.stands == Stands::Ends && !found.is_empty() {
            left_over(n, &mut found);
        } else if mark.opens {
            open = Some(n);
        }
    }
    if let Some(n) = open
        && (marks[n].stands == Stands::Either || may_be_or)
    {
        left_over(n, &mut found);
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
fn runs(text: &str, events: &[Placed]) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = Vec::new();
    let mut passed_over = 0_usize;
    let mut words_end = 0;
    for (event, at) in events {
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
                        Some(run) if run.end == place => run.end += 1,
                        _ => all.push(place..place + 1),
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
    use super::{CLOSES, OPENS, hiding, in_sight, made::takes_in_proportion, replaced};

    fn sent(text: &str) -> Option<(String, String)> {
        let hiding = hiding(text, false)?;
        Some((replaced(text, &hiding.parts, &hiding.cuts), hiding.html))
    }

    /// Written short: `[…]` for what is hidden.
    fn short(html: &str) -> String {
        html.replace("<span data-mx-spoiler>", "[")
            .replace("</span>", "]")
    }

    /// Each of these is typed so, has this plain text and this HTML (written [`short`]).
    fn each_goes_as(all: &[(&str, &str, &str)]) {
        for (text, plain, html) in all {
            let (body, formatted) = sent(text).unwrap_or_default();
            assert_eq!((&*body, &*short(&formatted)), (*plain, *html), "{text}");
        }
    }

    #[test]
    fn what_stands_between_marks_is_hidden() {
        each_goes_as(&[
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
            // With a space inside them: the next mark closes it, and at the beginning of a line
            // it opens so too.
            ("||the cat || and", "[Spoiler] and", "[the cat ] and"),
            ("|| the cat ||", "[Spoiler]", "[ the cat ]"),
            ("||the cat ||and", "[Spoiler]and", "[the cat ]and"),
            (
                "(||the cat ||) 犯人は||ヤス||です",
                "([Spoiler]) 犯人は[Spoiler]です",
                "([the cat ]) 犯人は[ヤス]です",
            ),
            (
                "||the cat ||and ||the dog||",
                "[Spoiler]and [Spoiler]",
                "[the cat ]and [the dog]",
            ),
            // One before each line, or each paragraph.
            (
                "||a\n||b\n||c|| d",
                "[Spoiler] d",
                "[a<br />\nb<br />\nc] d",
            ),
            ("||a\nb\n||c", "[Spoiler]c", "[a<br />\nb<br />\n]c"),
        ]);
    }

    /// Of more marks than there are pairs those in what is hidden go with it: one in another, and
    /// what programs have for "or".
    #[test]
    fn marks_that_are_too_many_are_hidden_too() {
        each_goes_as(&[
            ("||a ||b|| c||", "[Spoiler]", "[a b c]"),
            ("a ||b then ||c||", "a [Spoiler]", "a [b then c]"),
            ("||it was \"||Fin||\"||", "[Spoiler]", "[it was \"Fin\"]"),
            ("||(||Fin||)||", "[Spoiler]", "[(Fin)]"),
            (
                "犯人は||so (||「ヤス」||) it was||です ||a||",
                "犯人は[Spoiler]",
                "犯人は[so (「ヤス」) it wasです a]",
            ),
            (
                "||a || b||, c || d",
                "[Spoiler], c || d",
                "[a || b], c || d",
            ),
            ("||a||b then c||d||", "[Spoiler]", "[a||b then c||d]"),
            ("||a|| b||", "[Spoiler]", "[a b]"),
            (
                "犯人は||a || ヤス||です",
                "犯人は[Spoiler]です",
                "犯人は[a || ヤス]です",
            ),
            // One between letters gives way to one that begins something, if that is closed.
            ("x||y (||the cat||)", "x||y ([Spoiler])", "x||y ([the cat])"),
            (
                "it is||the cat ||and so on",
                "it is[Spoiler]and so on",
                "it is[the cat ]and so on",
            ),
            (
                "(||Fin||, ||Ann||)",
                "([Spoiler], [Spoiler])",
                "([Fin], [Ann])",
            ),
            ("||a ||b||||", "[Spoiler]", "[a b]"),
            ("so||||a|| b", "so[Spoiler] b", "so[a] b"),
            // Next to a bracket.
            ("||(foo)||bar", "[Spoiler]bar", "[(foo)]bar"),
            ("foo||(bar)||", "foo[Spoiler]", "foo[(bar)]"),
            ("||「ヤス」||です", "[Spoiler]です", "[「ヤス」]です"),
            (
                "犯人は||「ヤス」||です、||[a](https://example.org)||です",
                "犯人は[Spoiler]です、[Spoiler]です",
                "犯人は[「ヤス」]です、[<a href=\"https://example.org\">a</a>]です",
            ),
            (
                "https://example.org:||b||",
                "https://example.org:[Spoiler]",
                "https://example.org:[b]",
            ),
            (
                "(https://example.org)||b||",
                "(https://example.org)[Spoiler]",
                "(https://example.org)[b]",
            ),
            // Code that is not said to be code.
            (
                "foo()||bar()||baz()",
                "foo()[Spoiler]baz()",
                "foo()[bar()]baz()",
            ),
            // Between letters or digits it is "or".
            (
                "if a||b then ||c||d||",
                "if a||b then [Spoiler]",
                "if a||b then [c||d]",
            ),
        ]);
    }

    /// Whatever stands beside the marks and however much is between them: what is meant to be
    /// hidden is.
    #[test]
    fn marks_hide_over_empty_lines_and_right_beside_words() {
        each_goes_as(&[
            // Over an empty line.
            (
                "||Jon dies.\n\nThen he comes back.||",
                "[Spoiler]",
                "<p>[Jon dies.]</p>\n<p>[Then he comes back.]</p>\n",
            ),
            (
                "The ending: ||Jon dies.\n\nHe returns.||",
                "The ending: [Spoiler]",
                "<p>The ending: [Jon dies.]</p>\n<p>[He returns.]</p>\n",
            ),
            (
                "||Title:\n\n1. one\n2. two\n||",
                "[Spoiler]",
                "<p>[Title:]</p>\n<ol>\n<li>[one]</li>\n<li>[two]</li>\n</ol>\n",
            ),
            (
                "||\nJon dies.\n\nback||",
                "[Spoiler]",
                "<p>[Jon dies.]</p>\n<p>[back]</p>\n",
            ),
            (
                "||Jon dies.\n\nback\n||",
                "[Spoiler]",
                "<p>[Jon dies.]</p>\n<p>[back]</p>\n",
            ),
            (
                "> a ||b\n>\n> c|| d",
                "> a [Spoiler] d",
                "<blockquote>\n<p>a [b]</p>\n<p>[c] d</p>\n</blockquote>\n",
            ),
            // Right against a letter or a digit.
            (
                "It was ||Snape||s fault",
                "It was [Spoiler]s fault",
                "It was [Snape]s fault",
            ),
            (
                "||Voldemort||en de rest",
                "[Spoiler]en de rest",
                "[Voldemort]en de rest",
            ),
            (
                "||the butler did it||and nobody saw",
                "[Spoiler]and nobody saw",
                "[the butler did it]and nobody saw",
            ),
            (
                "he said||the butler did it||",
                "he said[Spoiler]",
                "he said[the butler did it]",
            ),
            ("S01E02||Fin||", "S01E02[Spoiler]", "S01E02[Fin]"),
            ("||42||km", "[Spoiler]km", "[42]km"),
            ("||Ann||Bob", "[Spoiler]Bob", "[Ann]Bob"),
            (
                "||Ann||, ||Bob||s dog",
                "[Spoiler], [Spoiler]s dog",
                "[Ann], [Bob]s dog",
            ),
            // Around lines, with words on the line of one of the two.
            (
                "Kijk: ||\nsecret\n||",
                "Kijk: [Spoiler]",
                "Kijk: <br />\n[secret]",
            ),
            (
                "||\nsecret\n|| nice right?",
                "[Spoiler] nice right?",
                "[secret<br />\n] nice right?",
            ),
            ("||\nsecret\n||.", "[Spoiler].", "[secret<br />\n]."),
        ]);
    }

    #[test]
    fn what_is_no_pair_of_marks_stays_as_typed() {
        for text in [
            "||",
            "||||",
            "|| ||",
            "a || b",
            "a || b || c",
            "a || b ||",
            "||a",
            "a||",
            "a|| b||",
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
            "![||a||](https://example.org/b.png)",
            // In a table, whose lines it has.
            "| a || b |\n|---|---|---|\n| ||c|| | d | e |",
            "a||b||c\n---|---|---|---|---\nd||e||f",
            // Lines of marks with nothing between.
            "||\n\n||",
            // Against a block of code that never ends.
            "||```\na\n\nb",
            "",
            // What programs have for "or".
            "true||false, or false||true",
            "grep a||echo b; grep c||echo d",
            "if (a||b||c) return",
            "5||6 7||8",
        ] {
            assert_eq!(sent(text), None, "{text}");
        }
    }

    /// An element that hides words holds no paragraphs, and does not end in the middle of
    /// another: all that was asked for is hidden.
    #[test]
    fn nothing_between_the_marks_is_shown() {
        each_goes_as(&[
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
        ]);
    }

    /// On lines of their own the marks hide what stands between them, whatever that is.
    #[test]
    fn marks_on_lines_of_their_own_hide_the_lines_between() {
        each_goes_as(&[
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
                "||\n犯人は||ヤス||です\n||",
                "[Spoiler]",
                "[犯人はヤスです]",
            ),
            (
                "see: ||\n犯人は||ヤス||です\n|| and\n\n||\na\n||",
                "see: [Spoiler] and\n\n[Spoiler]",
                "<p>see: <br />\n[犯人はヤスです<br />\n] and</p>\n<p>[a]</p>\n",
            ),
            (
                "||\na\n||\nb\n||\nc\n||",
                "[Spoiler]\nb\n[Spoiler]",
                "<p>[a]</p>\n<p>b</p>\n<p>[c]</p>\n",
            ),
        ]);
    }

    /// Where Markdown would read a mark as code, or as a row of the table above it.
    #[test]
    fn marks_beside_code_and_under_a_table_hide_too() {
        each_goes_as(&[
            // Against a block of code, on the same line.
            (
                "||```\nsecret\n```||",
                "[Spoiler]",
                "<pre><code>[secret\n]</code></pre>\n",
            ),
            (
                "> ||so:\n> ```sh\n> a || b\n> ```|| c",
                "> [Spoiler] c",
                "<blockquote>\n<p>[so:]</p>\n<pre><code class=\"language-sh\">[a || b\n]</code></pre>\n<p> c</p>\n</blockquote>\n",
            ),
            (
                "||a||\n||```\nb\n\n||c||",
                "[Spoiler]\n[Spoiler]",
                "<p>[a]<br />\n[```<br />\nb]</p>\n<p>[c]</p>\n",
            ),
            // Right under a table, of which it is no row.
            (
                "| a |\n|---|\n| b |\n||secret||",
                "| a |\n|---|\n| b |\n[Spoiler]",
                "<table><thead><tr><th>a</th></tr></thead><tbody>\n<tr><td>b</td></tr>\n</tbody></table>\n<p>[secret]</p>\n",
            ),
            (
                "> | a | b | c |\n> |---|---|---|\n> see ||the cat||\n> and",
                "> | a | b | c |\n> |---|---|---|\n> see [Spoiler]\n> and",
                "<blockquote>\n<table><thead><tr><th>a</th><th>b</th><th>c</th></tr></thead><tbody>\n</tbody></table>\n<p>see [the cat]<br />\nand</p>\n</blockquote>\n",
            ),
            (
                "||\n| a |\n|---|\n| b |\n|| c",
                "[Spoiler] c",
                "<table><thead><tr><th>[a]</th></tr></thead><tbody>\n<tr><td>[b]</td></tr>\n</tbody></table>\n<p> c</p>\n",
            ),
        ]);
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

    /// Where such an element ends elsewhere, or nowhere, each app would make of it what it can:
    /// all of the message is hidden then.
    #[test]
    fn an_element_with_no_end_of_its_own_hides_all() {
        for text in [
            "a <span data-mx-spoiler>never closed",
            "a <SPAN DATA-MX-SPOILER>b\n\nc</SPAN>",
            "<span data-mx-spoiler>\nlines\n</span>",
            "a ||b|| <span\ndata-mx-spoiler='why'>c",
            "The ending<span data-mx-spoiler>Jon dies.\n\nHe returns.</span>",
        ] {
            let (plain, html) = sent(text).unwrap();
            assert_eq!(plain, "[Spoiler]", "{text}");
            // (Between the elements that hide it only a paragraph begins or ends.)
            for piece in html.split(OPENS) {
                let shown = piece.rsplit_once(CLOSES).map_or(piece, |(_, shown)| shown);
                assert!(
                    ["", "<p>", "</p>\n<p>", "</p>\n"].contains(&shown),
                    "{html}"
                );
            }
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
            "||```\n",
            "||```\na\n```||\n",
            "| a |\n|---|\n||b||\n",
            "\"\"\"||",
            "||a||b || c ",
            "https://a||",
        ] {
            let text = |length: usize| format!("[a]: b\n\n{}", one.repeat(length / one.len()));
            takes_in_proportion(one, &text, &|text| {
                let _ = sent(text);
            });
        }
    }
}
