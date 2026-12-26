//! For the tests of what is hidden: messages made up by chance of parts of which it is known
//! which were meant to be hidden, and what of them is told.

use std::{
    fmt::Write as _,
    time::{Duration, Instant},
};

use crate::{
    one_line::{Part, attribute, name_of, parts},
    timeline::{safe_html, with_formatting},
};

/// Fails where `read` takes much more than four times as long for a `text` that is four times as
/// long (it is given the length): what grows with the square of it takes sixteen times as long.
/// Others are at work on the machine too: so the least of several times is taken, and more of them
/// where that is too much.
pub(crate) fn takes_in_proportion(name: &str, text: &dyn Fn(usize) -> String, read: &dyn Fn(&str)) {
    let texts = [text(4_000), text(16_000)];
    let mut least = [Duration::MAX; 2];
    for tried in 0..30 {
        for (text, least) in texts.iter().zip(&mut least) {
            let began = Instant::now();
            read(text);
            *least = began.elapsed().min(*least);
        }
        if tried >= 2 && least[1] < least[0] * 9 + Duration::from_millis(2) {
            return;
        }
    }
    panic!("{name}: {least:?} for a text and one of four times its length");
}

/// The same numbers each time, as if by chance.
pub(crate) fn chance() -> impl FnMut(usize) -> usize {
    let mut chance: u64 = 88_172_645_463_325_252;
    move |many| {
        chance ^= chance << 13;
        chance ^= chance >> 7;
        chance ^= chance << 17;
        usize::try_from(chance % u64::try_from(many).unwrap()).unwrap()
    }
}

/// The words of a message as an app shows it that are `w1x`, `w2x` and so on, also those in
/// the address of a link: those that are hidden, and those that are not.
pub(crate) fn told(html: &str) -> [Vec<String>; 2] {
    let mut told = [Vec::new(), Vec::new()];
    let mut open: Vec<bool> = Vec::new();
    for part in parts(html) {
        let (Part::Words(said) | Part::Tag(said)) = part;
        if let Part::Tag(tag) = part {
            match (name_of(tag), tag.starts_with('/')) {
                ("br" | "hr" | "img", _) => {}
                (_, true) => drop(open.pop()),
                (_, false) => open.push(attribute(tag, "data-mx-spoiler").is_some()),
            }
        }
        let words = said.split(|c: char| !c.is_ascii_alphanumeric());
        let words =
            words.filter(|w| w.starts_with(['w', 'h', 'v']) && w.ends_with('x') && w.len() > 2);
        told[usize::from(!open.contains(&true))].extend(words.map(str::to_owned));
    }
    told
}

/// Messages made up by chance of parts of which it is known what was meant to be hidden:
/// words with an `h`, and those with a `v` are to be seen.
pub(crate) struct Made<F> {
    one_of: F,
    words: usize,
    /// The addresses that links refer to, which come last.
    addresses: String,
}

impl<F: FnMut(usize) -> usize> Made<F> {
    pub(crate) fn by(one_of: F) -> Self {
        Self {
            one_of,
            words: 0,
            addresses: String::new(),
        }
    }

    fn word(&mut self, kind: char) -> String {
        self.words += 1;
        format!("{kind}{}x", self.words)
    }

    /// A few words on one line, all of this kind.
    fn plain(&mut self, kind: char) -> String {
        let word = self.word(kind);
        let other = self.word(kind);
        match (self.one_of)(17) {
            0 => format!("**{word}** _{other}_"),
            1 => format!("`{word}`"),
            2 => format!("({word})"),
            3 => format!("\"{word} {other}\""),
            4 => format!("[{word}](https://e.org/{other})"),
            5 => {
                let name = self.words;
                let _ = write!(self.addresses, "\n[{name}]: https://e.org/{other}");
                format!("[{word}][{name}]")
            }
            6 => format!("https://e.org/{word}_a?b={other}"),
            7 => format!("{word}|{other}"),
            8 => format!("「{word}」"),
            9 => format!("ヤス{word}です"),
            10 => format!("{word}, {other}!"),
            11 => format!("if {word} || {other}"),
            12 => format!("`{word} || {other}`"),
            _ => word,
        }
    }

