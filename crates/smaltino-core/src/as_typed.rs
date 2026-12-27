//! What goes into the box to correct a message that hides something (a spoiler).
//!
//! Its plain text goes without the words that are hidden (`spoilers.rs`), so it is written
//! back from its HTML, as the Markdown that makes the same message: with the marks for what is
//! hidden and for all else. That is not always letter for letter what was typed (a list may
//! have been begun with `*`), but it is the same message. So is one that another app wrote,
//! whose plain text may have the words with nothing that says they are to be hidden: corrected
//! from that, it would tell them.

use std::fmt::Write as _;

use matrix_sdk::ruma::events::Mentions;

use crate::{
    one_line::{AMONG_WORDS, Part, attribute, name_of, parts, read},
    spoilers::{CLOSES, MARK, OPENS},
};

/// How a message is written: each way says what the one before it may not.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Way {
    /// With a `\` before all that Markdown could take for a mark of its own (but in no address,
    /// which it would break).
    escaped: bool,
    /// Slanted words between `*`, which also stands in the middle of a word, and not between
    /// `_`, as the formatting bar has them.
    stars: bool,
    /// What is hidden among words in the element for it, which can stand where `||` hides
    /// nothing: in the middle of a word or of an address.
    element: bool,
}

/// The ways, the one that reads best first.
const WAYS: [Way; 5] = {
    let plain = Way {
        escaped: false,
        stars: false,
        element: false,
    };
    let stars = Way {
        stars: true,
        ..plain
    };
    [
        plain,
        stars,
        Way {
            element: true,
            ..stars
        },
        Way {
            escaped: true,
            ..stars
        },
        Way {
            escaped: true,
            stars: true,
            element: true,
        },
    ]
};

/// How many characters that could be marks a message is read as it is with: row upon row of
/// marks that open nothing Markdown reads far slower than as fast as they are many.
const MANY_MARKS: usize = 1000;

/// About how many characters that could be marks there are in `words`: also those that begin
/// something in a list, which can be in one another without end.
fn marks_in(words: &str) -> usize {
    let one = words
        .bytes()
        .filter(|c| b"\\`*_[]<>~|-+".contains(c))
        .count();
    let numbers = words.as_bytes().windows(2);
    one + numbers
        .filter(|two| two[0].is_ascii_digit() && matches!(two[1], b'.' | b')'))
        .count()
}

/// The Markdown that makes the message of this (safe) HTML, which hides something; `None`
/// where what it hides would not all be hidden again, or where that would take far more room
/// than the message does (`"> > > "` before each of its lines: a stranger may have sent it).
/// `mentioned` is whom it is said to mention.
pub(crate) fn as_typed(html: &str, mentioned: Option<&Mentions>) -> Option<String> {
    let most = 4 * html.len() + 4096;
    let said = Shape::of(html);
    let few = marks_in(&said.letters) <= MANY_MARKS;
    let mut best: Option<(Likeness, String)> = None;
    for way in WAYS {
        if !(way.escaped || few) {
            continue;
        }
        let mut writer = Writer::new(way, mentioned, most);
        writer.links &= few;
        let Some(typed) = writer.write(html) else {
            // (No way takes much less room than another.)
            break;
        };
        let again = Shape::of(&crate::timeline::made_of(&typed));
        let Some(likeness) = said.like(&again) else {
            continue;
        };
        if best.as_ref().is_none_or(|(before, _)| likeness > *before) {
            best = Some((likeness, typed));
        }
        if likeness == Likeness::Same {
            break;
        }
    }
    best.map(|(_, typed)| typed)
}

/// Whether the message of this HTML says the same as `was`, with the same links, and hides at
/// least as much of it; with other signs in it, or without, that are marks in one message and
/// words in another.
pub(crate) fn hides_as_much(was: &str, html: &str) -> bool {
    let links = |html| {
        let tags = parts(html).filter_map(|part| match part {
            Part::Tag(tag) => attribute(tag, "href"),
            Part::Words(_) => None,
        });
        tags.map(str::to_owned).collect::<Vec<_>>()
    };
    let said = |html| {
        let shape = Shape::of(html);
        let letters = shape.letters.chars().zip(shape.hidden);
        letters
            .filter(|(c, _)| !"|*_~`".contains(*c))
            .collect::<Vec<_>>()
    };
    let (before, now) = (said(was), said(html));
    let mut both = before.iter().zip(&now);
    links(was) == links(html)
        && before.len() == now.len()
        && both.all(|(before, now)| before.0 == now.0 && before.1 <= now.1)
}

/// How far a message that was made again is the same.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Likeness {
    /// Its words are, and more of them are hidden than were.
    HidesMore,
    /// Its words are, and what is hidden of them.
    HidesTheSame,
    /// Its elements are too.
    Same,
}

