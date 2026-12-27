//! Commands written where a message is written, for those who know them from IRC and
//! from other Matrix clients: `/invite`, `/kick`, `/topic`, `/join` and their kind.
//!
//! These act on the room or the account. The ones that only change what is sent, such
//! as `/me`, are part of sending a message: see `said` in `timeline.rs`.

use matrix_sdk::ruma::{
    UserId,
    events::{
        poll::start::PollKind,
        poll::unstable_start::{
            NewUnstablePollStartEventContent, UnstablePollAnswer, UnstablePollStartContentBlock,
            UnstablePollStartEventContent,
        },
        room::message::{MessageType, RoomMessageEventContent, TextMessageEventContent},
    },
};
use serde::Serialize;

use crate::{App, Error, Result};

/// What asks a poll: `question` and two to twenty `answers`; `several` lets each choose as
/// many as they like, and `hidden` keeps who chose what until the poll has ended.
pub(crate) fn poll_start(
    question: &str,
    answers: &[&str],
    several: bool,
    hidden: bool,
) -> Result<NewUnstablePollStartEventContent> {
    let question = question.trim();
    let answers: Vec<&str> = answers
        .iter()
        .map(|answer| answer.trim())
        .filter(|answer| !answer.is_empty())
        .collect();
    if question.is_empty() || !(2..=20).contains(&answers.len()) {
        return Err(Error::PollShape);
    }
    // For those whose client knows no polls: the question and the answers.
    let plain = std::iter::once(question.to_owned())
        .chain(
            answers
                .iter()
                .enumerate()
                .map(|(n, a)| format!("{}. {a}", n + 1)),
        )
        .collect::<Vec<_>>()
        .join("\n");
    let count = answers.len();
    let answers = answers
        .iter()
        .enumerate()
        .map(|(n, answer)| UnstablePollAnswer::new((n + 1).to_string(), *answer))
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| Error::PollShape)?;
    let mut poll = UnstablePollStartContentBlock::new(question, answers);
    poll.kind = if hidden {
        PollKind::Undisclosed
    } else {
        PollKind::Disclosed
    };
    if several {
        poll.max_selections =
            matrix_sdk::ruma::UInt::try_from(count).unwrap_or(matrix_sdk::ruma::uint!(1));
    }
    Ok(NewUnstablePollStartEventContent::plain_text(plain, poll))
}

/// What came of looking for a command in what was written.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Commanded {
    /// Whether it was a command of this kind, and is done. If not, what was written is
    /// still to be sent as a message.
    pub done: bool,
    /// Whether the room it was written in was left by it.
    pub left: bool,
    /// The room to go to now, if the command led to one.
    pub room: Option<String>,
    /// Every command there is, when that was what was asked for (`/help`); else empty.
    pub help: Vec<CommandHelp>,
}

/// One command, for the list that `/help` shows.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommandHelp {
    /// How it is written, such as `/kick @user:server [reason]`.
    pub usage: String,
    /// What it does, in a few words.
    pub does: String,
}

/// Every command, in the order `/help` lists them: those that change what is sent, those
/// for the room, those for oneself and for other rooms.
const COMMANDS: [(&str, &str); 27] = [
    (
        "/me words",
        "Says what you do: reads as \"* Your name words\".",
    ),
    (
        "/slap name",
        "Slaps them around a bit with a large trout, as mIRC had it.",
    ),
    (
        "/plain words",
        "Sends the words exactly as written, without formatting.",
    ),
    (
        "/spoiler words",
        "Hides the words until their reader asks for them.",
    ),
    ("/shrug [words]", "Puts ¯\\_(ツ)_/¯ before the words."),
    (
        "/tableflip [words]",
        "Puts (╯°□°）╯︵ ┻━┻ before the words.",
    ),
    (
        "/unflip [words]",
        "Puts ┬──┬ ノ( ゜-゜ノ) before the words.",
    ),
    ("/lenny [words]", "Puts ( ͡° ͜ʖ ͡°) before the words."),
    (
        "/confetti [words]",
        "Puts 🎉 after the words: confetti, for everyone who has the conversation open.",
    ),
    ("/fireworks [words]", "Puts 🎆 after the words: fireworks."),
    (
        "/snow [words]",
        "Puts ❄️ after the words: snow. Also: /snowfall.",
    ),
    ("/hearts [words]", "Puts 💝 after the words: hearts."),
    ("/balloons [words]", "Puts 🎈 after the words: balloons."),
    ("/bubbles [words]", "Puts 🫧 after the words: soap bubbles."),
    ("//words", "Sends a message that starts with a slash."),
    (
        "/poll question | answer | answer",
        "Asks the room a question with answers to choose from.",
    ),
    ("/topic words", "Sets what this room is about."),
    (
        "/roomname words",
        "Gives this room a new name. Also: /name.",
    ),
    ("/invite @user:server", "Invites someone to this room."),
    (
        "/kick @user:server [reason]",
        "Takes someone out of this room. Also: /remove.",
    ),
    ("/ban @user:server [reason]", "Bans someone from this room."),
    ("/unban @user:server", "Lifts a ban."),
    (
        "/nick name",
        "Changes the name others see for you, in every room.",
    ),
    (
        "/join #room:server",
        "Joins a room by its address and goes there. Also: /j.",
    ),
    ("/part", "Leaves this room. Also: /leave."),
    (
        "/msg @user:server [words]",
        "Opens the conversation with one person, and sends the words if there are any. Also: /query.",
    ),
    ("/help", "Shows this list. Also: /commands."),
];

