use matrix_sdk::{
    encryption::{recovery::RecoveryError, secret_storage::SecretStorageError},
    ruma::{IdParseError, api::error::ErrorKind},
};

use crate::{
    stickers::NotTaken,
    words::{t, t_with},
};

/// Anything that can go wrong in the core, flattened to a message a user interface can show:
/// in the user's language (see the `Display` below).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    Build(#[from] matrix_sdk::ClientBuildError),
    Sdk(#[from] matrix_sdk::Error),
    Http(#[from] matrix_sdk::HttpError),
    CryptoStore(#[from] matrix_sdk::encryption::CryptoStoreError),
    Sync(#[from] matrix_sdk_ui::sync_service::Error),
    RoomList(#[from] matrix_sdk_ui::room_list_service::Error),
    Timeline(#[from] matrix_sdk_ui::timeline::Error),
    Tls(String),
    Search(String),
    Id(#[from] IdParseError),
    Session(#[from] serde_json::Error),
    StoreGone,
    NotTheAnswer,
    Recovery(#[from] matrix_sdk::encryption::recovery::RecoveryError),
    RequestVerification(#[from] matrix_sdk::encryption::identities::RequestVerificationError),
    Call(String),
    SignOut(String),
    NoAnswer,
    NoIdentity,
    NoVerification,
    NoIdentityOf(String),
    CannotVouch,
    /// Somebody in the room, by this name, whom the user had verified has another identity since:
    /// nothing is sent there until that is settled (`held.rs`).
    IdentityChanged(String),
    /// As [`Error::IdentityChanged`], of a call that was not begun for it: a sentence that stands
    /// by itself, for the apps to show as it is and not as what a call ended with.
    CallNotBegun(String),
    OwnAccount,
    WrongRecoveryKey,
    RecoveryWithoutIdentity,
    WrongPassword,
    NotAnEmail,
    EmailInUse,
    EmailDenied,
    EmailNotConfirmed,
    EmailTooSoon,
    NoEmailCode,
    EmailLinkOnly,
    WrongEmailCode,
    Email(String),
    NoIdentityReset,
    IdentityResetUnfinished(#[source] Box<Error>),
    ManualVerify(#[from] matrix_sdk::encryption::identities::ManualVerifyError),
    NotAPlace,
    NotLongEnough,
    NotLeft,
    NotSharingLocation(String),
    StatusShape,
    NotReplaced,
    CheckCodeForm,
    NotAskedForCheckCode,
    NotAskedForApproval,
    NotASignInCode,
    AVerificationCode,
    PollShape,
    /// A poll that is not the user's own, or that somebody has voted in or ended (`timeline.rs`).
    PollNotEditable,
    UnknownInviter,
    /// An invitation that was answered, or taken back, in the meantime.
    InvitationClosed,
    CodeForm,
    WrongCode,
    TooManyTries(u64),
    ParentalControl,
    /// A name that a list of the user's own cannot have, or that another has (`own_lists.rs`).
    ListName,
    ListNameTaken,
    NoSuchList,
    NoCode,
    UnknownDevice(String),
    UnknownMessage,
    NotSentYet,
    BadMediaSource,
    BadMime(String),
    EncryptionUnconfirmed(String),
    UnknownRoom(String),
    NotInRoom,
    /// A call to one person, in a conversation that is not (or no longer) an encrypted one with
    /// just them (`calls.rs`, `join_person_call`).
    NotAPersonCall,
    /// A space, or what it holds, is no longer as the page that asks shows it (`spaces.rs`).
    SpaceChanged,
    /// The server gave the same part of a space's rooms again (`spaces.rs`).
    RepeatedSpacePage,
    NothingToSend,
    /// A file to be forwarded that could not be fetched, so that no copy of it can go
    /// (`forwarding.rs`).
    FileNotFetched(#[source] Box<matrix_sdk::Error>),
    /// Files to be forwarded that are more together than this device holds at once
    /// (`forwarding.rs`).
    TooLargeToForward,
    UnknownCommand(String),
    Notifications(#[from] matrix_sdk::NotificationSettingsError),
    /// This device has yet to hear the account's rules for what is heard (`tending.rs`).
    NotificationsUnknown,
    ChoiceNotBack,
    NotARoomAddress(String),
    /// The server said nothing in time of a room looked at before it is joined.
    RoomNotTold,
    /// A join that no answer came for in all the time it was asked about (`joins.rs`).
    JoinUnanswered,
    /// A new room was to have an address that another room has (`M_ROOM_IN_USE`): said
    /// beside the address, which can be changed.
    RoomAddressTaken(String),
    /// A new room was to have an address that cannot be one, as the core or the server
    /// (`M_INVALID_PARAM`) found: said beside the address too.
    RoomAddressInvalid(String),
    CommandNeeds(String, String),
    NothingSaid(String),
    NotASetting,
    NotAnAddress,
    SignIn(String),
    /// Asked for the page where an account is made, of a server that has none, or lets nobody
    /// make one (`oauth.rs`).
    NoSignUp,
    Gifs(String),
    /// Another service than the homeserver did not give what was asked of it, in words
    /// (`outside.rs`).
    Outside(String),
    /// So many pictures do not fit in the user's own pack.
    OwnPackFull,
    /// Other devices of the user's changed their own pack each time that this one did.
    OwnPackBusy,
    /// The user left it before it was done ([`crate::Stopper`]): nothing to be told.
    Stopped,
    NoSuchPack,
    StickerNeedsAName,
    BadEmojiZip,
    /// A picture chosen for a pack that cannot go into one, or for a message and cannot go with
    /// that (`stickers/by_hand.rs`), and what its file is called, where that is known
    /// ([`Error::of_file`]): others that were chosen with it can.
    PictureRefused(Option<String>, NotTaken),
    /// More, or larger, pictures than a ZIP of a pack holds.
    PackTooLarge,
    EmojiPreviewChanged,
    CannotAddEmoji,
    CannotChangePacks,
    BadPackDetails,
    NotSignedIn,
    /// A server on plain HTTP, not on this device, where the app takes only HTTPS
    /// (`transport.rs`).
    NotSecure,
    /// The same of what a call is to go through: the SFU, or its token service
    /// (`transport.rs`, `calls.rs`).
    CallNotSecure,
    /// A homeserver that offers no SFU to publish a call on (none at its route, none in its
    /// well-known): a call there ends at once (`calls.rs`).
    NoCallServer,
    /// Someone in a call whose SFU this device may not use, as of [`Self::CallNotSecure`]:
    /// on plain HTTP elsewhere, as their membership or their token service names it
    /// (`calls.rs`, `sfu_of`). The call goes on without their sound and pictures, and the
    /// apps say so beside it, in these words, until they leave it or can be reached. Who, by
    /// their name in the room.
    MemberCallNotSecure(String),
}

/// What the error says, in the user's language (`words.rs`): each in English here, which is
/// what the apps' tables translate it by; what the SDK or the server said, in their words.
impl std::fmt::Display for Error {
    #[allow(clippy::too_many_lines)]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let said = match self {
            Self::Build(e) => t_with("could not set up the client: {problem}", &[("problem", e)]),
            Self::Sdk(e) => e.to_string(),
            Self::Http(e) => e.to_string(),
            Self::CryptoStore(e) => t_with("this device's keys: {problem}", &[("problem", e)]),
            Self::Sync(e) => t_with("sync could not be started: {problem}", &[("problem", e)]),
            Self::RoomList(e) => t_with("room list: {problem}", &[("problem", e)]),
            Self::Timeline(e) => t_with("timeline: {problem}", &[("problem", e)]),
            Self::Tls(e) => t_with(
                "could not set up the connection: {problem}",
                &[("problem", e)],
            ),
            Self::Search(e) => t_with(
                "could not search this device's messages: {problem}",
                &[("problem", e)],
            ),
            Self::Id(e) => t_with("invalid identifier: {problem}", &[("problem", e)]),
            Self::Session(e) => t_with(
                "the stored session is not valid: {problem}",
                &[("problem", e)],
            ),
            Self::StoreGone => t("what this device kept of the sign-in is not there any more"),
            Self::NotTheAnswer => t("that address is not the answer to this sign-in"),
            Self::Recovery(e) => e.to_string(),
            Self::RequestVerification(e) => e.to_string(),
            // (By itself: the apps say what it was about, "The call ended: …".)
            Self::Call(e) => e.clone(),
            Self::SignOut(e) => t_with("failed to log out: {problem}", &[("problem", e)]),
            Self::NoAnswer => t("the server did not answer in time"),
            Self::NoIdentity => t("this account has no identity to verify against yet"),
            Self::NoVerification => t("no verification is going on"),
            Self::NoIdentityOf(user) => t_with(
                "{user} has no verifiable identity: their app has not set up cross-signing",
                &[("user", user)],
            ),
            Self::CannotVouch => {
                t("this device is not verified itself, so it cannot vouch for anyone")
            }
            Self::IdentityChanged(name) => format!(
                "{} {}",
                t_with(
                    "{name}'s identity has changed since you verified them.",
                    &[("name", name)],
                ),
                nothing_is_sent(),
            ),
            Self::CallNotBegun(name) => t_with(
                "The call was not started, because {name}'s identity has changed since you verified them. Verify them again or withdraw the verification first.",
                &[("name", name)],
            ),
            Self::OwnAccount => t("that is this account itself; verify its devices instead"),
            Self::WrongRecoveryKey => t("that is not this account's recovery key"),
            Self::RecoveryWithoutIdentity => t(
                "the recovery key is right, but the server did not hand over this account's identity with it, so it verified nothing: verify this device with another one",
            ),
            Self::WrongPassword => t("that is not this account's password"),
            Self::NotAnEmail => t("that is not an email address"),
            Self::EmailInUse => t("that email address is on another account already"),
            Self::EmailDenied => t("the server does not take that email address"),
            Self::EmailNotConfirmed => t(
                "the address is not confirmed yet: give the code from the mail, or open its link first",
            ),
            Self::EmailTooSoon => {
                t("a mail was sent to that address a moment ago; ask again in a minute")
            }
            Self::NoEmailCode => t("no code was mailed to that address yet"),
            Self::EmailLinkOnly => t(
                "this server confirms an address by the link in its mail, not by a code: open the link, then go on without a code",
            ),
            Self::WrongEmailCode => t(
                "that is not the code from the mail, or it has run out; ask for a new mail if it keeps failing",
            ),
            Self::Email(e) => t_with("the email address: {problem}", &[("problem", e)]),
            Self::NoIdentityReset => t("no reset of the identity is going on"),
            Self::IdentityResetUnfinished(_) => t(
                "the new identity is in place, but the old backup and recovery key are not all switched off yet: try again",
            ),
            Self::ManualVerify(e) => e.to_string(),
            Self::NotAPlace => {
                t("that is no place on earth: latitude -90 to 90, longitude -180 to 180")
            }
            Self::NotLongEnough => t("a place is shared for a minute at least"),
            Self::NotLeft => t("only a room the user is no longer in can be forgotten"),
            Self::NotSharingLocation(e) => t_with(
                "the place is not shared in this room now: {problem}",
                &[("problem", e)],
            ),
            Self::StatusShape => {
                t("a status is one emoji, or none, and words of at most 256 bytes")
            }
            Self::NotReplaced => t("this room has not been replaced by another"),
            Self::CheckCodeForm => t("the check code is the two digits the other device shows"),
            Self::NotAskedForCheckCode => t("no check code is asked for now"),
            Self::NotAskedForApproval => t("nothing waits for an approval now"),
            Self::NotASignInCode => t("that is not a code for signing in"),
            Self::AVerificationCode => {
                t("that is a code to verify a device or a person with, not to sign in with")
            }
            Self::PollShape => t("a poll needs a question and two to twenty answers"),
            Self::PollNotEditable => {
                t("only your own poll can be changed, and only before the first vote")
            }
            Self::UnknownInviter => t("who sent this invitation is not known yet"),
            Self::InvitationClosed => t("this invitation is no longer open"),
            Self::CodeForm => t("the code is five digits"),
            Self::WrongCode => t("that is not the code"),
            Self::TooManyTries(seconds) => t_with(
                "too many wrong codes: try again in {seconds} seconds",
                &[("seconds", seconds)],
            ),
            Self::ParentalControl => t("parental control does not allow that"),
            Self::ListName => t("a list needs a name of at most 60 characters"),
            Self::ListNameTaken => t("there is already a list with that name"),
            Self::NoSuchList => t("that list is no longer there"),
            Self::NoCode => t("set a code first"),
            Self::UnknownDevice(device) => t_with(
                "this account has no device {device} with keys",
                &[("device", device)],
            ),
            Self::UnknownMessage => t("that message is no longer in this conversation"),
            Self::NotSentYet => t("that message has not been sent yet"),
            Self::BadMediaSource => t("that is not a reference to a picture or file"),
            Self::BadMime(kind) => t_with("{kind} is not a media type", &[("kind", kind)]),
            Self::EncryptionUnconfirmed(room) => t_with(
                "room {room} was created, but this device could not confirm that it is encrypted",
                &[("room", room)],
            ),
            Self::UnknownRoom(room) => {
                t_with("room {room} is not known to this client", &[("room", room)])
            }
            Self::NotInRoom => t("you are not in this room"),
            Self::NotAPersonCall => t(
                "Nobody was called: this is no longer an encrypted conversation with just the two of you.",
            ),
            Self::SpaceChanged => {
                t("the rooms in this space have changed: check the list and try again")
            }
            Self::RepeatedSpacePage => t("the server repeated a page of rooms in this space"),
            Self::NothingToSend => t("there is nothing to send"),
            Self::FileNotFetched(_) => t("the file could not be fetched"),
            Self::TooLargeToForward => t("that is too large to forward from this device"),
            Self::UnknownCommand(command) => t_with(
                "/{command} is not a command here. To send it as a message, start it with two slashes: //{command}",
                &[("command", command)],
            ),
            Self::Notifications(e) => t_with(
                "the notification settings could not be changed: {problem}",
                &[("problem", e)],
            ),
            Self::NotificationsUnknown => {
                t("this device has not received the notification settings yet")
            }
            Self::ChoiceNotBack => t(
                "the server took the choice, but this device has not heard it back yet: it shows here once it has",
            ),
            Self::NotARoomAddress(address) => t_with(
                "\"{address}\" is not the address of a room. One looks like #room:server",
                &[("address", address)],
            ),
            Self::RoomNotTold => t("the server could not say anything about this room in time"),
            Self::JoinUnanswered => t(
                "the server has not said whether this worked: if it did, the room comes into your list by itself",
            ),
            Self::RoomAddressTaken(address) => t_with(
                "another room has the address {address} already: choose another",
                &[("address", address)],
            ),
            Self::RoomAddressInvalid(address) => t_with(
                "{address} cannot be a room's address",
                &[("address", address)],
            ),
            Self::CommandNeeds(command, what) => t_with(
                "/{command} needs {what}",
                &[("command", command), ("what", what)],
            ),
            Self::NothingSaid(command) => t_with(
                "nothing was written after /{command}",
                &[("command", command)],
            ),
            Self::NotASetting => t("that is not something a room can be set to"),
            Self::NotAnAddress => t("that is not an address"),
            Self::SignIn(e) => t_with(
                "signing in at the server's page did not work: {problem}",
                &[("problem", e)],
            ),
            Self::NoSignUp => t("this server doesn't let people create an account"),
            Self::Gifs(e) => t_with("GIFs: {problem}", &[("problem", e)]),
            Self::Outside(problem) => problem.clone(),
            Self::OwnPackFull => t("your own pack has no room for so many pictures: choose fewer"),
            Self::Stopped => "stopped".to_owned(),
            Self::OwnPackBusy => t("another device is changing your own pack: try again"),
            Self::NoSuchPack => t("that pack of stickers is not there (any more)"),
            Self::StickerNeedsAName => t("a sticker needs a name of letters or digits"),
            Self::BadEmojiZip => t("cannot read these emoji files or they are too large"),
            Self::PictureRefused(file, why) => {
                let name = file.clone().unwrap_or_else(|| t("This picture"));
                let name: &[(&str, &dyn std::fmt::Display)] = &[("name", &name)];
                match why {
                    NotTaken::Kind => t_with(
                        "{name} cannot be shown by every app. Choose a PNG, JPEG, GIF or WebP picture.",
                        name,
                    ),
                    NotTaken::Unread => {
                        t_with("{name} could not be read. It may be damaged.", name)
                    }
                    NotTaken::TooLarge => {
                        t_with("{name} is too large. Choose a smaller picture.", name)
                    }
                    NotTaken::MovesTooLarge => t_with(
                        "{name} moves and is too large. A picture that moves can be up to 4 MB, and 2048 pixels on each side.",
                        name,
                    ),
                    NotTaken::Damaged => t_with(
                        "{name} can't be sent: the file is damaged, and private details in it, such as the place, can't be taken out.",
                        name,
                    ),
                }
            }
            Self::PackTooLarge => t("This pack is too large to save as a ZIP."),
            Self::EmojiPreviewChanged => t("check the emoji preview again before importing"),
            Self::CannotAddEmoji => t("you cannot add emoji to this room"),
            Self::CannotChangePacks => t("you cannot change this room's emoji and stickers"),
            Self::BadPackDetails => {
                t("a pack needs a name of at most 80 characters, and a credit of at most 200")
            }
            Self::NotSignedIn => t("not signed in"),
            Self::NotSecure => t("This server doesn't use a secure connection"),
            Self::CallNotSecure => t("Calls on this server don't use a secure connection"),
            Self::NoCallServer => {
                t("This homeserver has no call server, so calls can't be made here.")
            }
            Self::MemberCallNotSecure(name) => t_with(
                "{name} can't be heard or seen: their call server isn't secure.",
                &[("name", name)],
            ),
        };
        f.write_str(&said)
    }
}

impl Error {
    /// The error with what lies behind it, to show to the user. Many errors say what was
    /// being done and keep why it failed in the cause beneath: "error sending request"
    /// over "connection refused", or over a certificate that has run out. Each cause is
    /// added once, unless the message above it says the same already.
    pub fn message(&self) -> String {
        // A server refused for plain HTTP, also where a redirect to it lies deep beneath
        // what failed (`transport.rs`): that alone, in the same words wherever it was.
        if crate::transport::refused(self) {
            return Self::NotSecure.to_string();
        }
        // Refused because of what the server's admin did to the account (`restricted.rs`):
        // that, rather than what was being done.
        if let Some(words) = self.refused_as().and_then(words_for) {
            return words;
        }
        let mut message = self.to_string();
        let mut cause = std::error::Error::source(self);
        while let Some(error) = cause {
            let text = error.to_string();
            if !text.is_empty() && !message.contains(&text) {
                message.push_str(": ");
                message.push_str(&text);
            }
            cause = error.source();
        }
        message
    }
}

/// What is said where somebody's changed identity holds back what is sent (`held.rs`), after
/// whose it is; by these words it is known again where only the message is left
/// ([`crate::NotSent::of_message`]).
pub(crate) fn nothing_is_sent() -> String {
    t("Until you verify them again or withdraw the verification, nothing is sent here.")
}

/// What is said of an action refused because the account is suspended or locked.
fn suspended() -> String {
    t("your account is suspended: you can read, but not send")
}

fn locked() -> String {
    t("your account is locked")
}

fn words_for(kind: &ErrorKind) -> Option<String> {
    match kind {
        ErrorKind::UserSuspended => Some(suspended()),
        ErrorKind::UserLocked => Some(locked()),
        _ => None,
    }
}

/// The words for a message that could not be sent because the account is suspended or
/// locked (`restricted.rs`), rather than the server's: also once the refusal is only text, as
/// it is kept for a message that waits to be sent again after a new start.
pub(crate) fn refused_words(error: &matrix_sdk::Error) -> Option<String> {
    if let Some(kind) = error.client_api_error_kind() {
        return match kind {
            ErrorKind::TooLarge => Some(too_large()),
            kind => words_for(kind),
        };
    }
    let text = error.to_string();
    if text.contains("M_USER_SUSPENDED") {
        Some(suspended())
    } else if text.contains("M_USER_LOCKED") {
        Some(locked())
    } else if text.contains("M_TOO_LARGE") {
        Some(too_large())
    } else {
        None
    }
}

/// What is said of a message the server would not take for its size (`M_TOO_LARGE`), rather
/// than its own words ("Event too large."): asaroton takes up to 60,000 bytes in an event,
/// Synapse 65,536 with all around it. Written words come nowhere near that (a message of 20 kB
/// in an encrypted room does: the formatting repeats the words, and encryption makes them a
/// third larger again).
fn too_large() -> String {
    t("this message is too large for the server to take: send it in parts")
}

impl Error {
    /// What the server refused this for, where it said so in a Matrix error.
    pub(crate) fn refused_as(&self) -> Option<&ErrorKind> {
        match self {
            Self::Sdk(e) => e.client_api_error_kind(),
            Self::Http(e) => e.client_api_error_kind(),
            _ => None,
        }
    }
}

/// How an action of the account's own failed, where the apps say it in plain words of their
/// own (`ClientError::NoConnection` and `ClientError::Refused` in the bindings, the error's
/// `name` on the web): its password changed, the account deleted, its other devices signed
/// out, its email addresses, its recovery. What [`Error::message`] says of these names the
/// request's address and the operating system's words for a broken connection ("error
/// sending request for url (…/account/deactivate): … Connection reset by peer (os error
/// 54)"), or the server's status and code ("[403 / `M_FORBIDDEN`] …"): that is for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The server could not be reached, or the connection broke off before it answered.
    NoConnection,
    /// The server refused it, for a reason the core has no words of its own for: with what it
    /// said, in its own words, where it said something.
    Refused(Option<String>),
    /// Anything else, among it what the core says plainly itself: a wrong password, an email
    /// address the server does not take.
    Other,
}

impl Error {
    /// What kind of failure this is, as the apps tell them apart ([`Failure`]). Also where
    /// the request was one of the recovery key's secret storage (reading the key's
    /// description, as checking or using a recovery key does first, or putting the secrets on
    /// the server), which the SDK passes on inside its own errors.
    #[must_use]
    pub fn failure(&self) -> Failure {
        // (Refused here, not by the server, nor for want of a connection: said as it is.)
        if crate::transport::refused(self) {
            return Failure::Other;
        }
        match self {
            Self::Sdk(e)
            | Self::Recovery(
                RecoveryError::Sdk(e) | RecoveryError::SecretStorage(SecretStorageError::Sdk(e)),
            ) => sdk_failure(e),
            Self::Http(e) => http_failure(e),
            _ => Failure::Other,
        }
    }
}

fn sdk_failure(error: &matrix_sdk::Error) -> Failure {
    match error {
        matrix_sdk::Error::Http(e) => http_failure(e),
        e => e.as_client_api_error().map_or(Failure::Other, refused),
    }
}

fn http_failure(error: &matrix_sdk::HttpError) -> Failure {
    use matrix_sdk::HttpError;
    match error {
        // No answer: the connection could not be made, broke off, or timed out.
        HttpError::Reqwest(_) => Failure::NoConnection,
        HttpError::Cached(e) => http_failure(e),
        e => e.as_client_api_error().map_or(Failure::Other, refused),
    }
}

fn refused(refusal: &matrix_sdk::ruma::api::error::Error) -> Failure {
    Failure::Refused(crate::several::said_in(refusal))
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use matrix_sdk::{
        HttpError, RumaApiError,
        encryption::{recovery::RecoveryError, secret_storage::SecretStorageError},
        ruma::{
            api::error::{
                Error as Refusal, ErrorBody, ErrorKind, FromHttpResponseError, StandardErrorBody,
            },
            exports::http::StatusCode,
        },
    };

    use super::{Error, Failure};

    /// The server's refusal with `status` and `body`.
    fn refused(status: u16, body: ErrorBody) -> HttpError {
        let refusal = Refusal::new(StatusCode::from_u16(status).unwrap(), body);
        HttpError::Api(Box::new(FromHttpResponseError::Server(
            RumaApiError::MatrixError(refusal),
        )))
    }

    /// A request that got no answer: here, one to a port nothing listens on.
    async fn unanswered() -> HttpError {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        let request = reqwest::Client::new()
            .post(format!(
                "http://127.0.0.1:{port}/_matrix/client/v3/account/deactivate"
            ))
            .send()
            .await;
        HttpError::Reqwest(request.unwrap_err())
    }

    /// A server not reached is told apart from what the core says of it, which names the
    /// request's address and the system's words: however the core passes it on.
    #[tokio::test]
    async fn a_server_not_reached_is_told_apart() {
        let errors = [
            Error::Http(unanswered().await),
            Error::Sdk(unanswered().await.into()),
            Error::Recovery(RecoveryError::Sdk(unanswered().await.into())),
        ];
        for error in errors {
            assert_eq!(error.failure(), Failure::NoConnection, "{error:?}");
            assert!(
                error.message().contains("error sending request"),
                "{error:?}"
            );
        }
    }

    /// The same where the request was one of the recovery key's secret storage, which the SDK
    /// passes on inside an error of its own (`SecretStorageError::Sdk`): checking or using a
    /// recovery key reads the key's description from the server first. Not the raw text, and
    /// a key that is not the account's is still the core's own words.
    #[tokio::test]
    async fn a_recovery_key_request_not_reached_or_refused_is_told_apart() {
        let secret_storage = |e: HttpError| {
            Error::Recovery(RecoveryError::SecretStorage(SecretStorageError::Sdk(
                e.into(),
            )))
        };
        let cut_off = secret_storage(unanswered().await);
        assert_eq!(cut_off.failure(), Failure::NoConnection, "{cut_off:?}");
        let forbidden = ErrorBody::Standard(StandardErrorBody::new(
            ErrorKind::Forbidden,
            "Not your account data".to_owned(),
        ));
        let refused = secret_storage(refused(403, forbidden));
        assert_eq!(
            refused.failure(),
            Failure::Refused(Some("Not your account data".to_owned())),
            "{refused:?}"
        );
        assert_eq!(Error::WrongRecoveryKey.failure(), Failure::Other);
    }

    /// A refusal the core has no words for is told apart, with the server's own words where
    /// it gave some; what the core says plainly itself is not.
    #[test]
    fn a_refusal_is_told_apart_with_the_servers_words() {
        let weak = ErrorBody::Standard(StandardErrorBody::new(
            ErrorKind::WeakPassword,
            " Password is too short. ".to_owned(),
        ));
        assert_eq!(
            Error::Sdk(refused(400, weak).into()).failure(),
            Failure::Refused(Some("Password is too short.".to_owned()))
        );
        let own_shape = ErrorBody::Json(serde_json::json!({ "error": "Not now" }));
        assert_eq!(
            Error::Http(refused(403, own_shape)).failure(),
            Failure::Refused(Some("Not now".to_owned()))
        );
        let page = ErrorBody::NotJson {
            bytes: "<html>Bad gateway</html>".into(),
            deserialization_error: std::sync::Arc::new(
                serde_json::from_str::<serde_json::Value>("<").unwrap_err(),
            ),
        };
        assert_eq!(
            Error::Http(refused(502, page)).failure(),
            Failure::Refused(None)
        );
        for plain in [
            Error::WrongPassword,
            Error::EmailInUse,
            Error::ParentalControl,
        ] {
            assert_eq!(plain.failure(), Failure::Other, "{plain:?}");
        }
    }
}
