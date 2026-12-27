//! Underlining, for which Markdown has no mark: the formatting bar writes it as `<u>words</u>`,
//! the element Matrix has for it, which Markdown leaves in the message's HTML as it stands.
//!
//! In the plain text, which apps without formatting show, those marks would only be in the way
//! of the words (unlike `**` and `_`, which people write in plain text too): there they are
//! left out. So the plain text of one's own message no longer says all that was typed, and what
//! goes back into the box to be corrected is put together from both.

use std::ops::Range;

use matrix_sdk::ruma::events::room::message::FormattedBody;

use crate::one_line::{AMONG_WORDS, Part, attribute, name_of, parts, read};

const OPENS: &str = "<u>";
const CLOSES: &str = "</u>";

/// A message as it goes, of which `text` was typed and Markdown made `html`: its plain text
/// without the marks for underlining, and its HTML with each paragraph underlined by itself.
/// `None` for a message that underlines nothing, or whose marks are not in pairs: that goes as
/// it is. (In code the marks are what someone writes about, and stay.)
pub(crate) fn sent(text: &str, html: &str) -> Option<(String, String)> {
    let (cuts, html) = marked(text, html)?;
    let plain = crate::spoilers::replaced(text, &[], &cuts);
    (!plain.trim().is_empty()).then_some((plain, html))
}

/// The same, with where in `text` the marks are that its plain text goes without, in order.
pub(crate) fn marked(text: &str, html: &str) -> Option<(Vec<Range<usize>>, String)> {
    let typed = marks(text, &[(OPENS, true), (CLOSES, false)]);
    // The same marks where Markdown left them: as they are, or in code as words.
    let made = marks(
        html,
        &[
            (OPENS, true),
            (CLOSES, false),
            ("&lt;u&gt;", true),
            ("&lt;/u&gt;", false),
        ],
    );
    if typed.len() != made.len() {
        return None;
    }
    let mut cuts = Vec::new();
    let mut open = false;
    for ((at, opens), (there, opens_there)) in typed.into_iter().zip(made) {
        if opens != opens_there {
            return None;
        }
        if html[there..].starts_with('&') {
            continue;
        }
        if opens == open {
            return None;
        }
        open = opens;
        cuts.push(at..at + if opens { OPENS.len() } else { CLOSES.len() });
    }
    (!cuts.is_empty() && !open).then(|| (cuts, by_paragraph(html)))
}

/// What to put in the box to correct a message with this plain text and (safe) HTML, where that
/// is not the plain text: that with the marks for what is underlined. `None` where nothing is,
/// or where it cannot be told which of the typed words it was.
pub(crate) fn typed(text: &str, html: &str) -> Option<String> {
    let underlined = runs(html);
    if underlined.iter().all(|run| !run.under) {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 7);
    let mut done = 0;
    // (The words of the HTML stand in the text in their order, with Markdown's marks between.)
    let mut letters = text.char_indices().filter(|(_, c)| !c.is_whitespace());
    for run in &underlined {
        let mut place: Option<(usize, usize)> = None;
        for wanted in run.letters.chars() {
            let (at, c) = letters.find(|(_, c)| *c == wanted)?;
            let end = at + c.len_utf8();
            place = Some((place.map_or(at, |(start, _)| start), end));
        }
        if let Some((start, end)) = place.filter(|_| run.under) {
            let (start, end) = with_its_marks(text, start, end);
            out.push_str(text.get(done..start)?);
            out.push_str(OPENS);
            out.push_str(&text[start..end]);
            out.push_str(CLOSES);
            done = end;
        }
    }
    out.push_str(text.get(done..)?);
    // Sent as it now stands it would be the same message.
    let made = FormattedBody::markdown(crate::quotes::ended(&out))?.body;
    let same = sent(&out, &made)
        .is_some_and(|(plain, made)| plain == text && under(&runs(&made)).eq(under(&underlined)));
    same.then_some(out)
}

/// Where the marks in `of` stand, in order: each with whether it opens.
fn marks(of: &str, all: &[(&str, bool)]) -> Vec<(usize, bool)> {
    of.char_indices()
        .filter(|(_, c)| matches!(c, '<' | '&'))
        .filter_map(|(at, _)| {
            let (_, opens) = all.iter().find(|(mark, _)| of[at..].starts_with(mark))?;
            Some((at, *opens))
        })
        .collect()
}

