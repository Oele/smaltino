//! What goes into the box to correct a message that hides something (a spoiler).
//!
//! Its plain text goes without the words that are hidden (`spoilers.rs`), so it is written
//! back from its HTML, as the Markdown that makes the same message: with the marks for what is
//! hidden and for all else. That is not always letter for letter what was typed (a list may
//! have been begun with `*`), but it is the same message. So is one that another app wrote,
//! whose plain text may have the words with nothing that says they are to be hidden: corrected
//! from that, it would tell them.

use std::fmt::Write as _;

use crate::{
    one_line::{AMONG_WORDS, Part, attribute, name_of, parts, read},
    spoilers::MARK,
};

/// How far the words are kept from being read as Markdown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// As they are, and slanted words between `_`, as the formatting bar has them.
    Plain,
    /// The same with `*`, which also stands in the middle of a word.
    Stars,
    /// With a `\` before all that Markdown could take for a mark of its own.
    Escaped,
}

/// From how many bytes of HTML on a message is a long one.
const LONG: usize = 4096;

/// The Markdown that makes the message of this (safe) HTML, which hides something; `None`
/// where what it hides would not be hidden again.
pub(crate) fn as_typed(html: &str) -> Option<String> {
    let said = Shape::of(html);
    let mut last = None;
    // (A long one, which a stranger may have sent, at once in the way that Markdown reads as fast
    // as it is long: row upon row of marks that open nothing it reads far slower.)
    let ways = match html.len() {
        0..LONG => &[Way::Plain, Way::Stars, Way::Escaped][..],
        _ => &[Way::Escaped],
    };
    for &way in ways {
        let typed = Writer::new(way).write(html);
        let again = Shape::of(&crate::timeline::made_of(&typed));
        if again.all == said.all {
            return Some(typed);
        }
        last = (again.hidden == said.hidden).then_some(typed);
    }
    last
}

/// What a message is, to compare two of them: its letters and its elements in their order, and
/// of the letters those that are hidden. Not the white space, nor what comes otherwise from the
/// box than it went: someone who is mentioned is shown without the "@" that was typed, an emoji
/// of one's own is its name until the message goes.
#[derive(Default)]
struct Shape {
    all: String,
    hidden: String,
}

