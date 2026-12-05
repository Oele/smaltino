//! Names as others chose them, without what would turn the app's own words around.
//!
//! A name may hold the characters that tell text which way to run: an override (RLO, say)
//! makes everything after it read right to left until it is closed. Left open in a name, it
//! went on into the words the app put around the name, and inside a file's name it hid the
//! real ending: `photo<RLO>gnp.apk` reads "photokpa.png". The apps isolate every name they put
//! into a sentence; here, what such a name opens and does not close is taken out, so that
//! it cannot even turn the rest of the name around. What opens and closes again in the name
//! stays: a name written partly right to left may need it.

use std::borrow::Cow;

/// Opens an embedding or an override, closed by PDF (U+202C): LRE, RLE, LRO, RLO.
fn opens_embedding(c: char) -> bool {
    matches!(c, '\u{202A}' | '\u{202B}' | '\u{202D}' | '\u{202E}')
}

/// Opens an isolate, closed by PDI (U+2069): LRI, RLI, FSI.
fn opens_isolate(c: char) -> bool {
    matches!(c, '\u{2066}' | '\u{2067}' | '\u{2068}')
}

const PDF: char = '\u{202C}';
const PDI: char = '\u{2069}';

/// `name` without the direction controls it opens and does not close, nor those that close
/// what it never opened. Pairs that match, properly nested, stay.
pub(crate) fn unpaired_removed(name: &str) -> Cow<'_, str> {
    if !name
        .chars()
        .any(|c| opens_embedding(c) || opens_isolate(c) || c == PDF || c == PDI)
    {
        return Cow::Borrowed(name);
    }
    let chars: Vec<char> = name.chars().collect();
    let mut kept = vec![true; chars.len()];
    // The openers not yet closed, by their place.
    let mut open: Vec<usize> = Vec::new();
    for (at, &c) in chars.iter().enumerate() {
        if opens_embedding(c) || opens_isolate(c) {
            open.push(at);
        } else if c == PDF {
            // Closes the embedding opened last, if that is what was opened last inside the
            // isolate it is in (a PDF does not reach out of an isolate).
            match open.last() {
                Some(&last) if opens_embedding(chars[last]) => {
                    open.pop();
                }
                _ => kept[at] = false,
            }
        } else if c == PDI {
            // Closes the isolate opened last, and with it the embeddings opened inside it
            // and not closed: those are the unpaired ones.
            if let Some(isolate) = open.iter().rposition(|&at| opens_isolate(chars[at])) {
                for unclosed in open.drain(isolate + 1..) {
                    kept[unclosed] = false;
                }
                open.pop();
            } else {
                kept[at] = false;
            }
        }
    }
    for unclosed in open {
        kept[unclosed] = false;
    }
    Cow::Owned(
        chars
            .iter()
            .zip(kept)
            .filter_map(|(&c, kept)| kept.then_some(c))
            .collect(),
    )
}

/// As [`unpaired_removed`], for an owned name.
pub(crate) fn cleaned(name: String) -> String {
    match unpaired_removed(&name) {
        Cow::Borrowed(_) => name,
        Cow::Owned(cleaned) => cleaned,
    }
}

#[cfg(test)]
mod tests {
    use super::unpaired_removed;

    #[test]
    fn what_a_name_opens_and_leaves_open_is_taken_out() {
        let clean = |name: &str| unpaired_removed(name).into_owned();
        // A file's name that hides its ending.
        assert_eq!(clean("photo\u{202E}gnp.apk"), "photognp.apk");
        // A name that would turn the app's words after it around.
        assert_eq!(clean("\u{202E}Ada"), "Ada");
        assert_eq!(clean("Ada\u{2067}"), "Ada");
        // What closes nothing.
        assert_eq!(clean("Ada\u{202C}\u{2069}"), "Ada");
        // Pairs that match stay, nested too.
        assert_eq!(clean("a\u{202B}b\u{202C}c"), "a\u{202B}b\u{202C}c");
        assert_eq!(
            clean("a\u{2068}b\u{202E}c\u{202C}\u{2069}"),
            "a\u{2068}b\u{202E}c\u{202C}\u{2069}"
        );
        // An isolate's end closes it, and the override left open inside it goes.
        assert_eq!(
            clean("a\u{2067}b\u{202E}c\u{2069}d"),
            "a\u{2067}bc\u{2069}d"
        );
        // A PDF does not close an embedding outside the isolate it is in.
        assert_eq!(
            clean("\u{202E}a\u{2068}b\u{202C}\u{2069}"),
            "a\u{2068}b\u{2069}"
        );
        // Names without any are as they were; marks are not pairs and stay.
        assert_eq!(clean("Zoë \u{200F}שרה"), "Zoë \u{200F}שרה");
    }
}