/// `html` with an underlining that goes on in the next paragraph ended with each, and begun
/// anew with the words of the next: an element among words holds no paragraphs.
fn by_paragraph(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut under = false;
    // Whether it is begun in what is written so far.
    let mut begun = false;
    for part in parts(html) {
        let (words, among) = match part {
            Part::Tag("u") => {
                under = true;
                continue;
            }
            Part::Tag("/u") => {
                if begun {
                    out.push_str(CLOSES);
                }
                (under, begun) = (false, false);
                continue;
            }
            Part::Tag(tag) => {
                let name = name_of(tag);
                let among = AMONG_WORDS.contains(&name) || name == "br";
                (among && name != "br" && !tag.starts_with('/'), among)
            }
            Part::Words(words) => (!words.trim().is_empty(), true),
        };
        if begun && !among {
            out.push_str(CLOSES);
            begun = false;
        }
        if under && !begun && words {
            out.push_str(OPENS);
            begun = true;
        }
        match part {
            Part::Words(words) => out.push_str(words),
            Part::Tag(tag) => {
                out.push('<');
                out.push_str(tag);
                out.push('>');
            }
        }
    }
    out
}

/// Words that stand together in some HTML, all of them underlined or none, without the white
/// space between them; a picture that stands for words (a custom emoji) by those.
struct Run {
    letters: String,
    under: bool,
}

fn runs(html: &str) -> Vec<Run> {
    let mut all = vec![Run {
        letters: String::new(),
        under: false,
    }];
    for part in parts(html) {
        let words = match part {
            Part::Tag(tag @ ("u" | "/u")) => {
                all.push(Run {
                    letters: String::new(),
                    under: tag == "u",
                });
                continue;
            }
            Part::Tag(tag) if name_of(tag) == "img" => attribute(tag, "alt").unwrap_or_default(),
            Part::Tag(_) => continue,
            Part::Words(words) => words,
        };
        let mut rest = words;
        while let Some(first) = rest.chars().next() {
            let (c, length) = read(rest, first);
            rest = &rest[length..];
            if let Some(run) = all.last_mut().filter(|_| !c.is_whitespace()) {
                run.letters.push(c);
            }
        }
    }
    all
}

/// The words that are underlined, to compare. (Someone who is mentioned is shown without the
/// "@" that was typed.)
fn under(runs: &[Run]) -> impl Iterator<Item = String> + '_ {
    runs.iter()
        .filter(|run| run.under)
        .map(|run| run.letters.replace('@', ""))
        .filter(|letters| !letters.is_empty())
}