impl Shape {
    fn of(html: &str) -> Self {
        let mut shape = Self::default();
        // The spans that are open: whether each hides what is in it.
        let mut spans: Vec<bool> = Vec::new();
        for part in parts(html) {
            let words = match part {
                Part::Words(words) => words,
                Part::Tag(tag) => {
                    let name = name_of(tag);
                    match (name, tag.starts_with('/')) {
                        ("img", _) => attribute(tag, "alt").unwrap_or_default(),
                        ("p" | "br" | "div" | "a", _) => continue,
                        ("span", true) => {
                            if spans.pop() == Some(true) && !spans.contains(&true) {
                                shape.all.push_str("</||>");
                            }
                            continue;
                        }
                        ("span", false) => {
                            let hides = attribute(tag, "data-mx-spoiler").is_some();
                            // (One in another is hidden with it.)
                            if hides && !spans.contains(&true) {
                                shape.all.push_str("<||>");
                            }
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
                if spans.contains(&true) {
                    shape.hidden.push(c);
                }
            }
        }
        // (Hidden parts with nothing between them are one, however they are cut up.)
        shape.all = shape.all.replace("</||><||>", "");
        shape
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
}

impl Element<'_> {
    /// The words so far, as something that stands by itself.
    fn end_line(&mut self, way: Way) {
        let line = std::mem::take(&mut self.line);
        let line = line.trim();
        if !line.is_empty() {
            self.blocks.push(if way == Way::Escaped {
                line.split('\n').map(kept).collect::<Vec<_>>().join("\n")
            } else {
                line.to_owned()
            });
        }
    }
}

struct Writer<'a> {
    way: Way,
    open: Vec<Element<'a>>,
}

impl<'a> Writer<'a> {
    fn new(way: Way) -> Self {
        Self {
            way,
            open: Vec::new(),
        }
    }

    fn write(mut self, html: &'a str) -> String {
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
        }
        while self.open.len() > 1 {
            self.end();
        }
        let mut message = self.open.remove(0);
        message.end_line(self.way);
        message.blocks.join("\n\n")
    }

    fn begin(&mut self, tag: &'a str) {
        self.open.push(Element {
            tag,
            blocks: Vec::new(),
            line: String::new(),
            marked: false,
            language: "",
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
        let escaped = self.way == Way::Escaped && !as_is;
        let Some(element) = self.open.last_mut() else {
            return;
        };
        for c in read_all(words) {
            if as_is {
                element.line.push(c);
            } else if c.is_whitespace() && c != '\u{a0}' {
                // (At the start of an element among words it keeps those before it apart.)
                let starts = element.line.is_empty() && !among_words(element.tag);
                if !starts && !element.line.ends_with([' ', '\n']) {
                    element.line.push(' ');
                }
            } else {
                if escaped && "\\`*_[]<>&~|".contains(c) {
                    element.line.push('\\');
                }
                element.line.push(c);
            }
        }
    }

    /// Adds things that stand by themselves to the element that is open.
    fn stand(&mut self, blocks: Vec<String>) {
        let way = self.way;
        if let Some(element) = self.open.last_mut() {
            element.end_line(way);
            element.blocks.extend(blocks);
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
                around(words, "<span data-mx-spoiler>", "</span>")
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
            return self.add(&words);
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
                self.stand(vec![each_line(&words, "> ", "> ")]);
            }
            "ul" | "ol" => {
                let first: i64 = attribute(tag, "start")
                    .and_then(|start| start.parse().ok())
                    .unwrap_or(1);
                let things = element.blocks.iter().zip(first..).map(|(thing, number)| {
                    let mark = match name {
                        "ol" => format!("{number}. "),
                        _ => "- ".to_owned(),
                    };
                    each_line(thing, &mark, &" ".repeat(mark.len()))
                });
                let between = if element.marked { "\n\n" } else { "\n" };
                let list = things.collect::<Vec<_>>().join(between);
                self.stand(vec![list]);
            }
            "li" => {
                let between = if element.marked { "\n\n" } else { "\n" };
                let words = element.blocks.join(between);
                match self.open.last_mut() {
                    Some(list) if is(list, "ul") || is(list, "ol") => {
                        list.blocks.push(words);
                        list.marked |= element.marked;
                    }
                    // (One that is in no list.)
                    _ => self.stand(vec![each_line(&words, "- ", "  ")]),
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
            table.blocks.push(format!("{}|", row.line));
            if !table.line.is_empty() {
                let line = std::mem::take(&mut table.line);
                table.blocks.push(format!("{line}|"));
            }
        }
    }

    /// Words in an element that stands among others, with the marks for it.
    fn among(&self, tag: &str, words: &str, hides: bool) -> String {
        match name_of(tag) {
            "strong" | "b" => around(words, "**", "**"),
            "em" | "i" if self.way == Way::Plain => around(words, "_", "_"),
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
                } else if to.starts_with("https://matrix.to/#/@") {
                    format!("@{}", words.trim_start_matches('@'))
                } else if plain.replace('\\', "") == to {
                    format!("<{to}>")
                } else if to.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')')) {
                    around(words, "[", &format!("](<{to}>)"))
                } else {
                    around(words, "[", &format!("]({to})"))
                }
            }
            "span" if hides => around(words, MARK, MARK),
            "span" if tag == "span" || is_hidden(tag) => words.to_owned(),
            // What Markdown has no mark for is written as what it is.
            name => around(words, &format!("<{tag}>"), &format!("</{name}>")),
        }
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
/// (nothing that ends in a space on an empty one).
fn each_line(words: &str, first: &str, then: &str) -> String {
    let mut out = String::with_capacity(words.len() + first.len());
    for (n, line) in words.split('\n').enumerate() {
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

    use matrix_sdk::ruma::events::room::message::FormattedBody;

    use super::{as_typed, is_hidden};
    use crate::{
        one_line::{Part, name_of, parts},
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
        let back = as_typed(&html).unwrap_or_else(|| panic!("{typed}: {html}"));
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

    /// Another way to type the same message.
    #[test]
    fn what_comes_back_is_the_same_message() {
        for (typed, again) in [
            ("a ||b\n\nc|| d", "a ||b||\n\n||c|| d"),
            ("||\n- a\n- b\n||", "- ||a||\n- ||b||"),
            ("* ||a||\n* __b__", "- ||a||\n- **b**"),
            ("**a ||b** c||", "**a ||b||** ||c||"),
            ("a*b*c ||d||", "a*b*c ||d||"),
            ("||a||b||c||", "||a||b||c||"),
            // What looks like a mark and is none.
            (r"1\. a \*b\* ||c||", r"1\. a \*b\* ||c||"),
            (r"\# a ||b|| \||c||", r"\# a ||b|| \|\|c\|\|"),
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
                "<b>a</b><b>b</b> <span data-mx-spoiler=\"\">c*d*</span>",
                r"**a****b** ||c\*d\*||",
            ),
        ] {
            assert_eq!(as_typed(html).as_deref(), Some(typed), "{html}");
        }
    }

    /// It is done with whatever others send, too: what that costs grows no faster than the
    /// message, and nothing in it is too much.
    #[test]
    fn a_long_message_is_written_back_at_once() {
        for one in [
            "a",
            "*",
            "_*[",
            "`",
            "||",
            "\\",
            "|",
            "&lt;",
            "https://",
            "<b>a</b>",
            "<b>",
            "<b><i>a",
            "<a href=\"https://example.org/((\">[</a>",
            "<span data-mx-spoiler>a",
            "<span data-mx-spoiler>a</span>",
            "<span data-mx-spoiler><p>a</p></span>",
            "<ul><li>a",
            "<ul><li>a</li></ul>",
            "<ol start=\"999999999\"><li>a</li></ol>",
            "<blockquote>a",
            "<table><tr><td>a|",
            "<table><tr><td>a|</td></tr></table>",
            "<td>a</td>",
            "<li>a</li>",
            "<pre>`</pre>",
            "<pre><code class=\"language-a\">",
            "</span></p>",
        ] {
            // (What is left open is in what comes after it: no deeper than the test's stack.)
            let most = if one.contains('<') && !one.contains("</") {
                1_000
            } else {
                60_000
            };
            let html = format!(
                "<span data-mx-spoiler>x</span>{}",
                one.repeat((60_000 / one.len()).min(most))
            );
            let safe = safe_html(Some(&FormattedBody::html(html))).unwrap();
            let began = std::time::Instant::now();
            let typed = as_typed(&safe);
            let took = began.elapsed();
            assert!(took.as_secs() < 5, "{one}: {took:?}");
            if let Some(typed) = typed {
                assert!(
                    typed.starts_with("||x") || typed.contains("data-mx-spoiler"),
                    "{one}"
                );
            }
        }
    }

    /// The words of a message as an app shows it that are `w1x`, `w2x` and so on, also those in
    /// the address of a link: those that are hidden, and those that are not.
    fn told(html: &str) -> [Vec<String>; 2] {
        let mut told = [Vec::new(), Vec::new()];
        let mut open: Vec<bool> = Vec::new();
        for part in parts(html) {
            let (Part::Words(said) | Part::Tag(said)) = part;
            if let Part::Tag(tag) = part {
                match (name_of(tag), tag.starts_with('/')) {
                    ("br" | "hr" | "img", _) => {}
                    (_, true) => drop(open.pop()),
                    (_, false) => open.push(is_hidden(tag)),
                }
            }
            let words = said.split(|c: char| !c.is_ascii_alphanumeric());
            let words = words.filter(|w| w.starts_with('w') && w.ends_with('x'));
            told[usize::from(!open.contains(&true))].extend(words.map(str::to_owned));
        }
        told
    }

    /// Whatever is typed, and however odd: no word that is hidden is in the plain text, and what
    /// goes back into the box hides the same words. (Always the same messages, made up of these
    /// pieces by chance; `W` is another word each time.)
    #[test]
    fn no_word_that_is_hidden_is_told() {
        const PIECES: [&str; 47] = [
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
        ];
        let mut chance: u64 = 88_172_645_463_325_252;
        let mut one_of = |many: u64| {
            chance ^= chance << 13;
            chance ^= chance >> 7;
            chance ^= chance << 17;
            usize::try_from(chance % many).unwrap()
        };
        let (mut hiding, mut lost) = (0, 0);
        for _ in 0..10_000 {
            let mut words = 0;
            let mut typed = String::new();
            for _ in 0..2 + one_of(14) {
                for (n, piece) in PIECES[one_of(47)].split('W').enumerate() {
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
            match as_typed(&html) {
                // (Two hidden words may have become one.)
                Some(back) => {
                    let again = told(&made_of(&back))[0].concat();
                    assert_eq!(again, hidden.concat(), "{typed:?}: {back:?}");
                }
                None => lost += 1,
            }
        }
        assert!(hiding > 2_000, "{hiding}");
        assert!(
            lost * 50 < hiding,
            "{lost} of {hiding} cannot be written back"
        );
    }
}