/// What a message is, to compare two of them: its letters and its elements in their order, and
/// which of the letters are hidden. Not the white space, nor what comes otherwise from the
/// box than it went: someone who is mentioned is shown without the "@" that was typed, an emoji
/// of one's own is its name until the message goes.
#[derive(Default)]
struct Shape {
    all: String,
    letters: String,
    hidden: Vec<bool>,
}

impl Shape {
    fn of(html: &str) -> Self {
        let mut shape = Self::default();
        // The spans that are open: whether each hides what is in it; and how many do.
        let mut spans: Vec<bool> = Vec::new();
        let mut hide = 0_usize;
        for part in parts(html) {
            let words = match part {
                Part::Words(words) => words,
                Part::Tag(tag) => {
                    let name = name_of(tag);
                    match (name, tag.starts_with('/')) {
                        ("img", _) => attribute(tag, "alt").unwrap_or_default(),
                        ("p" | "br" | "div" | "a", _) => continue,
                        ("span", true) => {
                            if spans.pop() == Some(true) {
                                hide -= 1;
                                if hide == 0 {
                                    shape.all.push_str("</||>");
                                }
                            }
                            continue;
                        }
                        ("span", false) => {
                            let hides = is_hidden(tag);
                            // (One in another is hidden with it.)
                            if hides && hide == 0 {
                                shape.all.push_str("<||>");
                            }
                            hide += usize::from(hides);
                            spans.push(hides);
                            continue;
                        }
                        (_, closes) => {
                            let name = match name {
                                "b" => "strong",
                                "i" => "em",
                                "s" | "strike" => "del",
                                name => name,
                            };
                            let _ = write!(shape.all, "<{}{name}>", if closes { "/" } else { "" });
                            continue;
                        }
                    }
                }
            };
            for c in read_all(words).filter(|c| !c.is_whitespace() && *c != '@') {
                shape.all.push(c);
                shape.letters.push(c);
                shape.hidden.push(hide > 0);
            }
        }
        // (Hidden parts with nothing between them are one, however they are cut up.)
        shape.all = shape.all.replace("</||><||>", "");
        shape
    }

    /// How far `again` is the same; `None` where it says something else, or shows any letter
    /// that is hidden here.
    fn like(&self, again: &Self) -> Option<Likeness> {
        if self.letters != again.letters {
            return None;
        }
        if self.all == again.all {
            return Some(Likeness::Same);
        }
        let mut both = self.hidden.iter().zip(&again.hidden);
        if self.hidden == again.hidden {
            Some(Likeness::HidesTheSame)
        } else {
            both.all(|(was, is)| !was || *is)
                .then_some(Likeness::HidesMore)
        }
    }
}

/// The characters of words in safe HTML.
fn read_all(words: &str) -> impl Iterator<Item = char> + '_ {
    let mut rest = words;
    std::iter::from_fn(move || {
        let (c, length) = read(rest, rest.chars().next()?);
        rest = &rest[length..];
        Some(c)
    })
}

/// An element that is open, with what is written of it so far.
struct Element<'a> {
    /// Its tag, without the brackets; empty for the message itself.
    tag: &'a str,
    /// What stands by itself in it, each a paragraph, a list, a row of a table and so on.
    blocks: Vec<String>,
    /// The words after those.
    line: String,
    /// Whether a thing in a list is written in paragraphs, or a block of code is hidden.
    marked: bool,
    /// What language a block of code is in.
    language: &'a str,
    /// How much room its blocks take.
    room: usize,
}

impl Element<'_> {
    fn stand(&mut self, block: String) {
        self.room += block.len();
        self.blocks.push(block);
    }

    /// The words so far, as something that stands by itself.
    fn end_line(&mut self, way: Way) {
        let line = std::mem::take(&mut self.line);
        let line = line.trim();
        if !line.is_empty() {
            self.stand(if way.escaped {
                line.split('\n').map(kept).collect::<Vec<_>>().join("\n")
            } else {
                line.to_owned()
            });
        }
    }
}

struct Writer<'a> {
    way: Way,
    mentioned: Option<&'a Mentions>,
    /// Whether addresses with signs in them that may be marks are written as links (`<…>`).
    links: bool,
    /// How long the message may become, and whether some of it is longer.
    most: usize,
    too_long: bool,
    open: Vec<Element<'a>>,
}

impl<'a> Writer<'a> {
    fn new(way: Way, mentioned: Option<&'a Mentions>, most: usize) -> Self {
        Self {
            way,
            mentioned,
            links: way.element,
            most,
            too_long: false,
            open: Vec::new(),
        }
    }