    /// Something hidden among words, with marks around it.
    fn hidden(&mut self) -> String {
        let words = self.plain('h');
        match (self.one_of)(9) {
            0 => format!("<span data-mx-spoiler>{words}</span>"),
            1 => {
                let more = self.plain('h');
                format!("||{words}\n{more}||")
            }
            2 => {
                let (before, after) = (self.word('h'), self.word('h'));
                format!("||{before} ||{words}|| {after}||")
            }
            3 => {
                let (before, after) = (self.word('h'), self.word('h'));
                format!("||{before} (||{words}||) {after}||")
            }
            _ => format!("||{words}||"),
        }
    }

    /// A line with some of it hidden.
    fn line(&mut self) -> String {
        let mut line = String::new();
        for n in 0..=(self.one_of)(3) {
            if n > 0 {
                line.push_str([" ", ", ", " - "][(self.one_of)(3)]);
            }
            let words = match (self.one_of)(2) {
                0 => self.plain('v'),
                _ => self.hidden(),
            };
            let _ = match (self.one_of)(9) {
                0 => write!(line, "({words})"),
                1 => write!(line, "\"{words}\""),
                2 => write!(line, "**{words}**"),
                3 => write!(line, "犯人は{words}です"),
                4 => write!(line, "{words}."),
                _ => write!(line, "{words}"),
            };
        }
        line
    }

    /// Something that stands by itself, all of it of one kind.
    fn block(&mut self, kind: char) -> String {
        let way = (self.one_of)(10);
        if way < 5 {
            let (one, other) = (self.plain(kind), self.plain(kind));
            return match way {
                0 => format!("- {one}\n- {other}"),
                1 => format!("> {one}\n> {other}"),
                2 => format!("# {one}\n{other}"),
                3 => format!("{one}\n\n{other}"),
                _ => format!("{one}\n{other}"),
            };
        }
        let (word, more) = (self.word(kind), self.word(kind));
        match way {
            5 => format!("- ```\n  {word}\n  ```\n- {more}"),
            6 => format!("1. ```\n   {word}\n   {more}\n   ```"),
            7 => format!("> ```\n> {word}\n> ```\n> {more}"),
            8 => format!("```sh\n{word} || {more}\n||\n```"),
            _ => format!("| {word} | b |\n|---|---|\n| {more} | c |"),
        }
    }

    /// A message of one to three of such things.
    pub(crate) fn message(&mut self) -> String {
        self.words = 0;
        let mut blocks: Vec<String> = Vec::new();
        for _ in 0..=(self.one_of)(3) {
            let block = match (self.one_of)(6) {
                0 => self.block('v'),
                1 => format!("- {}\n- {}", self.line(), self.line()),
                2 => format!("||\n{}\n||", self.block('h')),
                3 => {
                    let lines = format!("||\n{}\n||\n{}", self.block('h'), self.line());
                    format!("> {}", lines.replace('\n', "\n> "))
                }
                _ => self.line(),
            };
            blocks.push(block);
        }
        let mut message = blocks.join("\n\n");
        if !self.addresses.is_empty() {
            message.push('\n');
            message.push_str(&std::mem::take(&mut self.addresses));
        }
        message
    }
}

/// The words that are not to be seen in this message and are, and the other way around, in
/// its plain text too.
pub(crate) fn wrong(typed: &str) -> Vec<String> {
    let (plain, formatted) = with_formatting(typed.to_owned(), typed, false);
    let html = safe_html(formatted.as_ref()).unwrap_or_default();
    let mut wrong = Vec::new();
    for word in typed.split(|c: char| !c.is_ascii_alphanumeric()) {
        if !word.ends_with('x') || word.len() < 3 {
            continue;
        }
        let in_plain = plain
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|other| other == word);
        let hidden = word.starts_with('h');
        if in_plain == hidden {
            wrong.push(format!("{word} in the plain text"));
        }
        if formatted.is_some() || hidden {
            let [as_hidden, seen] = told(&html).map(|words| words.contains(&word.to_owned()));
            if seen == hidden || as_hidden != hidden {
                wrong.push(format!("{word} in the HTML"));
            }
        }
    }
    wrong
}
