//! Hiding something in a message as it is written (a spoiler), for which Markdown has no mark:
//! `||words||`, as in other chat apps, becomes the element Matrix has for it,
//! `<span data-mx-spoiler>words</span>`, which apps cover until their reader asks for it.
//!
//! The marks are looked for in what Markdown makes of the message, with where in it each part
//! was typed: so not in code, in the address of a link or among the cells of a table, and
//! never behind a `\`. Marks that have a space inside them (`a || b`), or are not in pairs, stay
//! as they were typed. `||reason|words||` is no way to say why something is hidden: whoever
//! hides `yes|no` would show the first of the two to everyone.
//!
//! The message's plain text, which apps without formatting show, and many a notification, has
//! [`STANDS_IN`] in the place of what is hidden. (The specification proposes a link to a file
//! with the words there. We put them nowhere: in an encrypted room that file would be the one
//! thing its server can read.) So the words are in the HTML alone, and what goes back into the
//! box to be corrected is written from that (`as_typed.rs`).

use std::{borrow::Cow, collections::HashMap, ops::Range};

use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, html::push_html};

use crate::one_line::{AMONG_WORDS, name_of};

/// What the plain text has in the place of something hidden: as the specification has it,
/// without its link.
pub(crate) const STANDS_IN: &str = "[Spoiler]";

/// The mark, before and after what it hides.
pub(crate) const MARK: &str = "||";

const OPENS: &str = "<span data-mx-spoiler>";
const CLOSES: &str = "</span>";

/// What `ruma` reads a message with.
const OPTIONS: Options = Options::ENABLE_TABLES.union(Options::ENABLE_STRIKETHROUGH);

/// A message that hides something, as it goes.
pub(crate) struct Hiding {
    pub(crate) html: String,
    /// Where in what was typed the hidden parts are, marks and all, in order.
    pub(crate) parts: Vec<Range<usize>>,
}

/// `text`, typed as Markdown, with what stands between marks hidden, or all of it (`all`,
/// which is what `/spoiler` asks for); `None` where it hides nothing.
pub(crate) fn hiding(text: &str, all: bool) -> Option<Hiding> {
    if !all && !text.contains(MARK) && !names_the_element(text) {
        return None;
    }
    let (ended, added) = crate::quotes::ended_where(text);
    let (ended, mut found) = without_lines_of_marks(ended);
    let events: Vec<Placed> = Parser::new_ext(&ended, OPTIONS)
        .into_offset_iter()
        .map(|(event, at)| match event {
            Event::SoftBreak => (Event::HardBreak, at),
            _ => (event, at),
        })
        .collect();
    let tags = Tags::of(&events);
    let mut cuts = marks(&ended, &events, &mut found);
    found.extend(tags.hiding(&events, &mut cuts));
    if all {
        found.push(Part {
            at: 0..ended.len(),
            opens: OPENS.to_owned(),
        });
    }
    let parts = outermost(found);
    // An element typed as HTML that ends elsewhere than in its own paragraph, or nowhere, hides
    // what an app makes of it: the plain text says nothing of the message then.
    let open_ended = tags.open_ended(&events);
    if parts.is_empty() && !open_ended {
        return None;
    }
    let html = written(&hidden(&ended, events, &tags, &cuts, &parts));
    if open_ended {
        let parts = std::iter::once(0..text.len()).collect();
        return Some(Hiding { html, parts });
    }
    let typed = |at: usize| {
        at - added
            .iter()
            .map(|added| added.end.min(at).saturating_sub(added.start))
            .sum::<usize>()
    };
    Some(Hiding {
        html,
        parts: parts
            .into_iter()
            .map(|part| typed(part.at.start)..typed(part.at.end))
            .collect(),
    })
}

/// `text` without what it hides, for what is asked about while it is written: nobody is asked
/// for the page of a link that is hidden.
pub(crate) fn in_sight(text: &str) -> Cow<'_, str> {
    let Some(hiding) = hiding(text, false) else {
        return Cow::Borrowed(text);
    };
    Cow::Owned(replaced(text, &hiding.parts, &[]))
}

/// `text` with [`STANDS_IN`] in the place of each of `parts`, and without each of `cuts` (what
/// else is left out of the plain text); both in order.
pub(crate) fn replaced(text: &str, parts: &[Range<usize>], cuts: &[Range<usize>]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    let mut parts = parts.iter().peekable();
    let mut cuts = cuts.iter().peekable();
    loop {
        let part = parts.peek().map_or(text.len(), |part| part.start);
        if let Some(cut) = cuts.next_if(|cut| cut.start < part) {
            out.push_str(&text[done..cut.start]);
            done = cut.end;
            continue;
        }
        let Some(part) = parts.next() else { break };
        out.push_str(&text[done..part.start]);
        out.push_str(STANDS_IN);
        done = part.end;
        while cuts.next_if(|cut| cut.start < part.end).is_some() {}
    }
    out.push_str(&text[done..]);
    out
}