    /// The message, unless it becomes too long: no more is written then.
    fn write(mut self, html: &'a str) -> Option<String> {
        self.begin("");
        for part in parts(html) {
            match part {
                Part::Words(words) => self.say(words),
                Part::Tag(tag) => match (name_of(tag), tag.starts_with('/')) {
                    ("br", _) => self.add("\n"),
                    ("img", _) => self.say(attribute(tag, "alt").unwrap_or_default()),
                    ("hr", _) => self.stand(vec!["***".to_owned()]),
                    (_, false) => self.begin(tag),
                    // (The message itself stays: safe HTML closes what it opened, and no more.)
                    (_, true) if self.open.len() > 1 => self.end(),
                    (_, true) => {}
                },
            }
            if self.too_long {
                return None;
            }
        }
        while self.open.len() > 1 {
            self.end();
        }
        let mut message = self.open.remove(0);
        message.end_line(self.way);
        self.too_long |= message.room > self.most;
        (!self.too_long).then(|| message.blocks.join("\n\n"))
    }

    fn begin(&mut self, tag: &'a str) {
        self.open.push(Element {
            tag,
            blocks: Vec::new(),
            line: String::new(),
            marked: false,
            language: "",
            room: 0,
        });
    }

    fn is_in(&self, names: &[&str]) -> bool {
        self.open
            .iter()
            .any(|element| names.contains(&name_of(element.tag)))
    }

    /// Adds to the words of the element that is open.
    fn add(&mut self, words: &str) {
        if let Some(element) = self.open.last_mut() {
            element.line.push_str(words);
        }
    }

    /// Adds words of the message: every stretch of white space is one space, but in code.
    fn say(&mut self, words: &str) {
        let as_is = self.is_in(&["code", "pre"]);
        let way = self.way;
        let Some(element) = self.open.last_mut() else {
            return;
        };
        if as_is {
            element.line.extend(read_all(words));
            return;
        }
        let words: String = read_all(words).collect();
        let is_space = |c: char| c.is_whitespace() && c != '\u{a0}';
        for (n, word) in words.split(is_space).enumerate() {
            // (At the start of an element among words it keeps those before it apart.)
            let starts = element.line.is_empty() && !among_words(element.tag);
            if n > 0 && !starts && !element.line.ends_with([' ', '\n']) {
                element.line.push(' ');
            }
            if !way.escaped {
                element.line.push_str(word);
                continue;
            }
            let (before, address) = word.split_at(address_in(word));
            escape(before, &mut element.line);
            // One whose own signs would be marks: no such sign can go before them.
            let (address, after) =
                address.split_at(address.find(['<', '>']).unwrap_or(address.len()));
            if self.links && address.contains(['*', '_', '~', '[', '`', '\\', '|']) {
                let _ = write!(element.line, "<{address}>");
            } else {
                element.line.push_str(address);
            }
            escape(after, &mut element.line);
        }
    }

    /// Adds things that stand by themselves to the element that is open.
    fn stand(&mut self, blocks: Vec<String>) {
        let (way, most) = (self.way, self.most);
        if let Some(element) = self.open.last_mut() {
            element.end_line(way);
            for block in blocks {
                element.stand(block);
            }
            self.too_long |= element.room > most;
        }
    }

