//! The application core of smaltino.
//!
//! Everything a Matrix client does that is not drawing pixels lives here, on top of
//! `matrix-rust-sdk`: signing in, syncing, the room list, timelines, sending. User interfaces
//! (web through WebAssembly, Android and iOS through generated bindings) subscribe to plain
//! data snapshots and call back into this crate; they hold no Matrix logic of their own.
//!
//! The crate builds for native targets (SQLite storage, tokio) and for the browser
//! (`IndexedDB` storage, the page's event loop) from the same source.
// The SDK's timeline futures nest deeply.
#![recursion_limit = "256"]

#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!();

mod account;
#[cfg(target_os = "android")]
pub mod android_tls;
mod announcements;
mod app;
mod as_typed;
mod bidi;
mod bundled;
mod call_answer;
mod call_away;
mod call_items;
mod call_unheard;
mod calls;
mod clock;
mod commands;
mod dates;
mod deleted_files;
mod deleted_whole;
mod details;
mod devices;
mod directory;
mod emails;
mod emoji_only;
mod error;
mod export;
mod files;
mod forwarding;
mod forwards;
mod full_rooms;
mod gestures;
mod gifs;
mod hearing;
mod held;
mod hide_selected;
#[cfg(not(target_family = "wasm"))]
mod http;
mod identities;
mod ignored;
mod invites;
mod joins;
mod key_queries;
mod knocks;
mod late_keys;
mod left;
mod links;
mod live_locations;
mod marks;
mod media;
mod nudges;
mod oauth;
mod one_line;
mod outside;
mod own_lists;
mod parental;
mod pause;
mod people;
mod person_calls;
mod pictures;
mod pins;
mod places;
mod polls;
mod posting;
mod previews;
mod privacy;
mod push;
mod qrlogin;
mod quotes;
mod read_late;
mod recent_emoji;
mod redactions;
mod renewals;
mod replaced;
mod reset_left;
mod restricted;
mod ring_again;
mod ring_end;
mod rings;
mod room_address;
mod rooms;
mod rules;
mod search;
mod security;
mod session;
mod session_end;
mod settings;
mod several;
mod sources;
mod spaces;
mod spoilers;
mod status;
mod stickers;
mod stopper;
mod subscription;
mod tending;
mod theme_choice;
mod threads;
mod timeline;
mod timeline_change;
mod transport;
mod turns;
mod typing;
mod underline;
mod unread_gaps;
mod upgrades;
mod verification;
mod woken;
pub mod words;

pub use announcements::Announcement;
pub use app::{App, StoreConfig, SyncState};
pub use bundled::{BundledPreview, OutgoingPreview};
pub use call_away::CallAway;
pub use call_items::CallStanding;
pub use calls::{
    CallEmoji, CallHandle, CallKey, CallLeaver, CallMember, CallSfu, CallStatus, CallUpdate,
};
pub use commands::{CommandHelp, Commanded, command_help};
pub use details::{Banned, Member, Role, RoomDetails, Standing};
pub use devices::Device;
pub use directory::{Access, PublicRoom, RoomPreview};
pub use emails::EmailAddresses;
pub use error::{Error, Failure, Result};
pub use export::{ExportPeriod, ExportProgress, ExportedEvent};
pub use files::{RoomFile, RoomFiles};
pub use forwards::ForwardedFrom;
pub use gifs::Gif;
pub use hearing::Hearing;
pub use hide_selected::{MarkedText, hide_selected};
#[cfg(not(target_family = "wasm"))]
pub use http::{name_the_app, user_agent};
pub use identities::IdentityChange;
pub use knocks::JoinRequest;
pub use left::LeftRoom;
pub use links::LinkTarget;
pub use live_locations::LocationShare;
pub use oauth::{OAuthSignIn, SignInWays, sign_in_ways};
pub use own_lists::OwnList;
pub use parental::Parental;
pub use people::Person;
pub use pictures::{PictureRules, ShowMedia};
pub use pins::{Pinned, Pins};
pub use places::{Place, place};
pub use polls::{RoomPoll, RoomPolls};
pub use posting::Posting;
pub use previews::{LinkPreview, MessageLink, first_link};
pub use privacy::{Presence, Privacy};
pub use qrlogin::{QrLogin, QrStep};
pub use renewals::SessionKeeper;
pub use replaced::IdentityReplaced;
pub use restricted::AccountState;
pub use ring_end::{RingEnd, ring_end};
pub use rings::Ring;
pub use room_address::{room_address_part, room_address_proposal};
pub use rooms::{
    LatestEvent, Membership, RoomList, RoomListFilter, RoomListHandle, RoomSummary, set_room_page,
};
pub use search::{SearchAbilities, SearchFilter, SearchHit, SearchKind, SearchResults};
pub use security::{DeviceTrust, IdentityReset, RecoveryStatus, Security, SignOutRisk};
pub use session::Session;
pub use settings::{History, Joining, Levels, RoomSettings};
pub use several::{NotSent, NotSentSaid, Outgoing, SentTo};
pub use sources::{AccountDataSource, EventSource, RoomSources, StateSource};
pub use spaces::{LeavingRoom, NotLeft, SpaceDeparture, SpaceHome, SpaceLeaving, WayBack};
pub use status::Status;
pub use stickers::{
    Bringing, Brought, EmojiFile, EmojiPermissions, EmojiZipImage, EmojiZipPreview, HeldPacks,
    ImagePack, LinkedPacks, NotTaken, PackDetails, PackImage, PackUse, PictureForMessage,
    ServerEmoji, ServerEmojiGroup, ServerEmojiList, SignalPack, SignalSticker, picture_for_message,
};
pub use stopper::Stopper;
pub use subscription::{Callback, Subscription};
pub use tending::{Notifying, Tending};
pub use theme_choice::ThemeChoice;
pub use threads::{MessageVersion, RoomThread};
pub use timeline::{
    Attachment, Effect, EventBody, MediaKind, Mention, PollAnswer, Reaction, Reader, ReplyPreview,
    SendState, Shield, SmallPicture, ThreadSummary, Thumbnail, TimelineHandle, TimelineItem,
    first_link_written,
};
pub use timeline_change::TimelineChange;
pub use transport::allow_plain_http;
pub use verification::{Verification, VerificationCode, VerificationEmoji};
pub use woken::Woken;
#[cfg(target_family = "wasm")]
pub use woken::{Answer, answer_in_browser};
#[cfg(not(target_family = "wasm"))]
pub use woken::{announcement_for, pictures_for};
pub use words::use_words;
