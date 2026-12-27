//! The words of a formatted message, for where it is shown without its formatting: the line
//! above an answer, under a message with a thread, in the list of rooms, in a notification,
//! among what a search found.
//!
//! A message with formatting comes twice: as HTML, and as plain text for apps that show no
//! formatting. Many apps (this one too) put what was typed in the plain text, which is
//! Markdown: `[@ann](https://matrix.to/#/@ann:example.org)`, or a word between backticks.
//! Nobody should have to read that, so the words are taken from the HTML, which is also what
//! the conversation shows. A message without formatting is its plain text as it stands: what
//! looks like Markdown there may be what someone typed.
//!
//! What is read here is what `safe_html` (timeline.rs) wrote: only the elements the
//! specification allows, no deeper than it allows, without the quotation an older app puts
//! before an answer; `<`, `>` and `&` in the words and in the attributes always as entities.
//! So it is gone through once, from its start to its end, without a tree of it: what that
//! costs, and how long the words can be, grows no faster than the message.

/// Elements that stand among the words. Any other begins something of its own (a paragraph,
/// a thing in a list, a cell of a table), as a line break does.
pub(crate) const AMONG_WORDS: [&str; 16] = [
    "a", "b", "code", "del", "em", "font", "i", "img", "ins", "s", "span", "strike", "strong",
    "sub", "sup", "u",
];

/// A part of the HTML: a tag without its angle brackets, or the words up to the next one.
pub(crate) enum Part<'a> {
    Tag(&'a str),
    Words(&'a str),
}

/// The parts of safe HTML, in order.
pub(crate) fn parts(html: &str) -> impl Iterator<Item = Part<'_>> {
    let mut rest = html;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        if let Some(tag_on) = rest.strip_prefix('<') {
            let (tag, after) = tag_on.split_once('>').unwrap_or((tag_on, ""));
            rest = after;
            return Some(Part::Tag(tag));
        }
        let (words, on) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
        rest = on;
        Some(Part::Words(words))
    })
}

/// The name of a tag's element.
pub(crate) fn name_of(tag: &str) -> &str {
    tag.trim_start_matches('/')
        .split(|c: char| c.is_whitespace() || c == '/')
        .next()
        .unwrap_or_default()
}

/// What a tag says in its attribute `name`, its entities not yet read.
pub(crate) fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[start..].split_once('"').map(|(value, _)| value)
}

/// Whether the writer of safe HTML hid a part of it (a spoiler), to be shown only to who asks
/// for it.
pub(crate) fn hides_something(html: &str) -> bool {
    parts(html).any(|part| {
        matches!(part, Part::Tag(tag) if name_of(tag) == "span" && attribute(tag, "data-mx-spoiler").is_some())
    })
}

/// Why its writer hid a part of safe HTML, as they put it (a spoiler's reason): the first that
/// was given, but none in something that is hidden itself. `None` where nothing says why.
pub(crate) fn why_hidden(html: &str) -> Option<String> {
    // How many spans deep in something hidden: 0 outside it.
    let mut deep = 0_usize;
    for part in parts(html) {
        let Part::Tag(tag) = part else { continue };
        if name_of(tag) != "span" {
            continue;
        }
        if tag.starts_with('/') {
            deep = deep.saturating_sub(1);
        } else if deep > 0 {
            deep += 1;
        } else if let Some(why) = attribute(tag, "data-mx-spoiler") {
            if !why.is_empty() {
                let mut line = Line::new(' ');
                line.say(why, false);
                return Some(line.said);
            }
            deep = 1;
        }
    }
    None
}

