//! Where a quote ends in what someone types.
//!
//! In Markdown a line right under a quote belongs to it, `>` or not, as long as no empty line
//! stands between (`CommonMark`'s lazy continuation, meant for mail with long lines). In a chat
//! one quotes a line and answers on the next: the answer was shown as part of the quote (seen
//! by a user on 2026-12-24). So here a quote ends where the `>` does, and one within another
//! likewise.

use std::{borrow::Cow, ops::Range};

/// `text`, for the Markdown it is written in, with every quote ended after its last line
/// that has a `>`. What stands in a block of code is left alone.
pub(crate) fn ended(text: &str) -> Cow<'_, str> {
    ended_where(text).0
}

/// The same, with where in it something was put that is not in `text`, in order.
pub(crate) fn ended_where(text: &str) -> (Cow<'_, str>, Vec<Range<usize>>) {
    let mut out = String::new();
    let mut added = Vec::new();
    // How much of `text` is in `out`.
    let mut done = 0;
    let mut at = 0;
    // The depth of the quote that the line before could go on in.
    let mut open = 0;
    let mut code: Option<Fence> = None;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        if code.is_some() {
            follow_code(&mut code, line);
            continue;
        }
        let (depth, said) = quoted(line);
        if depth < open && !line.trim().is_empty() {
            out.push_str(&text[done..start]);
            // An empty line, in the outer quote where there is one.
            let from = out.len();
            out.push_str(&">".repeat(depth));
            out.push('\n');
            added.push(from..out.len());
            done = start;
        }
        open = if said.trim().is_empty() { 0 } else { depth };
        if depth == 0 {
            follow_code(&mut code, line);
        }
    }
    if done == 0 {
        return (Cow::Borrowed(text), added);
    }
    out.push_str(&text[done..]);
    (Cow::Owned(out), added)
}

/// Whether a block of code is open after `line`, which follows what `code` was after: none
/// where this line ends it.
pub(crate) fn follow_code(code: &mut Option<Fence>, line: &str) {
    *code = match code.take() {
        Some(fence) if fence.closed_by(line) => None,
        Some(fence) => Some(fence),
        None => Fence::opened_by(line),
    };
}

/// How many quotes deep a line is, and what it says in them.
fn quoted(line: &str) -> (usize, &str) {
    let mut depth = 0;
    let mut rest = line;
    loop {
        let inner = rest.trim_start_matches(' ');
        // (Four spaces make it code.)
        if rest.len() - inner.len() > 3 {
            return (depth, rest);
        }
        let Some(inner) = inner.strip_prefix('>') else {
            return (depth, rest);
        };
        depth += 1;
        rest = inner.strip_prefix(' ').unwrap_or(inner);
    }
}

/// The line of backticks or tildes that opened a block of code.
pub(crate) struct Fence {
    mark: char,
    long: usize,
}

impl Fence {
    pub(crate) fn opened_by(line: &str) -> Option<Self> {
        let line = line.trim();
        let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let after = line.trim_start_matches(mark);
        let long = line.len() - after.len();
        // (Backticks further on: words in code, on one line.)
        (long >= 3 && !(mark == '`' && after.contains('`'))).then_some(Self { mark, long })
    }

    pub(crate) fn closed_by(&self, line: &str) -> bool {
        let line = line.trim();
        line.len() >= self.long && line.chars().all(|c| c == self.mark)
    }
}

#[cfg(test)]
mod tests {
    use super::ended;

    #[test]
    fn a_quote_ends_where_its_mark_does() {
        for (typed, meant) in [
            // The answer right under what it answers.
            ("> Save it.\ndone", "> Save it.\n\ndone"),
            (">Save it.\ndone\nand more", ">Save it.\n\ndone\nand more"),
            (
                "> one\n> two\nyes\n> three\nno",
                "> one\n> two\n\nyes\n> three\n\nno",
            ),
            // From a quote in a quote back to the outer one, and out of both.
            ("> > one\n> two\nyes", "> > one\n>\n> two\n\nyes"),
            (">> one\nyes", ">> one\n\nyes"),
            // In a list.
            ("- point\n  > one\n  yes", "- point\n  > one\n\n  yes"),
        ] {
            assert_eq!(ended(typed), meant, "{typed:?}");
        }
    }

    #[test]
    fn what_is_no_quote_or_ended_already_stays_as_it_was() {
        for typed in [
            "",
            "just words\nand more",
            "> only this",
            "> one\n> two\n",
            "> one\n\nyes",
            "> one\n>\nyes",
            "words\n> a quote\n> goes deeper\n> > here",
            // Code is not a quote, whatever its lines begin with.
            "```\n> one\ntwo\n```",
            "~~~~ text\n> one\n~~~\ntwo\n~~~~",
            "    > one\ntwo",
            "a > b\nc",
        ] {
            assert_eq!(ended(typed), typed);
        }
        // After the code a quote is one again.
        assert_eq!(
            ended("```\n> a\nb\n```\n> c\nd"),
            "```\n> a\nb\n```\n> c\n\nd"
        );
        assert_eq!(ended("```one``` line\n> c\nd"), "```one``` line\n> c\n\nd");
    }
}
