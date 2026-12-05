//! A message that is nothing but emoji.
//!
//! Such a message is shown larger than words are, as Element shows one: a thumb, a heart,
//! three faces, a whole row of them. The clients are told that a message is one
//! (`emoji_only` on a timeline item) and draw it so; what counts is decided here, once for
//! all of them.
//!
//! What counts: a message of text, of emoji and nothing else but space between them, one
//! or however many (Element also enlarges emoji-only messages regardless of their length). An emoji is one as the Unicode list of them has it (the `emojis`
//! crate, which the SDK brings along): a face, a flag, a family joined of several, a hand
//! in a skin's colour, a key cap. In a message with formatting, a custom emoji counts too:
//! a picture set in the line (MSC2545). It is what a message shows that is looked at: its
//! formatted text where it has one, else its words.

use unicode_segmentation::UnicodeSegmentation;

use crate::timeline::EventBody;

/// Whether a message is nothing but emoji: a message of text, not something said as done
/// (an emote) or by a machine (a notice).
pub(crate) fn emoji_only(body: &EventBody) -> bool {
    let EventBody::Text { text, html } = body else {
        return false;
    };
    let emoji = match html {
        Some(html) => count_in_html(html),
        None => count(text),
    };
    emoji.is_some_and(|emoji| emoji > 0)
}

/// How many emoji `text` is made of, if it is made of emoji and space alone.
fn count(text: &str) -> Option<usize> {
    let mut emoji = 0;
    for one in text.graphemes(true) {
        if one.chars().all(char::is_whitespace) {
            continue;
        }
        // Written with or without the mark that asks for the coloured picture (U+FE0F): a
        // heart is typed either way. Not so a digit or a sign from the keyboard, which with
        // that mark is the start of a key cap, and without it a digit.
        let marked = || {
            one.chars().next().is_some_and(|first| first >= '\u{203c}')
                && emojis::get(&format!("{one}\u{fe0f}")).is_some()
        };
        if emojis::get(one).is_none() && !marked() {
            return None;
        }
        // On the list, and letters all the same where they are written without that mark:
        // the signs of the law.
        if matches!(one, "©" | "®" | "™") {
            return None;
        }
        emoji += 1;
    }
    Some(emoji)
}

/// How many emoji formatted text shows, if it shows emoji and space alone: those written
/// out, and pictures set in the line. Anything else in it (a link, a list, a quotation, an
/// entity that is no space) makes it more than emoji.
fn count_in_html(html: &str) -> Option<usize> {
    let mut emoji = 0;
    let mut rest = html;
    while !rest.is_empty() {
        let (words, tag_on) = rest
            .split_once('<')
            .map_or((rest, None), |(words, on)| (words, Some(on)));
        // A space that is written as an entity is a space; no other entity is an emoji.
        let words = words.replace("&nbsp;", " ").replace("&#32;", " ");
        if words.contains('&') {
            return None;
        }
        emoji += count(&words)?;
        let Some(tag_on) = tag_on else { break };
        let (tag, after) = tag_on.split_once('>')?;
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match name.as_str() {
            // A picture in the line that the homeserver keeps: a custom emoji. (Whether it
            // says so itself, `data-mx-emoticon`, the SDK does not pass on.)
            "img" if tag.contains("mxc://") => emoji += 1,
            // What only arranges: a paragraph of emoji is emoji.
            "p" | "br" | "span" | "div" => {}
            _ => return None,
        }
        rest = after;
    }
    Some(emoji)
}

#[cfg(test)]
mod tests {
    use super::emoji_only;
    use crate::timeline::EventBody;

    fn plain(text: &str) -> bool {
        emoji_only(&EventBody::Text {
            text: text.into(),
            html: None,
        })
    }

    fn formatted(text: &str, html: &str) -> bool {
        emoji_only(&EventBody::Text {
            text: text.into(),
            html: Some(html.into()),
        })
    }

    #[test]
    fn emoji_and_nothing_else() {
        let many = "🍵 ".repeat(40);
        for alone in [
            "👍",
            "❤️",
            // The same heart without the mark for its coloured picture, as some apps send it.
            "❤",
            "😀 😀\n😀",
            " 🎉🎉🎉🎉🎉 ",
            // One each, however many characters they are written with: a flag, a family
            // joined of four, a hand in a skin's colour, a key cap, a flag of a region.
            "🇳🇱",
            "👨‍👩‍👧‍👦",
            "👋🏽",
            "5️⃣",
            "🏴󠁧󠁢󠁳󠁣󠁴󠁿",
            "🇳🇱👨‍👩‍👧‍👦👋🏽5️⃣🏴󠁧󠁢󠁳󠁣󠁴󠁿",
            // However many.
            "🎉🎉🎉🎉🎉🎉",
            many.as_str(),
        ] {
            assert!(plain(alone), "{alone:?} is emoji alone");
        }
    }

    #[test]
    fn words_and_what_only_looks_like_an_emoji() {
        // Nothing at all; words; words with an emoji; and what is no emoji: a digit, signs
        // from the keyboard, a sign of money, marks of punctuation, letters of other
        // scripts, a letter with a mark on it, the name of an emoji.
        for more in [
            "", "   ", "ok", "👍 ok", "ok 👍", "5", "#", "©", "™", "€", "…", "!?", "日本", "١٢٣",
            "é", ":wave:",
        ] {
            assert!(!plain(more), "{more:?} is not emoji alone");
        }
        // Said as something done, or by a machine: not a message of emoji.
        assert!(!emoji_only(&EventBody::Emote {
            text: "👍".into(),
            html: None,
        }));
        assert!(!emoji_only(&EventBody::Notice {
            text: "👍".into(),
            html: None,
        }));
    }

    #[test]
    fn a_custom_emoji_is_one_too() {
        let wave = r#"<img data-mx-emoticon src="mxc://example.org/wave" alt=":wave:" title=":wave:" height="32">"#;
        assert!(formatted(":wave:", wave));
        assert!(formatted(":wave: 👍", &format!("<p>{wave} 👍</p>")));
        assert!(formatted(":wave::wave:", &format!("{wave}{wave}<br/>")));
        assert!(formatted(":w:", &wave.repeat(6)));
        // As the clients are handed it: without the word that says what it is, its address
        // kept aside for them to fetch.
        assert!(formatted(
            ":wave:",
            r#"<img data-mxc="mxc://example.org/wave" alt=":wave:" title=":wave:" height="32">"#
        ));
        // Words beside it, a picture from elsewhere, or other formatting.
        assert!(!formatted(":wave: hi", &format!("{wave} hi")));
        assert!(!formatted("x", r#"<img src="https://example.org/x.png">"#));
        assert!(!formatted("👍", "<a href=\"https://example.org\">👍</a>"));
        assert!(!formatted("👍", "<blockquote>👍</blockquote>"));
        assert!(!formatted("&", "&amp;"));
        // Emoji written out, in formatted text that only arranges them.
        assert!(formatted("👍", "<p>👍</p>"));
        // What is shown counts, not the words that stand in for it.
        assert!(!formatted("👍", "<p>thumbs up</p>"));
    }
}