    /// Ends the element that was opened last, and adds it to the one it is in.
    fn end(&mut self) {
        let Some(mut element) = self.open.pop() else {
            return;
        };
        let (tag, name) = (element.tag, name_of(element.tag));
        // (One in another is hidden with it: marks have no pairs in pairs.)
        let hides = is_hidden(tag) && !self.open.iter().any(|element| is_hidden(element.tag));
        if among_words(tag) && element.blocks.is_empty() {
            let words = &element.line;
            if self.is_in(&["pre"]) {
                // In a block of code nothing can be marked: all of it is hidden then.
                if let Some(block) = self.open.iter_mut().find(|e| is(e, "pre")) {
                    block.marked |= hides;
                    if let Some((_, language)) =
                        attribute(tag, "class").and_then(|class| class.split_once("language-"))
                    {
                        block.language = language;
                    }
                }
                return self.add(words);
            }
            let words = if hides && self.is_in(&["table"]) {
                // (The mark would be the end of the cell.)
                around(words, OPENS, CLOSES)
            } else {
                self.among(tag, words, hides)
            };
            if words.starts_with('[')
                && let Some(before) = self.open.last_mut().map(|e| &mut e.line)
                && before.ends_with('!')
            {
                // (With that before it a link would be a picture.)
                before.insert(before.len() - 1, '\\');
            }
            self.add(&words);
            return;
        }
        match name {
            "td" | "th" => return self.end_cell(&element),
            "tr" => return self.end_row(&element),
            "thead" | "tbody" => return,
            "table" => return self.stand(vec![element.blocks.join("\n")]),
            "pre" => {
                let block = fenced(&element);
                return self.stand(vec![block]);
            }
            _ => element.end_line(self.way),
        }
        if hides {
            let words = element.blocks.join("\n\n");
            return self.stand(vec![format!("{MARK}\n{words}\n{MARK}")]);
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name[1..].parse().unwrap_or(1);
                let words = element.blocks.join(" ").replace('\n', " ");
                self.stand(vec![format!("{} {words}", "#".repeat(level))]);
            }
            "blockquote" => {
                let words = element.blocks.join("\n\n");
                let quote = each_line(&words, "> ", "> ", self.most);
                self.stand(vec![quote]);
            }
            "ul" | "ol" => {
                let first: i64 = attribute(tag, "start")
                    .and_then(|start| start.parse().ok())
                    .unwrap_or(1);
                let most = self.most;
                let things = element.blocks.iter().zip(first..).map(|(thing, number)| {
                    let mark = match name {
                        "ol" => format!("{number}. "),
                        _ => "- ".to_owned(),
                    };
                    each_line(thing, &mark, &" ".repeat(mark.len()), most)
                });
                let between = if element.marked { "\n\n" } else { "\n" };
                let list = things.collect::<Vec<_>>().join(between);
                self.stand(vec![list]);
            }
            "li" => {
                let between = if element.marked { "\n\n" } else { "\n" };
                let words = element.blocks.join(between);
                let most = self.most;
                match self.open.last_mut() {
                    Some(list) if is(list, "ul") || is(list, "ol") => {
                        list.stand(words);
                        list.marked |= element.marked;
                        self.too_long |= list.room > most;
                    }
                    // (One that is in no list.)
                    _ => self.stand(vec![each_line(&words, "- ", "  ", most)]),
                }
            }
            _ => {
                if let Some(thing) = self.open.last_mut().filter(|e| name == "p" && is(e, "li")) {
                    thing.marked = true;
                }
                self.stand(element.blocks);
            }
        }
    }

    /// Ends a cell of a table: words on one line, among which a `|` would be its end.
    fn end_cell(&mut self, cell: &Element) {
        let words = cell.line.trim().replace('\n', " ").replace('|', "\\|");
        // (Kept from being read as a mark already, where they all are.)
        let words = words.replace("\\\\|", "\\|");
        let align = match attribute(cell.tag, "align") {
            Some("left") => ":--",
            Some("center") => ":-:",
            Some("right") => "--:",
            _ => "---",
        };
        if let Some(table) = self.open.iter_mut().find(|e| is(e, "table"))
            && table.blocks.is_empty()
        {
            let _ = write!(table.line, "| {align} ");
        }
        self.add(&format!("| {words} "));
    }

    /// Ends a row of a table; under the first one goes how the words of each column stand.
    fn end_row(&mut self, row: &Element) {
        if let Some(table) = self.open.iter_mut().find(|e| is(e, "table")) {
            table.stand(format!("{}|", row.line));
            if !table.line.is_empty() {
                let line = std::mem::take(&mut table.line);
                table.stand(format!("{line}|"));
            }
        }
    }

    /// Whether a link to `to` with these words is someone who is mentioned, and not words that
    /// were made a link to them.
    fn is_mention(&self, to: &str, words: &str) -> bool {
        let Some(user) = to.strip_prefix("https://matrix.to/#/@") else {
            return false;
        };
        let words = words
            .trim_start_matches('@')
            .replace('\\', "")
            .to_lowercase();
        let user = user.replace("%3A", ":");
        let first = user.split(':').next().unwrap_or_default();
        words == user
            || words == first
            || self.mentioned.is_some_and(|mentioned| {
                let mut all = mentioned.user_ids.iter();
                all.any(|one| one.as_str().strip_prefix('@') == Some(user.as_str()))
            })
    }

    /// Words in an element that stands among others, with the marks for it.
    fn among(&self, tag: &str, words: &str, hides: bool) -> String {
        match name_of(tag) {
            "strong" | "b" => around(words, "**", "**"),
            "em" | "i" if !self.way.stars => around(words, "_", "_"),
            "em" | "i" => around(words, "*", "*"),
            "del" | "s" | "strike" => around(words, "~~", "~~"),
            "u" => around(words, "<u>", "</u>"),
            "code" => {
                let ticks = "`".repeat(longest_row(words, '`') + 1);
                if words.starts_with('`') || words.ends_with('`') {
                    format!("{ticks} {words} {ticks}")
                } else {
                    format!("{ticks}{words}{ticks}")
                }
            }
            "a" => {
                let to: String = read_all(attribute(tag, "href").unwrap_or_default()).collect();
                let plain = words.trim();
                if plain.is_empty() {
                    words.to_owned()
                } else if self.is_mention(&to, plain) {
                    // (Found by their name again when it goes, as in any message.)
                    format!("@{}", words.trim_start_matches('@'))
                } else if plain.replace('\\', "") == to {
                    format!("<{to}>")
                } else if to.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')')) {
                    around(words, "[", &format!("](<{to}>)"))
                } else {
                    around(words, "[", &format!("]({to})"))
                }
            }
            "span" if hides && self.way.element => around(words, OPENS, CLOSES),
            "span" if hides => around(words, MARK, MARK),
            "span" if tag == "span" || is_hidden(tag) => words.to_owned(),
            // What Markdown has no mark for is written as what it is.
            name => around(words, &format!("<{tag}>"), &format!("</{name}>")),
        }
    }
}

