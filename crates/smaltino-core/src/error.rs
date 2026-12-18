use matrix_sdk::ruma::{IdParseError, api::error::ErrorKind};

/// Anything that can go wrong in the core, flattened to a message a user interface can show.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not set up the client: {0}")]
    Build(#[from] matrix_sdk::ClientBuildError),
    #[error("{0}")]
    Sdk(#[from] matrix_sdk::Error),
    #[error("{0}")]
    Http(#[from] matrix_sdk::HttpError),
    #[error("this device's keys: {0}")]
    CryptoStore(#[from] matrix_sdk::encryption::CryptoStoreError),
    #[error("sync could not be started: {0}")]
    Sync(#[from] matrix_sdk_ui::sync_service::Error),
    #[error("room list: {0}")]
    RoomList(#[from] matrix_sdk_ui::room_list_service::Error),
    #[error("timeline: {0}")]
    Timeline(#[from] matrix_sdk_ui::timeline::Error),
    #[error("could not set up the connection: {0}")]
    Tls(String),
    #[error("could not search this device's messages: {0}")]
    Search(String),
    #[error("invalid identifier: {0}")]
    Id(#[from] IdParseError),
    #[error("the stored session is not valid: {0}")]
    Session(#[from] serde_json::Error),
    #[error("what this device kept of the sign-in is not there any more")]
    StoreGone,
    #[error("that address is not the answer to this sign-in")]
    NotTheAnswer,
    #[error("{0}")]
    Recovery(#[from] matrix_sdk::encryption::recovery::RecoveryError),
    #[error("{0}")]
    RequestVerification(#[from] matrix_sdk::encryption::identities::RequestVerificationError),
    #[error("the call: {0}")]
    Call(String),
    #[error("failed to log out: {0}")]
    SignOut(String),
    #[error("this account has no identity to verify against yet")]
    NoIdentity,
    #[error("no verification is going on")]
    NoVerification,
    #[error("{0} has no verifiable identity: their app has not set up cross-signing")]
    NoIdentityOf(String),
    #[error("this device is not verified itself, so it cannot vouch for anyone")]
    CannotVouch,
    #[error("that is this account itself; verify its devices instead")]
    OwnAccount,
    #[error("that is not this account's recovery key")]
    WrongRecoveryKey,
    #[error(
        "the recovery key is right, but the server did not hand over this account's identity with it, so it verified nothing: verify this device with another one"
    )]
    RecoveryWithoutIdentity,
    #[error("that is not this account's password")]
    WrongPassword,
    #[error("that is not an email address")]
    NotAnEmail,
    #[error("that email address is on another account already")]
    EmailInUse,
    #[error("the server does not take that email address")]
    EmailDenied,
    #[error(
        "the address is not confirmed yet: give the code from the mail, or open its link first"
    )]
    EmailNotConfirmed,
    #[error("a mail was sent to that address a moment ago; ask again in a minute")]
    EmailTooSoon,
    #[error("no code was mailed to that address yet")]
    NoEmailCode,
    #[error(
        "this server confirms an address by the link in its mail, not by a code: open the link, then go on without a code"
    )]
    EmailLinkOnly,
    #[error(
        "that is not the code from the mail, or it has run out; ask for a new mail if it keeps failing"
    )]
    WrongEmailCode,
    #[error("the email address: {0}")]
    Email(String),
    #[error("no reset of the identity is going on")]
    NoIdentityReset,
    #[error(
        "the new identity is in place, but the old backup and recovery key are not all switched off yet: try again"
    )]
    IdentityResetUnfinished(#[source] Box<Error>),
    #[error("{0}")]
    ManualVerify(#[from] matrix_sdk::encryption::identities::ManualVerifyError),
    #[error("that is no place on earth: latitude -90 to 90, longitude -180 to 180")]
    NotAPlace,
    #[error("a place is shared for a minute at least")]
    NotLongEnough,
    #[error("only a room the user is no longer in can be forgotten")]
    NotLeft,
    #[error("the place is not shared in this room now: {0}")]
    NotSharingLocation(String),
    #[error("a status is one emoji, or none, and words of at most 256 bytes")]
    StatusShape,
    #[error("this room has not been replaced by another")]
    NotReplaced,
    #[error("the check code is the two digits the other device shows")]
    CheckCodeForm,
    #[error("no check code is asked for now")]
    NotAskedForCheckCode,
    #[error("nothing waits for an approval now")]
    NotAskedForApproval,
    #[error("that is not a code for signing in")]
    NotASignInCode,
    #[error("a poll needs a question and two to twenty answers")]
    PollShape,
    #[error("who sent this invitation is not known yet")]
    UnknownInviter,
    #[error("the code is five digits")]
    CodeForm,
    #[error("that is not the code")]
    WrongCode,
    #[error("too many wrong codes: try again in {0} seconds")]
    TooManyTries(u64),
    #[error("parental control does not allow that")]
    ParentalControl,
    #[error("set a code first")]
    NoCode,
    #[error("this account has no device {0} with keys")]
    UnknownDevice(String),
    #[error("that message is no longer in this conversation")]
    UnknownMessage,
    #[error("that message has not been sent yet")]
    NotSentYet,
    #[error("that is not a reference to a picture or file")]
    BadMediaSource,
    #[error("{0} is not a media type")]
    BadMime(String),
    #[error("room {0} was created, but this device could not confirm that it is encrypted")]
    EncryptionUnconfirmed(String),
    #[error("room {0} is not known to this client")]
    UnknownRoom(String),
    #[error("you are not in this room")]
    NotInRoom,
    #[error("there is nothing to send")]
    NothingToSend,
    #[error(
        "/{0} is not a command here. To send it as a message, start it with two slashes: //{0}"
    )]
    UnknownCommand(String),
    #[error("the notification settings could not be changed: {0}")]
    Notifications(#[from] matrix_sdk::NotificationSettingsError),
    #[error(
        "the server took the choice, but this device has not heard it back yet: it shows here once it has"
    )]
    ChoiceNotBack,
    #[error("\"{0}\" is not the address of a room. One looks like #room:server")]
    NotARoomAddress(String),
    /// A new room was to have an address that another room has (`M_ROOM_IN_USE`): said
    /// beside the address, which can be changed.
    #[error("another room has the address {0} already: choose another")]
    RoomAddressTaken(String),
    /// A new room was to have an address that cannot be one, as the core or the server
    /// (`M_INVALID_PARAM`) found: said beside the address too.
    #[error("{0} cannot be a room's address")]
    RoomAddressInvalid(String),
    #[error("/{0} needs {1}")]
    CommandNeeds(String, String),
    #[error("nothing was written after /{0}")]
    NothingSaid(String),
    #[error("that is not something a room can be set to")]
    NotASetting,
    #[error("that is not an address")]
    NotAnAddress,
    #[error("signing in at the server's page did not work: {0}")]
    SignIn(String),
    #[error("GIFs: {0}")]
    Gifs(String),
    #[error("that pack of stickers is not there (any more)")]
    NoSuchPack,
    #[error("a sticker needs a name of letters or digits")]
    StickerNeedsAName,
    #[error("cannot read this emoji archive or it is too large")]
    BadEmojiZip,
    #[error("check the emoji preview again before importing")]
    EmojiPreviewChanged,
    #[error("you cannot add emoji to this room")]
    CannotAddEmoji,
    #[error("not signed in")]
    NotSignedIn,
}