/// The words of safe HTML without its tags: someone who is mentioned by the name written
/// there, a custom emoji by its name, the things of a list each with its mark or number. What
/// stands by itself (paragraphs, things in a list, lines) has `between` after it, a space for
/// all on one line, or a new line; every other stretch of white space is one space. Empty
/// where the HTML has no words, such as a line across the page alone.
pub(crate) fn words(html: &str, between: char) -> String {
    let mut line = Line::new(between);
    // The lists that are open, outermost first: each the number its next thing has, or none
    // where they are not numbered.
    let mut lists: Vec<Option<i64>> = Vec::new();
    let mut in_block_of_code = 0_usize;
    for part in parts(html) {
        let tag = match part {
            Part::Words(words) => {
                line.say(words, in_block_of_code > 0);
                continue;
            }
            Part::Tag(tag) => tag,
        };
        let (name, closes) = (name_of(tag), tag.starts_with('/'));
        if name == "img" {
            line.say(attribute(tag, "alt").unwrap_or_default(), false);
        }
        if AMONG_WORDS.contains(&name) {
            continue;
        }
        line.gap(if matches!(name, "td" | "th") {
            Gap::Space
        } else {
            Gap::Between
        });
        match (name, closes) {
            ("ol", false) => lists.push(Some(
                attribute(tag, "start")
                    .and_then(|start| start.parse().ok())
                    .unwrap_or(1),
            )),
            ("ul", false) => lists.push(None),
            ("ol" | "ul", true) => {
                lists.pop();
            }
            ("li", false) => line.mark(match lists.last_mut() {
                Some(Some(next)) => {
                    let number = *next;
                    *next = number.saturating_add(1);
                    format!("{number}.")
                }
                _ => "•".to_owned(),
            }),
            // (One that says nothing has no mark either.)
            ("li", true) => line.mark = None,
            ("pre", false) => in_block_of_code += 1,
            ("pre", true) => in_block_of_code = in_block_of_code.saturating_sub(1),
            _ => {}
        }
    }
    line.said
}

/// What keeps two words apart.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Gap {
    Space,
    /// The end of something that stands by itself.
    Between,
}

/// The words as they are put together.
struct Line {
    said: String,
    between: char,
    /// What goes before the next word, if one comes: nothing ends in white space.
    gap: Option<Gap>,
    /// The mark or number of the thing in a list whose words have not come yet.
    mark: Option<String>,
}

impl Line {
    fn new(between: char) -> Self {
        Self {
            said: String::new(),
            between,
            gap: None,
            mark: None,
        }
    }

    fn gap(&mut self, gap: Gap) {
        self.gap = self.gap.max(Some(gap));
    }

    fn mark(&mut self, mark: String) {
        self.mark = Some(mark);
    }

    /// Adds words as they stand in the HTML. In a block of code (`by_line`) a new line is
    /// one, elsewhere it is white space as any other.
    fn say(&mut self, words: &str, by_line: bool) {
        let mut rest = words;
        while let Some(first) = rest.chars().next() {
            let (c, length) = read(rest, first);
            rest = &rest[length..];
            if c.is_whitespace() || c.is_control() {
                self.gap(if by_line && c == '\n' {
                    Gap::Between
                } else {
                    Gap::Space
                });
                continue;
            }
            if let Some(gap) = self.gap.take()
                && !self.said.is_empty()
            {
                self.said.push(match gap {
                    Gap::Space => ' ',
                    Gap::Between => self.between,
                });
            }
            if let Some(mark) = self.mark.take() {
                self.said.push_str(&mark);
                self.said.push(' ');
            }
            self.said.push(c);
        }
    }
}