/// Every command with what it does, as `/help` lists them.
pub fn command_help() -> Vec<CommandHelp> {
    COMMANDS
        .iter()
        .map(|(usage, does)| CommandHelp {
            usage: (*usage).to_owned(),
            does: (*does).to_owned(),
        })
        .collect()
}

/// The command at the start of what was written, in small letters, and what follows it.
/// A command is a slash and a word of letters; two slashes, or a path such as
/// `/etc/hosts`, are none.
pub(crate) fn command_of(text: &str) -> Option<(String, &str)> {
    let after = text.strip_prefix('/')?;
    let (command, rest) = match after.find(char::is_whitespace) {
        Some(at) => (&after[..at], after[at..].trim()),
        None => (after, ""),
    };
    (!command.is_empty() && command.chars().all(|c| c.is_ascii_alphabetic()))
        .then(|| (command.to_ascii_lowercase(), rest))
}

/// The person a command names first, and what is written after them, if anything.
fn person<'a>(command: &str, rest: &'a str) -> Result<(&'a UserId, Option<&'a str>)> {
    let (who, then) = match rest.find(char::is_whitespace) {
        Some(at) => (&rest[..at], rest[at..].trim()),
        None => (rest, ""),
    };
    let who = <&UserId>::try_from(who).map_err(|_| {
        Error::CommandNeeds(
            command.to_owned(),
            crate::words::t("who it is about, by their Matrix ID: @name:server"),
        )
    })?;
    Ok((who, (!then.is_empty()).then_some(then)))
}

/// The words a command is about, which it cannot do without.
fn words<'a>(command: &str, rest: &'a str) -> Result<&'a str> {
    if rest.is_empty() {
        Err(Error::NothingSaid(command.to_owned()))
    } else {
        Ok(rest)
    }
}