/// Where in a word the address begins that it has or is, which goes on to its end; its length
/// where there is none.
fn address_in(word: &str) -> usize {
    if word.starts_with("www.") {
        return 0;
    }
    word.find("://").map_or(word.len(), |at| {
        let kind = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-');
        word[..at].trim_end_matches(kind).len()
    })
}

/// Adds `words` with a `\` before all that Markdown could take for a mark.
fn escape(words: &str, to: &mut String) {
    for c in words.chars() {
        if "\\`*_[]<>&~|".contains(c) {
            to.push('\\');
        }
        to.push(c);
    }
}

fn among_words(tag: &str) -> bool {
    AMONG_WORDS.contains(&name_of(tag))
}

/// Whether an element with this tag hides what is in it.
fn is_hidden(tag: &str) -> bool {
    name_of(tag) == "span" && attribute(tag, "data-mx-spoiler").is_some()
}

fn is(element: &Element, name: &str) -> bool {
    name_of(element.tag) == name
}

/// `words` between marks, which take no white space along.
fn around(words: &str, before: &str, after: &str) -> String {
    let said = words.trim();
    if said.is_empty() {
        return words.to_owned();
    }
    let start = words.len() - words.trim_start().len();
    let (lead, rest) = words.split_at(start);
    format!("{lead}{before}{said}{after}{}", &rest[said.len()..])
}

/// A block of code between its fences, hidden where any of it was.
fn fenced(block: &Element) -> String {
    let words = block.line.trim_end_matches('\n');
    let fence = "`".repeat(longest_row(words, '`').max(2) + 1);
    let code = format!("{fence}{}\n{words}\n{fence}", block.language);
    if block.marked {
        format!("{MARK}\n{code}\n{MARK}")
    } else {
        code
    }
}

/// How many times `c` stands in a row in `words`, at most.
fn longest_row(words: &str, c: char) -> usize {
    words
        .split(|other| other != c)
        .map(str::len)
        .max()
        .unwrap_or_default()
}

/// Each line of `words` with something before it: `first` on the first, `then` on the others
/// (nothing that ends in a space on an empty one). No more lines once it is longer than `most`.
fn each_line(words: &str, first: &str, then: &str, most: usize) -> String {
    let mut out = String::with_capacity(words.len() + first.len());
    for (n, line) in words.split('\n').enumerate() {
        if out.len() > most {
            break;
        }
        if n > 0 {
            out.push('\n');
        }
        let before = if n == 0 { first } else { then };
        out.push_str(if line.is_empty() {
            before.trim_end()
        } else {
            before
        });
        out.push_str(line);
    }
    out
}