impl Error {
    /// The error with what lies behind it, to show to the user. Many errors say what was
    /// being done and keep why it failed in the cause beneath: "error sending request"
    /// over "connection refused", or over a certificate that has run out. Each cause is
    /// added once, unless the message above it says the same already.
    pub fn message(&self) -> String {
        // Refused because of what the server's admin did to the account (`restricted.rs`):
        // that, rather than what was being done.
        if let Some(words) = self.refused_as().and_then(words_for) {
            return words.to_owned();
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

/// What is said of an action refused because the account is suspended or locked.
const SUSPENDED: &str = "your account is suspended: you can read, but not send";
const LOCKED: &str = "your account is locked";

fn words_for(kind: &ErrorKind) -> Option<&'static str> {
    match kind {
        ErrorKind::UserSuspended => Some(SUSPENDED),
        ErrorKind::UserLocked => Some(LOCKED),
        _ => None,
    }
}

/// The words for a message that could not be sent because the account is suspended or
/// locked (`restricted.rs`), rather than the server's: also once the refusal is only text, as
/// it is kept for a message that waits to be sent again after a new start.
pub(crate) fn refused_words(error: &matrix_sdk::Error) -> Option<&'static str> {
    if let Some(kind) = error.client_api_error_kind() {
        return match kind {
            ErrorKind::TooLarge => Some(TOO_LARGE),
            kind => words_for(kind),
        };
    }
    let text = error.to_string();
    if text.contains("M_USER_SUSPENDED") {
        Some(SUSPENDED)
    } else if text.contains("M_USER_LOCKED") {
        Some(LOCKED)
    } else if text.contains("M_TOO_LARGE") {
        Some(TOO_LARGE)
    } else {
        None
    }
}

/// What is said of a message the server would not take for its size (`M_TOO_LARGE`), rather
/// than its own words ("Event too large."): asaroton takes up to 60,000 bytes in an event,
/// Synapse 65,536 with all around it. Written words come nowhere near that (a message of 20 kB
/// in an encrypted room does: the formatting repeats the words, and encryption makes them a
/// third larger again).
const TOO_LARGE: &str = "this message is too large for the server to take: send it in parts";

impl Error {
    /// What the server refused this for, where it said so in a Matrix error.
    fn refused_as(&self) -> Option<&ErrorKind> {
        match self {
            Self::Sdk(e) => e.client_api_error_kind(),
            Self::Http(e) => e.client_api_error_kind(),
            _ => None,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