impl App {
    /// Does what was written in the room `room_id`, if it is one of these commands:
    ///
    /// - `/invite @user:server`
    /// - `/kick @user:server [reason]` (also `/remove`), `/ban @user:server [reason]`,
    ///   `/unban @user:server`
    /// - `/topic words`, `/roomname words` (also `/name`)
    /// - `/nick name`: the name others see, in every room
    /// - `/join #room:server` or `/join !id:server` (also `/j`)
    /// - `/part` (also `/leave`)
    /// - `/msg @user:server [words]` (also `/query`): the conversation with one person
    /// - `/help` (also `/commands`): the list of all commands, in `help`
    ///
    /// Anything else is left alone, with `done` false: it is a message, to be sent as
    /// one. A command that cannot be done is an error that says why; nothing is sent.
    pub async fn run_command(&self, room_id: &str, text: &str) -> Result<Commanded> {
        let Some((command, rest)) = command_of(text) else {
            return Ok(Commanded::default());
        };
        let mut outcome = Commanded {
            done: true,
            ..Commanded::default()
        };
        match command.as_str() {
            "help" | "commands" => outcome.help = command_help(),
            "invite" => {
                let (who, _) = person(&command, rest)?;
                self.invite(room_id, who.as_str()).await?;
            }
            "kick" | "remove" => {
                let (who, why) = person(&command, rest)?;
                self.room(room_id)?.kick_user(who, why).await?;
            }
            "ban" => {
                let (who, why) = person(&command, rest)?;
                self.ban_member(room_id, who.as_str(), why).await?;
            }
            "unban" => {
                let (who, _) = person(&command, rest)?;
                self.unban_member(room_id, who.as_str()).await?;
            }
            "poll" => {
                let mut parts = rest.split('|').map(str::trim).filter(|p| !p.is_empty());
                let question = parts.next();
                let answers: Vec<_> = parts.collect();
                let (Some(question), true) = (question, (2..=20).contains(&answers.len())) else {
                    return Err(Error::CommandNeeds(
                        command,
                        crate::words::t(
                            "a question and two to twenty answers, with | between them",
                        ),
                    ));
                };
                // An open poll of one answer each: who chose what is seen as the votes come in.
                // In its place among what is sent in the room (`turns.rs`).
                let room = self.room(room_id)?;
                let start = poll_start(question, &answers, false, false)?;
                let _turn = self.take_turn(room.room_id()).await;
                crate::turns::queue(&room, UnstablePollStartEventContent::New(start).into())
                    .await?;
            }
            "topic" => {
                self.set_room_topic(room_id, words(&command, rest)?).await?;
            }
            "roomname" | "name" => {
                self.set_room_name(room_id, words(&command, rest)?).await?;
            }
            "nick" => self.set_display_name(words(&command, rest)?).await?,
            "join" | "j" => {
                let wanted = words(&command, rest)?;
                let wanted = wanted.split_whitespace().next().unwrap_or(wanted);
                outcome.room = Some(self.join(wanted).await?);
            }
            "part" | "leave" => {
                self.leave_room(room_id).await?;
                outcome.left = true;
            }
            "msg" | "query" => {
                let (who, said) = person(&command, rest)?;
                let room = self.start_direct_chat(who.as_str()).await?;
                if let Some(said) = said {
                    let to = self.room(&room)?;
                    let _turn = self.take_turn(to.room_id()).await;
                    let (plain, formatted) =
                        crate::timeline::with_formatting(said.to_owned(), said, false);
                    let mut content = TextMessageEventContent::plain(plain);
                    content.formatted = formatted;
                    let content = RoomMessageEventContent::new(MessageType::Text(content));
                    crate::turns::queue(&to, content.into()).await?;
                }
                outcome.room = Some(room);
            }
            _ => return Ok(Commanded::default()),
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::{command_help, command_of, person};

    #[test]
    fn help_lists_every_command_once() {
        let help = command_help();
        assert!(help.iter().any(|c| c.usage == "/help"));
        assert!(
            help.iter()
                .all(|c| c.usage.starts_with('/') && !c.does.is_empty())
        );
        // Each command the core knows is in the list, by its own name or as "Also:".
        let all = help
            .iter()
            .flat_map(|c| [c.usage.as_str(), c.does.as_str()])
            .collect::<Vec<_>>()
            .join(" ");
        for name in [
            "me",
            "slap",
            "plain",
            "spoiler",
            "shrug",
            "tableflip",
            "unflip",
            "lenny",
            "poll",
            "topic",
            "roomname",
            "name",
            "invite",
            "kick",
            "remove",
            "ban",
            "unban",
            "nick",
            "join",
            "j",
            "part",
            "leave",
            "msg",
            "query",
            "help",
        ] {
            assert!(all.contains(&format!("/{name}")), "{name}");
        }
    }

    #[test]
    fn a_command_is_a_slash_and_a_word() {
        assert_eq!(
            command_of("/Topic  kilns and glazes "),
            Some(("topic".to_owned(), "kilns and glazes"))
        );
        assert_eq!(command_of("/part"), Some(("part".to_owned(), "")));
        for none in ["hello", "//topic x", "/etc/hosts", "/ x", "/2", " /part"] {
            assert_eq!(command_of(none), None, "{none}");
        }
    }

    #[test]
    fn a_person_is_named_by_their_id() {
        let (who, why) = person("ban", "@fay:example.org  glaze thief").unwrap();
        assert_eq!(
            (who.as_str(), why),
            ("@fay:example.org", Some("glaze thief"))
        );
        assert_eq!(person("invite", "@fay:example.org").unwrap().1, None);
        assert!(person("invite", "fay").is_err());
        assert!(person("invite", "").is_err());
    }
}