/// A line of words that Markdown does not take for a heading, a list or a rule.
fn kept(line: &str) -> String {
    let number = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if line.starts_with(['#', '+', '-', '=']) {
        format!("\\{line}")
    } else if number > 0 && line[number..].starts_with(['.', ')']) {
        format!("{}\\{}", &line[..number], &line[number..])
    } else {
        line.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use matrix_sdk::ruma::{
        events::{Mentions, room::message::FormattedBody},
        user_id,
    };

    use super::as_typed;
    use crate::{
        spoilers::{
            OPENS,
            made::{Made, chance, takes_in_proportion, told, told_and_lost},
        },
        timeline::{made_of, safe_html, with_formatting},
    };

    /// The message of what comes back into the box is the one that was sent.
    fn back(typed: &str) -> String {
        // (A space at either end of what is hidden is hidden or not.)
        let made = |typed: &str| {
            made_of(typed)
                .replace(
                    "<span data-mx-spoiler=\"\"> ",
                    " <span data-mx-spoiler=\"\">",
                )
                .replace(" </span>", "</span> ")
        };
        let html = made_of(typed);
        let back = as_typed(&html, None).unwrap_or_else(|| panic!("{typed}: {html}"));
        assert_eq!(made(&back), made(typed), "{typed}: {back}");
        back
    }

    #[test]
    fn what_was_typed_comes_back() {
        for typed in [
            "it was ||the cat||, no?",
            "||a||, ||b|| and\n||c||",
            "||**a** _b_ ~~c~~ <u>d</u> `e`||",
            "**so ||a|| b**",
            "犯人は||ヤス||です",
            "||see [kiln](https://example.org/a)|| or <https://example.org/b>",
            "||https://example.org/a|| b",
            "||yes|no|| 5 < 6 & 7",
            "||a || b||",
            "a\n\n||b||\n\nc",
            "# ||a||\n\n> ||b||\n> c\n\n- ||d||\n- e\n  - f\n\n3. g\n4. ||h||",
            "- a\n\n- ||b||\n\n  c",
            "||\n```sh\nif x {\n  y\n}\n```\n||",
            "||a||\n\n```\nb\n```",
            "||a||\n\n***\n\nb",
            "x<sub>2</sub> is ||a||",
            "``a`b`` is ||a||",
        ] {
            assert_eq!(back(typed), typed);
        }
    }

    /// An element that is not closed in its own paragraph hides all, also once it is corrected.
    #[test]
    fn what_never_ends_comes_back_hidden() {
        let typed = "The ending<span data-mx-spoiler>Jon dies.\n\nHe returns.</span>";
        let back = back(typed);
        let (plain, _) = with_formatting(back.clone(), &back, false);
        assert!(
            !plain.contains("Jon") && !plain.contains("returns"),
            "{back}"
        );
    }

    /// Another way to type the same message.
    #[test]
    fn what_comes_back_is_the_same_message() {
        for (typed, again) in [
            ("||\na\n\nb\n||", "||a||\n\n||b||"),
            ("||\n- a\n- b\n||", "- ||a||\n- ||b||"),
            ("* ||a||\n* __b__", "- ||a||\n- **b**"),
            ("**a ||b** c||", "**a ||b||** ||c||"),
            ("a*b*c ||d||", "a*b*c ||d||"),
            ("||a||b||c||", "||a||b||c||"),
            // What looks like a mark and is none.
            (r"1\. a \*b\* ||c||", r"1\. a \*b\* ||c||"),
            (r"\# a ||b|| \||c\||", r"\# a ||b|| \|\|c\|\|"),
            (
                "||a||\n\n| b | c |\n|:-:|---|\n| d\\|e | `f` |",
                "||a||\n\n| b | c |\n| :-: | --- |\n| d\\|e | `f` |",
            ),
            (
                "||\n| a |\n|---|\n| b |\n||",
                "| <span data-mx-spoiler>a</span> |\n| --- |\n| <span data-mx-spoiler>b</span> |",
            ),
        ] {
            assert_eq!(back(typed), again, "{typed}");
        }
    }

    /// Someone who is mentioned and an emoji of one's own are shown otherwise than they were
    /// typed, and other apps write a message in their own way.
    #[test]
    fn a_message_of_another_app_comes_back_hidden() {
        for (html, typed) in [
            (
                "<span data-mx-spoiler=\"\"><a href=\"https://matrix.to/#/@ada:example.org\">Ada</a> did it</span>",
                "||@Ada did it||",
            ),
            (
                "it was <span data-mx-spoiler=\"\"><img data-mx-emoticon=\"\" data-mxc=\"mxc://a/b\" alt=\":cat:\" title=\":cat:\"></span>",
                "it was ||:cat:||",
            ),
            // The reason stays, as words: a mark has none.
            (
                "(who) <span data-mx-spoiler=\"who\">the cat</span>",
                "(who) ||the cat||",
            ),
            (
                "<p>a</p><span data-mx-spoiler=\"\"><p>b</p><p><i>c</i> </p></span>",
                "a\n\n||\nb\n\n_c_\n||",
            ),
            (
                "<span data-mx-spoiler=\"\"> a </span>b<strong> c</strong>",
                "||a|| b **c**",
            ),
            // One in another, and what would make a picture of a link.
            (
                "<span data-mx-spoiler=\"\">a <span data-mx-spoiler=\"\">b</span></span>",
                "||a b||",
            ),
            (
                "<span data-mx-spoiler=\"\">a</span>!<a href=\"https://example.org\">b</a>",
                r"||a||\![b](https://example.org)",
            ),
            (
                "<b>a</b> <span data-mx-spoiler=\"\">c*d*</span>",
                r"**a** ||c\*d\*||",
            ),
            // Over an empty line.
            ("<span data-mx-spoiler=\"\">a<br><br>b</span>", "||a\n\nb||"),
        ] {
            assert_eq!(as_typed(html, None).as_deref(), Some(typed), "{html}");
        }
    }

    /// What `||` cannot hide where it stands is hidden in another way.
    #[test]
    fn a_message_of_another_app_is_hidden_wherever_that_is() {
        let hidden = |words: &str| format!("<span data-mx-spoiler=\"\">{words}</span>");
        for (html, typed) in [
            (
                format!("<blockquote>{}</blockquote>", hidden("<p>b</p>")),
                "> ||\n> b\n> ||",
            ),
            (
                format!("<ul><li>{}</li><li>c</li></ul>", hidden("<p>b</p>")),
                "- ||\n  b\n  ||\n- c",
            ),
            // (Nothing can be marked in a block of code: all of it is hidden.)
            (
                format!("<pre><code>x {} z</code></pre>", hidden("y")),
                "||\n```\nx y z\n```\n||",
            ),
            (
                format!("https://example.org/{}", hidden("secret")),
                "https://example.org/||secret||",
            ),
            // (Nothing at all is hidden here.)
            (format!("5 &lt; 6{}", hidden("")), "5 < 6"),
            (
                format!("un{}ed", hidden("fir")),
                "un<span data-mx-spoiler>fir</span>ed",
            ),
        ] {
            assert_eq!(as_typed(&html, None).as_deref(), Some(typed), "{html}");
        }
    }

    /// An address comes back as it was, also where the rest needs a `\\` or is long.
    #[test]
    fn no_backslash_comes_into_an_address() {
        let address = "https://example.org/a_b?c=1&d=2";
        for typed in [
            format!(r"||x|| see {address} for \*this\*"),
            format!("||x|| see {address} {}", "and so on ".repeat(1_000).trim()),
            format!(r"||x|| see {address} {}", r"\*and\* ".repeat(600).trim()),
        ] {
            let html = made_of(&typed);
            assert_eq!(as_typed(&html, None).unwrap(), typed);
        }
    }

    /// Words that were made a link to someone stay that; someone who was mentioned is again.
    #[test]
    fn a_link_to_someone_is_no_mention() {
        let ann = "https://matrix.to/#/@ann:example.org";
        let html = format!("<a href=\"{ann}\">her</a> did <span data-mx-spoiler=\"\">it</span>");
        let link = format!("[her]({ann}) did ||it||");
        assert_eq!(as_typed(&html, None), Some(link));
        let mentioned = Mentions::with_user_ids([user_id!("@ann:example.org").to_owned()]);
        let typed = as_typed(&html, Some(&mentioned));
        assert_eq!(typed.as_deref(), Some("@her did ||it||"));
    }

    /// It is done with whatever others send, too: what that costs is in proportion to how long
    /// the message is, and what comes of it is never much longer than that.
    #[test]
    fn a_long_message_is_written_back_in_proportion() {
        // (What an app shows is at most a hundred deep, `safe_html`.)
        let deep = [
            "<ol start=\"999999999\"><li>".repeat(48),
            "<blockquote>".repeat(98),
            "<span data-mx-spoiler><ul><li><b>".repeat(24),
        ];
        let deep = deep.iter().flat_map(|around| {
            ["<p>a", "a<br>", "<pre>a\n\n</pre>", "<li>a", "<hr>"].map(|one| (around.as_str(), one))
        });
        let flat = [
            "a",
            "*",
            "_*[",
            "`",
            "||",
            "a||||",
            "\\",
            "|",
            "&lt;",
            "- ",
            "1. ",
            "&gt; ",
            "https://",
            "https://_ ",
            "<b>a</b>",
            "<b>a</b> ",
            "<a href=\"https://example.org/((\">[</a>",
            "<span data-mx-spoiler>a</span>",
            "<span data-mx-spoiler><p>a</p></span>",
            "<ul><li>a</li></ul>",
            "<ol start=\"999999999\"><li>a</li></ol>",
            "<table><tr><td>a|</td></tr></table>",
            "<td>a</td>",
            "<li>a</li>",
            "<pre>`</pre>",
            "</span></p>",
        ];
        for (around, one) in deep.chain(flat.map(|one| ("", one))) {
            let html = |length: usize| {
                let html = format!(
                    "<span data-mx-spoiler>x</span>{around}{}",
                    one.repeat(length / one.len())
                );
                safe_html(Some(&FormattedBody::html(html))).unwrap_or_default()
            };
            takes_in_proportion(&format!("{around}{one}"), &html, &|html| {
                let Some(typed) = as_typed(html, None) else {
                    return;
                };
                assert!(typed.len() <= 4 * html.len() + 4096, "{one}");
                assert!(
                    typed.starts_with("||x") || typed.starts_with(OPENS),
                    "{one}"
                );
            });
        }
    }

    /// The three messages that were found to become a hundred times as long.
    #[test]
    fn what_a_stranger_sent_does_not_grow() {
        for (around, one, length) in [
            ("<ol start=\"999999999\"><li>".repeat(48), "<p>a", 60_000),
            ("<blockquote>".repeat(98), "<p>a", 60_000),
            ("<blockquote>".repeat(98), "a<br>", 2_500),
        ] {
            let lines = one.repeat(length / one.len());
            let html = format!("<span data-mx-spoiler>x</span>{around}{lines}");
            let safe = safe_html(Some(&FormattedBody::html(html))).unwrap();
            assert_eq!(as_typed(&safe, None), None);
        }
    }

    /// What odd messages are made of; `W` is another word each time.
    const PIECES: [&str; 57] = [
        "||",
        "||",
        "||",
        "||",
        "||",
        "|",
        " ",
        " ",
        " ",
        "W",
        "W",
        "W",
        "W",
        "W",
        "*",
        "**",
        "_",
        "`",
        "~~",
        "\n",
        "\n\n",
        "\n||\n",
        "\n- ",
        "\n> ",
        "\n1. ",
        "\n# ",
        "\\",
        "&",
        "&amp;",
        "é",
        "!",
        "@room",
        "  \n",
        "\n---\n",
        "\n```\n",
        "\n    W",
        "<u>",
        "</u>",
        "<b>",
        "</b>",
        "</span>",
        "<span data-mx-spoiler>",
        " https://e.org/W ",
        "<https://e.org/W>",
        "[W](https://e.org/W)",
        "[W||W](https://e.org/a||b)",
        "\n| W | W |\n|---|---|\n| W | W |\n",
        "[W][r]",
        "[r]",
        "\n\n[r]: https://e.org/W\n\n",
        "\n- ```\n  W\n  ```\n",
        "\n> ```\n> W\n> ```\n",
        "\n> ||\n> W\n> ||\n",
        "(",
        "\"",
        "ヤス",
        "」",
    ];

    /// Whatever is typed, and however odd: no word that is hidden is in the plain text, and what
    /// goes back into the box hides the same words. (Always the same messages, made up of
    /// [`PIECES`] by chance.)
    #[test]
    fn no_word_that_is_hidden_is_told() {
        let mut one_of = chance();
        let (mut hiding, mut lost) = (0, 0);
        for _ in 0..10_000 {
            let mut words = 0;
            let mut typed = String::new();
            for _ in 0..2 + one_of(14) {
                for (n, piece) in PIECES[one_of(PIECES.len())].split('W').enumerate() {
                    if n > 0 {
                        words += 1;
                        let _ = write!(typed, "w{words}x");
                    }
                    typed.push_str(piece);
                }
            }
            let (plain, formatted) = with_formatting(typed.clone(), &typed, false);
            let html = safe_html(formatted.as_ref()).unwrap_or_default();
            if !html.contains("data-mx-spoiler") {
                continue;
            }
            hiding += 1;
            let [hidden, seen] = told(&html);
            for word in hidden.iter().filter(|word| !seen.contains(word)) {
                assert!(
                    !plain.contains(word.as_str()),
                    "{typed:?}: {plain:?}, {html}"
                );
            }
            match as_typed(&html, None) {
                Some(back) => {
                    let (plain, formatted) = with_formatting(back.clone(), &back, false);
                    let [_, seen_then] = told(&safe_html(formatted.as_ref()).unwrap_or_default());
                    for word in hidden.iter().filter(|word| !seen.contains(word)) {
                        assert!(
                            !seen_then.contains(word) && !plain.contains(word.as_str()),
                            "{typed:?}: {back:?}"
                        );
                    }
                }
                None => lost += 1,
            }
        }
        assert!(hiding > 2_000, "{hiding}");
        assert!(
            lost * 80 < hiding,
            "{lost} of {hiding} cannot be written back"
        );
    }

    /// What the marks were meant to hide is hidden, all of it and little else, and stays so
    /// when the message is corrected.
    #[test]
    fn what_the_marks_were_meant_to_hide_is_hidden() {
        let mut made = Made::by(chance());
        let (mut hiding, mut hidden_too, mut lost) = (0, 0, 0);
        for _ in 0..10_000 {
            let typed = made.message();
            let (told, too_much) = told_and_lost(&typed);
            assert!(told.is_empty(), "{typed}\n\n{told:?}");
            let html = made_of(&typed);
            if !html.contains("data-mx-spoiler") {
                continue;
            }
            hiding += 1;
            hidden_too += usize::from(too_much > 0);
            let Some(back) = as_typed(&html, None) else {
                lost += 1;
                continue;
            };
            let (told, _) = told_and_lost(&back);
            assert!(told.is_empty(), "{typed}\n\n{back}\n\n{told:?}");
        }
        assert!(hiding > 5_000, "{hiding}");
        assert!(hidden_too * 50 < hiding, "{hidden_too} of {hiding}");
        assert!(lost * 1000 < hiding, "{lost} of {hiding}");
    }
}