/// Whether a tag, or any of `text`, may be of the element that hides something.
fn names_the_element(text: &str) -> bool {
    const NAME: &[u8] = b"data-mx-spoiler";
    text.as_bytes()
        .windows(NAME.len())
        .any(|some| some.eq_ignore_ascii_case(NAME))
}

/// Something of the message as Markdown reads it, with where that was typed.
type Placed<'a> = (Event<'a>, Range<usize>);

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

/// Marks on lines of their own hide the lines between them, a list or a block of code too:
/// the first two such lines, the next two, and so on, but none in a block of code. Those lines
/// are made empty here (as long as they were: everything keeps its place), which is what they
/// are to Markdown, and what they hide is returned.
fn without_lines_of_marks(text: Cow<'_, str>) -> (Cow<'_, str>, Vec<Part>) {
    let mut lines: Vec<usize> = Vec::new();
    let mut code = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        crate::quotes::follow_code(&mut code, line);
        if code.is_none() && line.trim() == MARK {
            lines.push(at + line.len() - line.trim_start().len());
        }
        at += line.len();
    }
    let mut out = String::new();
    let mut done = 0;
    let mut found = Vec::new();
    for &[opens, closes] in lines.as_chunks::<2>().0 {
        let between = opens + MARK.len()..closes;
        if text[between.clone()].trim().is_empty() {
            continue;
        }
        out.push_str(&text[done..opens]);
        out.push_str("  ");
        out.push_str(&text[between]);
        out.push_str("  ");
        done = closes + MARK.len();
        found.push(Part {
            at: opens..done,
            opens: OPENS.to_owned(),
        });
    }
    if found.is_empty() {
        return (text, found);
    }
    out.push_str(&text[done..]);
    (Cow::Owned(out), found)
}

/// Finds the marks among the words of the message: adds what each pair of them hides to
/// `found`, and returns what is not to be seen of the message (the marks themselves), in order.
fn marks(text: &str, events: &[Placed], found: &mut Vec<Part>) -> Vec<Range<usize>> {
    let mut open: Vec<usize> = Vec::new();
    let mut cuts = Vec::new();
    // Where the last thing that was hidden ends.
    let mut done = 0;
    for (Range { start, end }, since) in runs(text, events) {
        let opens = text[end..].starts_with(|c: char| !c.is_whitespace());
        let closes = !open.is_empty() && text[..start].ends_with(|c: char| !c.is_whitespace());
        // An address that is no link to Markdown is made one by the app that shows it.
        let word = text[done.max(since)..start]
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or_default();
        let opens = opens && (closes || !(word.contains("://") || word.starts_with("www.")));
        // Three of them: one is of the words. Four: one thing hidden right after another.
        let (closes, opens) = match end - start {
            2 | 3 if closes => (Some(end - 2), None),
            2 | 3 if opens => (None, Some(start)),
            4 if closes && opens => (Some(start), Some(start + 2)),
            _ => continue,
        };
        if let Some(closes) = closes
            && let Some(opened) = open.pop()
        {
            done = closes + MARK.len();
            cuts.push(opened..opened + MARK.len());
            cuts.push(closes..done);
            found.push(Part {
                at: opened..done,
                opens: OPENS.to_owned(),
            });
        }
        open.extend(opens);
    }
    cuts.sort_by_key(|cut| cut.start);
    cuts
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
                    let begun = open
                        .iter()
                        .rposition(|(_, other)| other.is_none_or(|o| o.eq_ignore_ascii_case(name)));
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
                let among = matches!(
                    tag,
                    TagEnd::Emphasis
                        | TagEnd::Strong
                        | TagEnd::Strikethrough
                        | TagEnd::Link
                        | TagEnd::Image
                );
                say(event, part_of(&at).filter(|_| among), false);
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
mod tests {
    use super::{hiding, in_sight, replaced};

    fn sent(text: &str) -> Option<(String, String)> {
        let hiding = hiding(text, false)?;
        Some((replaced(text, &hiding.parts, &[]), hiding.html))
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
        ] {
            assert_eq!(sent(text), None, "{text}");
        }
    }

    /// An element that hides words holds no paragraphs, and does not end in the middle of
    /// another: all that was asked for is hidden.
    #[test]
    fn nothing_between_the_marks_is_shown() {
        for (text, plain, html) in [
            (
                "a ||b\n\nc|| d",
                "a [Spoiler] d",
                "<p>a [b]</p>\n<p>[c] d</p>\n",
            ),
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
                "||a\n\n```\nb\n```\n\nc||",
                "[Spoiler]",
                "<p>[a]</p>\n<pre><code>[b\n]</code></pre>\n<p>[c]</p>\n",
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

    /// What it costs to read grows no faster than the message.
    #[test]
    fn a_message_full_of_marks_is_read_at_once() {
        for one in [
            "||a",
            "||a ",
            "||a||",
            "<u>||",
            "**||a",
            "||\n",
            "> ||a\n",
            "|| <span data-mx-spoiler>",
        ] {
            let text = one.repeat(60_000 / one.len());
            let began = std::time::Instant::now();
            let _ = sent(&text);
            assert!(
                began.elapsed().as_secs() < 5,
                "{one}: {:?}",
                began.elapsed()
            );
        }
    }
}