/// The words of `text` from `start` to `end`, with what belongs to them beside them: the other
/// one of a pair of marks that stands between them, the address of a link that ends them, the
/// "@" of a mention.
fn with_its_marks(text: &str, mut start: usize, mut end: usize) -> (usize, usize) {
    'more: loop {
        let words = &text[start..end];
        for mark in ["**", "__", "~~", "`", "*", "_"] {
            if words.matches(mark).count() % 2 == 0 {
                continue;
            }
            if text[end..].starts_with(mark) {
                end += mark.len();
                continue 'more;
            }
            if text[..start].ends_with(mark) {
                start -= mark.len();
                continue 'more;
            }
        }
        if words.matches('[').count() > words.matches("](").count()
            && text[end..].starts_with("](")
            && let Some(closes) = text[end..].find(')')
        {
            end += closes + 1;
            continue;
        }
        if text[..start].ends_with('@') {
            start -= 1;
        }
        return (start, end);
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::room::message::FormattedBody;

    use super::{sent, typed};

    fn made(text: &str) -> String {
        FormattedBody::markdown(crate::quotes::ended(text)).map_or_else(String::new, |f| f.body)
    }

    /// The words go without the marks, and come back into the box with them.
    #[test]
    fn the_plain_text_has_the_words_alone() {
        for (text, plain, html) in [
            ("so <u>very</u> late", "so very late", "so <u>very</u> late"),
            (
                "<u>one</u> and <u>two</u>",
                "one and two",
                "<u>one</u> and <u>two</u>",
            ),
            (
                "the the <u>the</u> the",
                "the the the the",
                "the the <u>the</u> the",
            ),
            (
                "<u>a **b**</u> c",
                "a **b** c",
                "<u>a <strong>b</strong></u> c",
            ),
            (
                "<u>**a** b</u> c",
                "**a** b c",
                "<u><strong>a</strong> b</u> c",
            ),
            (
                "see <u>the [kiln](https://example.org/k)</u>",
                "see the [kiln](https://example.org/k)",
                "see <u>the <a href=\"https://example.org/k\">kiln</a></u>",
            ),
            ("<u>5 < 6 & 7</u>", "5 < 6 & 7", "<u>5 &lt; 6 &amp; 7</u>"),
        ] {
            let (body, formatted) = sent(text, &made(text)).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((body.as_str(), formatted.as_str()), (plain, html), "{text}");
            assert_eq!(typed(&body, &formatted).as_deref(), Some(text));
        }
    }

    /// Marks inside one another may come back the other way round: the message is the same.
    #[test]
    fn what_is_corrected_is_the_same_message() {
        let text = "**<u>a</u>** and <u>~~b~~ c</u>";
        let (body, html) = sent(text, &made(text)).unwrap();
        let again = typed(&body, &html).unwrap();
        assert_eq!(sent(&again, &made(&again)).unwrap(), (body, html));
    }

    /// Each paragraph, and each thing of a list, is underlined by itself.
    #[test]
    fn an_underlining_ends_with_its_paragraph() {
        for (text, plain, html) in [
            (
                "a <u>b\n\nc</u> d",
                "a b\n\nc d",
                "<p>a <u>b</u></p>\n<p><u>c</u> d</p>\n",
            ),
            ("a <u>b\nc</u> d", "a b\nc d", "a <u>b<br />\nc</u> d"),
            (
                "- <u>b\n- c</u>",
                "- b\n- c",
                "<ul>\n<li><u>b</u></li>\n<li><u>c</u></li>\n</ul>\n",
            ),
        ] {
            let (body, formatted) = sent(text, &made(text)).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((body.as_str(), formatted.as_str()), (plain, html), "{text}");
            let again = typed(&body, &formatted).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(
                sent(&again, &made(&again)),
                Some((body, formatted)),
                "{text}: {again}"
            );
        }
        // (With the bold inside it or around it: the same words, both.)
        let text = "- <u>b\n- **c**</u>";
        let (body, html) = sent(text, &made(text)).unwrap();
        assert!(
            html.contains("<li><u><strong>c</strong></u></li>"),
            "{html}"
        );
        assert_eq!(
            typed(&body, &html).as_deref(),
            Some("- <u>b</u>\n- **<u>c</u>**")
        );
    }

    /// What someone writes about the marks, or did not finish, goes as it was typed.
    #[test]
    fn marks_that_underline_nothing_stay() {
        for text in [
            "`<u>` begins it and `</u>` ends it",
            "```\n<u>x</u>\n```",
            r"\<u>not this\</u>",
            "<u>never closed",
            "never opened</u>",
            "<u><u>twice</u></u>",
            "<u></u>",
            "a <b>bold</b> word",
        ] {
            assert_eq!(sent(text, &made(text)), None, "{text}");
        }
        // Beside one that does, the ones in code stay.
        let text = "`<u>` for <u>this</u>";
        let (body, html) = sent(text, &made(text)).unwrap();
        assert_eq!(body, "`<u>` for this");
        assert_eq!(html, "<code>&lt;u&gt;</code> for <u>this</u>");
        assert_eq!(typed(&body, &html).as_deref(), Some(text));
    }

    /// A mention and a custom emoji are shown otherwise than they were typed.
    #[test]
    fn a_mention_and_an_emoji_come_back_as_typed() {
        let html = "<u><a href=\"https://matrix.to/#/@ada:example.org\">Ada</a> come</u> \
                    <img data-mx-emoticon src=\"mxc://a/b\" alt=\":wave:\" title=\":wave:\" height=\"32\"> \
                    <u>now <img data-mx-emoticon src=\"mxc://a/b\" alt=\":wave:\"></u>";
        assert_eq!(
            typed("@Ada come :wave: now :wave:", html).as_deref(),
            Some("<u>@Ada come</u> :wave: <u>now :wave:</u>")
        );
        // Another app's message whose plain text says something else: that is what is corrected.
        assert_eq!(typed("*come*", "<u>go</u>"), None);
        assert_eq!(typed("come", "come"), None);
    }
}
