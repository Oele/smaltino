//! What the core says to the user, in the user's language.
//!
//! The core words a few things itself: why something could not be done (`Error`), and the
//! like. Each is written in English where it is said, as the apps write theirs, and looked up
//! by that wording in the apps' own tables (web/src/i18n), which each app hands over as it
//! starts and again when its language changes ([`use_words`]). Until then, and for a text the
//! table does not have, the English stands. What the server or the SDK said is passed on in
//! their words: only the core's own around it is translated.
//!
//! scripts/check-i18n.py finds the texts by the calls of [`t`] and [`t_with`] here, as it
//! finds the apps' by theirs, and fails the check when one has no translation.

use std::{
    collections::HashMap,
    fmt::Display,
    hash::BuildHasher,
    sync::{LazyLock, RwLock},
};

/// The table of the language the app speaks now: English wording to the user's.
static WORDS: LazyLock<RwLock<HashMap<String, String>>> = LazyLock::new(RwLock::default);

/// The words of the language the app speaks: its table, by English wording (empty for
/// English). Called as the app starts, before the core says anything, and again when the
/// user chooses another language.
pub fn use_words<S: BuildHasher>(words: HashMap<String, String, S>) {
    if let Ok(mut table) = WORDS.write() {
        *table = words.into_iter().collect();
    }
}

/// `text` in the user's language.
pub fn t(text: &str) -> String {
    WORDS
        .read()
        .ok()
        .and_then(|table| table.get(text).cloned())
        .unwrap_or_else(|| text.to_owned())
}

/// As [`t`], with `{name}` in it replaced by the value given for `name`: in one pass, so that
/// a value that holds `{room}` (a name can, as can what a server said) stays as it is.
pub fn t_with(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let said = t(text);
    let mut out = String::with_capacity(said.len());
    let mut rest = said.as_str();
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let named = after.find('}').and_then(|close| {
            let name = &after[..close];
            values
                .iter()
                .find(|(given, _)| *given == name)
                .map(|(_, value)| (close, value))
        });
        if let Some((close, value)) = named {
            out.push_str(&value.to_string());
            rest = &after[close + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test for all of it: the table is the whole process's, and tests run side by side.
    #[test]
    fn a_text_is_said_in_the_language_given_and_in_english_without_one() {
        // English, with no table: as written, with what varies in its place.
        assert_eq!(t("that is not the code"), "that is not the code");
        assert_eq!(
            t_with(
                "invalid identifier: {problem}",
                &[("problem", &"it rang {out}")]
            ),
            "invalid identifier: it rang {out}"
        );
        assert_eq!(
            t_with(
                "/{command} is not a command here. To send it as a message, start it with two slashes: //{command}",
                &[("command", &"kiln")]
            ),
            "/kiln is not a command here. To send it as a message, start it with two slashes: //kiln"
        );
        // A name that is not given stays as it is; so does a brace that opens nothing.
        assert_eq!(t_with("{a} and {b", &[("a", &1)]), "1 and {b");

        use_words(HashMap::from([(
            "too many wrong codes: try again in {seconds} seconds".to_owned(),
            "te vaak een verkeerde code: probeer het over {seconds} seconden opnieuw".to_owned(),
        )]));
        assert_eq!(
            t_with(
                "too many wrong codes: try again in {seconds} seconds",
                &[("seconds", &30)]
            ),
            "te vaak een verkeerde code: probeer het over 30 seconden opnieuw"
        );
        assert_eq!(
            crate::Error::TooManyTries(30).message(),
            "te vaak een verkeerde code: probeer het over 30 seconden opnieuw"
        );
        // Not in the table: English.
        assert_eq!(t("that is not the code"), "that is not the code");
        use_words(HashMap::new());
        assert_eq!(
            crate::Error::TooManyTries(30).message(),
            "too many wrong codes: try again in 30 seconds"
        );
    }
}