/// The character that `words`, which begins with `first`, begins with, and how many bytes it
/// takes there: read once, so that a word which itself reads `&lt;` stays that. The entities
/// are those that HTML is written out with after cleaning; there are no others.
pub(crate) fn read(words: &str, first: char) -> (char, usize) {
    if first == '&' {
        for (entity, c) in [
            ("&amp;", '&'),
            ("&lt;", '<'),
            ("&gt;", '>'),
            ("&quot;", '"'),
            ("&nbsp;", ' '),
        ] {
            if words.starts_with(entity) {
                return (c, entity.len());
            }
        }
    }
    (first, first.len_utf8())
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::room::message::MessageType;
    use serde_json::json;

    use super::{hides_something, words};
    use crate::timeline::{EventBody, describe_msgtype};

    /// A message as another client sent it.
    fn message(content: serde_json::Value) -> EventBody {
        let msgtype: MessageType = serde_json::from_value(content).unwrap();
        let text = msgtype.body().to_owned();
        describe_msgtype(&msgtype, text)
    }

    fn formatted(body: &str, html: &str) -> EventBody {
        message(json!({
            "msgtype": "m.text", "body": body,
            "format": "org.matrix.custom.html", "formatted_body": html,
        }))
    }

    #[test]
    fn the_words_come_from_the_formatting_and_the_text_stays_as_sent() {
        let typed = "[@ann](https://matrix.to/#/@ann:example.org) try `kiln --dry` _today_";
        let body = formatted(
            typed,
            "<a href=\"https://matrix.to/#/@ann:example.org\">@ann</a> try <code>kiln --dry</code> <em>today</em>",
        );
        assert_eq!(body.preview(), "@ann try kiln --dry today");
        // (Copying and correcting take the text.)
        assert!(matches!(body, EventBody::Text { text, .. } if text == typed));
    }

    /// Without formatting it is what someone typed, whatever it looks like.
    #[test]
    fn a_message_without_formatting_is_its_text() {
        let typed = "`a` *b* [c](https://example.org) <b>d</b>\n&amp;";
        for content in [
            json!({ "msgtype": "m.text", "body": typed }),
            // Nor with formatting of a kind nobody knows, or none in it.
            json!({ "msgtype": "m.text", "body": typed, "format": "org.example.rich", "formatted_body": "x" }),
            json!({ "msgtype": "m.text", "body": typed, "format": "org.matrix.custom.html", "formatted_body": " " }),
            json!({ "msgtype": "m.text", "body": typed, "format": "org.matrix.custom.html", "formatted_body": "<hr>" }),
        ] {
            assert_eq!(message(content.clone()).preview(), typed, "{content}");
        }
    }

    #[test]
    fn each_kind_of_formatting_on_one_line() {
        for (html, line) in [
            ("<b>bo</b>ld <i>and</i>\n  <u>more</u>", "bold and more"),
            ("<p>one</p><p>two</p>three", "one two three"),
            (
                "<p>one</p>\n\n<p>two<br>three<br/><br/>four</p>\n",
                "one two three four",
            ),
            (
                "<h1>Plan</h1><hr><blockquote><p>why?</p></blockquote>so",
                "Plan why? so",
            ),
            ("<div>a<div>b</div>c</div>", "a b c"),
            (
                "<ul><li>clay</li>\n<li><p>wax</p></li></ul>then",
                "• clay • wax then",
            ),
            (
                "<ol><li>a</li><li>b<ul><li>c</li></ul></li><li>d</li></ol>",
                "1. a 2. b • c 3. d",
            ),
            (
                "<ol start=\"7\"><li>a</li><li></li><li>b</li></ol>",
                "7. a 9. b",
            ),
            ("<li>loose</li>", "• loose"),
            (
                "<table><thead><tr><th>cone</th><th>heat</th></tr></thead><tbody><tr><td>6</td><td>1222</td></tr></tbody></table>",
                "cone heat 6 1222",
            ),
            (
                "<pre><code class=\"language-sh\">cd kiln\n  ./fire\n</code></pre>",
                "cd kiln ./fire",
            ),
            (
                "<details><summary>More</summary>below</details>",
                "More below",
            ),
            (
                "<a href=\"https://example.org/a?b=c&amp;d\">the list</a>.",
                "the list.",
            ),
            // An emoji of the sender's own; a picture from elsewhere is only its words.
            (
                "hot <img data-mx-emoticon src=\"mxc://example.org/abc\" alt=\":kiln:\" title=\"x\">!",
                "hot :kiln:!",
            ),
            (
                "<img src=\"https://example.org/x.png\" alt=\"a &quot;pot&quot; > b\">",
                "a \"pot\" > b",
            ),
            // Read once: what says `&lt;` still does.
            (
                "a &lt;b&gt; &amp;lt; &quot;c&quot; &eacute;&nbsp;&nbsp;&copy; &#x1F525;",
                "a <b> &lt; \"c\" é © 🔥",
            ),
            ("a\u{2028}b\tc\u{7}d", "a b c d"),
            // The quotation that older apps put before an answer.
            (
                "<mx-reply><blockquote><a href=\"https://matrix.to/#/!r:example.org/$e\">In reply to</a> no</blockquote></mx-reply>yes",
                "yes",
            ),
            ("<script>x()</script>ok<!-- no -->", "ok"),
        ] {
            assert_eq!(formatted("`plain`", html).preview(), line, "{html}");
        }
    }

    #[test]
    fn each_kind_of_message() {
        let html = "for <strong>you</strong>";
        let sent = |mut content: serde_json::Value| {
            content["format"] = json!("org.matrix.custom.html");
            content["formatted_body"] = json!(html);
            message(content).preview()
        };
        assert_eq!(
            sent(json!({ "msgtype": "m.notice", "body": "for **you**" })),
            "for you"
        );
        assert_eq!(
            sent(json!({ "msgtype": "m.emote", "body": "for **you**" })),
            "* for you"
        );
        let file = |body: &str| {
            json!({
                "msgtype": "m.image", "body": body, "filename": "pot.jpg",
                "url": "mxc://example.org/abc",
            })
        };
        assert_eq!(sent(file("for **you**")), "[image] for you");
        // (Its name alone is no caption, whatever is said with it.)
        assert_eq!(sent(file("pot.jpg")), "[image] pot.jpg");
        assert_eq!(
            message(file("for **you**")).preview(),
            "[image] for **you**"
        );
    }

    #[test]
    fn what_a_spoiler_hides_is_said_nowhere() {
        for html in [
            "it was <span data-mx-spoiler>the cat</span>",
            "<p>it was <b><span data-mx-spoiler=\"who\"><i>the cat</i></span></b></p>",
        ] {
            let body = formatted("it was the cat", html);
            assert!(
                body.preview().starts_with("Message with a spoiler"),
                "{html}"
            );
            assert!(!body.preview().contains("cat"), "{html}");
            assert_eq!(body.in_lines(), body.preview(), "{html}");
        }
        // Words about one hide nothing.
        let about = "write <code>&lt;span data-mx-spoiler=\"x\"&gt;</code>";
        assert_eq!(
            formatted("x", about).preview(),
            "write <span data-mx-spoiler=\"x\">"
        );
        assert!(!hides_something(
            "<span data-mx-color=\"#ff0000\">red</span>"
        ));
    }

    /// Why something was hidden is there to be read before it is opened: the first reason given,
    /// but none that is hidden itself.
    #[test]
    fn why_something_is_hidden_is_said() {
        for (html, said) in [
            (
                "it was <span data-mx-spoiler>the cat</span>",
                "Message with a spoiler",
            ),
            (
                "it was <span data-mx-spoiler=\" \">the cat</span>",
                "Message with a spoiler",
            ),
            (
                "it was <span data-mx-spoiler=\"who\">the cat</span>",
                "Message with a spoiler (who)",
            ),
            (
                "it was <span data-mx-spoiler=\"&quot;A &amp; B&quot; &lt;3\">the cat</span>",
                "Message with a spoiler (\"A & B\" <3)",
            ),
            (
                "<span data-mx-spoiler>a</span> <b><span data-mx-spoiler=\"who\">b</span></b> <span data-mx-spoiler=\"why\">c</span>",
                "Message with a spoiler (who)",
            ),
            (
                "<span data-mx-spoiler><i>it was</i> <span data-mx-spoiler=\"the cat\">who</span></span> <span>so</span>",
                "Message with a spoiler",
            ),
        ] {
            let body = formatted("it was the cat", html);
            assert_eq!(body.preview(), said, "{html}");
            assert_eq!(body.words_unlike_text().as_deref(), Some(said), "{html}");
        }
    }

    /// What an app shows of a message, or of a picture's caption, where it draws no formatting:
    /// nothing where the text as it was sent will do.
    #[test]
    fn words_of_its_own_where_the_text_is_not_them() {
        let caption = |body: &str, html: Option<&str>| {
            let mut content = json!({
                "msgtype": "m.image", "body": body, "filename": "pot.jpg",
                "url": "mxc://example.org/abc",
            });
            if let Some(html) = html {
                content["format"] = json!("org.matrix.custom.html");
                content["formatted_body"] = json!(html);
            }
            message(content).words_unlike_text()
        };
        let hidden = "it was <span data-mx-spoiler>the cat</span>";
        for (body, html, words) in [
            ("for **you**", Some("for <b>you</b>"), Some("for you")),
            (
                "it was the cat",
                Some(hidden),
                Some("Message with a spoiler"),
            ),
            // The same words, or none: the text is what there is.
            ("for you", Some("for <b>you</b>"), None),
            ("for **you**", Some("<hr>"), None),
            ("for **you**", None, None),
        ] {
            assert_eq!(caption(body, html).as_deref(), words, "{body} {html:?}");
            let html = html.unwrap_or_default();
            assert_eq!(
                formatted(body, html).words_unlike_text().as_deref(),
                words,
                "{body} {html}"
            );
        }
        // Not what kind of message it is, which is seen where these stand.
        let emote = message(json!({
            "msgtype": "m.emote", "body": "**waves**",
            "format": "org.matrix.custom.html", "formatted_body": "<b>waves</b>",
        }));
        assert_eq!(emote.words_unlike_text().as_deref(), Some("waves"));
        // (A file's name is no caption, whatever is said with it.)
        assert_eq!(caption("pot.jpg", Some(hidden)), None);
        assert_eq!(
            message(
                json!({ "msgtype": "m.server_notice", "body": "a", "server_notice_type": "x" })
            )
            .words_unlike_text(),
            None
        );
    }

    #[test]
    fn with_room_for_all_of_it_a_paragraph_has_its_own_line() {
        let body = formatted(
            "x",
            "<p>one\ntwo</p>\n<ul>\n<li>a</li>\n<li>b</li>\n</ul><pre><code>if x {\n    y\n}\n</code></pre><table><tr><td>6</td><td>7</td></tr><tr><td>8</td></tr></table>",
        );
        assert_eq!(body.in_lines(), "one two\n• a\n• b\nif x {\ny\n}\n6 7\n8");
    }

    /// However deep or long, the HTML is gone through once, and the words grow with its length
    /// alone; and what is broken off (which cleaned HTML never is) ends there.
    #[test]
    fn hostile_html_costs_no_more_than_its_length() {
        let deep = |n: usize| {
            format!(
                "{}deep{}",
                "<blockquote><ul><li>".repeat(n),
                "</li></ul></blockquote>".repeat(n)
            )
        };
        // As much as an event holds, through all of the way in.
        let body = formatted("x", &deep(1_500));
        assert!(body.preview().len() < 64_000);
        // Far more than one holds, into the words alone.
        assert_eq!(words(&deep(200_000), ' '), "• deep");
        let long = "<p>&amp;&lt;</p>".repeat(200_000);
        let said = words(&long, ' ');
        assert_eq!(said.len(), 3 * 200_000 - 1);
        assert_eq!(words(&"</ol></li></pre>".repeat(200_000), ' '), "");
        let list = format!("<ol start=\"9223372036854775807\">{}", "<li>a".repeat(3));
        assert!(words(&list, ' ').ends_with("9223372036854775807. a"));
        for broken in ["a<", "a<b", "a<img alt=\"b", "a<img alt=\"b>", "a</"] {
            assert_eq!(words(broken, ' '), "a", "{broken}");
        }
        assert_eq!(words("a&b &amp", ' '), "a&b &amp");
    }
}
