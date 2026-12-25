//! Parental control: on this device, for this account, a parent can switch on a mode in
//! which the app shows, and answers to, only the rooms and the people they allowed. While
//! it holds, the room list shows nothing else, invitations are not shown, and rings and
//! announcements come only from what is allowed; whatever would reach anyone else (a new
//! conversation, joining a room, inviting) is refused. A code of five digits opens it
//! again: then everything is as without it, until it is locked once more.
//!
//! What is allowed is kept in the account's own store on this device, not in its account
//! data: it is for this phone or this browser, and another device of the account cannot
//! change it. The code is kept only as a salted hash.

use std::{
    collections::HashSet,
    fmt::Write,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use matrix_sdk::{Client, Room, RoomMemberships, RoomState, ruma::TransactionId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::{App, Error, Person, Result, rings::now_ms, stickers::hidden};

/// Where it is kept, in the account's store.
const STORE_KEY: &[u8] = b"smaltino.parental";

/// How many digits a code has.
const CODE_LENGTH: usize = 5;

/// How many wrong codes in a row are let through before the next try has to wait, and for
/// how long: five digits are guessed in a hundred thousand tries, not in a few.
const TRIES: u32 = 5;
const WAIT_MS: u64 = 30_000;

/// What is kept on this device.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Stored {
    enabled: bool,
    /// The salt and the SHA-256 of salt and code, in hexadecimal; empty while no code is set.
    salt: String,
    hash: String,
    rooms: Vec<String>,
    people: Vec<String>,
}

/// Parental control as the interface shows it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Parental {
    /// Whether it is switched on.
    pub enabled: bool,
    /// Whether a code is set: it cannot be switched on before.
    pub has_code: bool,
    /// Whether it holds now: switched on, and not opened with the code.
    pub locked: bool,
    /// The rooms that are allowed, by ID.
    pub rooms: Vec<String>,
    /// The people that are allowed, by Matrix ID: a direct conversation with one of them is.
    pub people: Vec<String>,
}

/// What the rest of the core goes by: whether it holds, and what it lets through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rules {
    pub locked: bool,
    rooms: HashSet<String>,
    people: HashSet<String>,
}

impl Rules {
    /// Whether a room may be seen and used: anything, while it does not hold; else a room
    /// that is allowed, or a direct conversation with someone who is. Never an invitation.
    pub(crate) fn allows(&self, room: &Room) -> bool {
        if !self.locked {
            return true;
        }
        if room.state() == RoomState::Invited {
            return false;
        }
        self.rooms.contains(room.room_id().as_str())
            || room
                .direct_targets()
                .iter()
                .any(|them| self.people.contains(them.as_str()))
    }

    /// Whether something from `room` may be announced: anything, while it does not hold;
    /// else only from a room that is allowed, and no invitation. `room` is the room as
    /// this device knows it, if it does.
    pub(crate) fn announces(&self, room: Option<&Room>, is_invitation: bool) -> bool {
        !self.locked || (!is_invitation && room.is_some_and(|room| self.allows(room)))
    }
}

/// The rules as a process that is not the app goes by them (the one woken for a single
/// message, `woken.rs`): what was kept on this device, holding whenever it is switched
/// on. Only the app knows whether it was opened with the code, so here it never is.
/// `None` when what was kept could not be read: then nothing is known to be allowed.
pub(crate) async fn kept_rules(client: &Client) -> Option<Rules> {
    match client.state_store().get_custom_value(STORE_KEY).await {
        Ok(Some(bytes)) => {
            let stored: Stored = serde_json::from_slice(&bytes).unwrap_or_default();
            Some(rules_of(&stored, false))
        }
        Ok(None) => Some(Rules::default()),
        Err(e) => {
            tracing::warn!("parental control could not be read: {e}");
            None
        }
    }
}

/// The parental control of one account on this device.
#[derive(Debug)]
pub(crate) struct Guard {
    client: Client,
    stored: Mutex<Stored>,
    /// Opened with the code, until locked again.
    open: AtomicBool,
    rules: watch::Sender<Rules>,
    /// Wrong codes in a row, and until when (milliseconds since 1970) the next must wait.
    misses: Mutex<(u32, u64)>,
}

impl Guard {
    /// What was kept, read once when the account is opened; it holds from the start.
    pub(crate) async fn load(client: &Client) -> Self {
        let stored: Stored = match client.state_store().get_custom_value(STORE_KEY).await {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Ok(None) => Stored::default(),
            Err(e) => {
                tracing::warn!("parental control could not be read: {e}");
                Stored::default()
            }
        };
        let (rules, _) = watch::channel(rules_of(&stored, false));
        Self {
            client: client.clone(),
            stored: Mutex::new(stored),
            open: AtomicBool::new(false),
            rules,
            misses: Mutex::new((0, 0)),
        }
    }

    pub(crate) fn rules(&self) -> watch::Receiver<Rules> {
        self.rules.subscribe()
    }

    /// Whether it holds now.
    pub(crate) fn locked(&self) -> bool {
        self.rules.borrow().locked
    }

    /// Refuses what parental control does not allow while it holds.
    pub(crate) fn check(&self) -> Result<()> {
        if self.locked() {
            Err(Error::ParentalControl)
        } else {
            Ok(())
        }
    }

    /// Refuses a room that parental control does not allow while it holds.
    pub(crate) fn check_room(&self, room: &Room) -> Result<()> {
        if self.rules.borrow().allows(room) {
            Ok(())
        } else {
            Err(Error::ParentalControl)
        }
    }

    fn status(&self) -> Parental {
        let stored = self.stored.lock().unwrap_or_else(PoisonError::into_inner);
        Parental {
            enabled: stored.enabled,
            has_code: !stored.hash.is_empty(),
            locked: stored.enabled && !self.open.load(Ordering::SeqCst),
            rooms: stored.rooms.clone(),
            people: stored.people.clone(),
        }
    }

    /// Keeps what changed, and has the rest of the core go by it.
    async fn keep(&self, change: impl FnOnce(&mut Stored)) -> Result<Parental> {
        let now = {
            let mut stored = self.stored.lock().unwrap_or_else(PoisonError::into_inner);
            change(&mut stored);
            stored.clone()
        };
        let bytes = serde_json::to_vec(&now)?;
        self.client
            .state_store()
            .set_custom_value(STORE_KEY, bytes)
            .await
            .map_err(matrix_sdk::Error::from)?;
        self.publish();
        Ok(self.status())
    }

    fn publish(&self) {
        let rules = {
            let stored = self.stored.lock().unwrap_or_else(PoisonError::into_inner);
            rules_of(&stored, self.open.load(Ordering::SeqCst))
        };
        self.rules.send_if_modified(|now| {
            let changed = *now != rules;
            *now = rules;
            changed
        });
    }
}

fn rules_of(stored: &Stored, open: bool) -> Rules {
    Rules {
        locked: stored.enabled && !open,
        rooms: stored.rooms.iter().cloned().collect(),
        people: stored.people.iter().cloned().collect(),
    }
}

fn hash(salt: &str, code: &str) -> String {
    let digest = Sha256::new()
        .chain_update(salt.as_bytes())
        .chain_update(b":")
        .chain_update(code.as_bytes())
        .finalize();
    digest.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

fn well_formed(code: &str) -> Result<()> {
    if code.len() == CODE_LENGTH && code.bytes().all(|b| b.is_ascii_digit()) {
        Ok(())
    } else {
        Err(Error::CodeForm)
    }
}

impl App {
    /// Parental control as it stands on this device.
    pub fn parental(&self) -> Parental {
        self.parental.status()
    }

    /// Sets the code: five digits. Not while parental control holds; it has to be opened
    /// with the code it has first.
    pub async fn set_parental_code(&self, code: &str) -> Result<Parental> {
        self.parental.check()?;
        well_formed(code)?;
        let salt = TransactionId::new().to_string();
        let hashed = hash(&salt, code);
        self.parental
            .keep(|stored| {
                stored.salt = salt;
                stored.hash = hashed;
            })
            .await
    }

    /// Opens parental control with its code: until it is locked again, everything is as
    /// without it. After five wrong codes in a row, the next has to wait half a minute.
    pub fn unlock_parental(&self, code: &str) -> Result<Parental> {
        let guard = &self.parental;
        let now = now_ms();
        {
            let misses = guard.misses.lock().unwrap_or_else(PoisonError::into_inner);
            if misses.1 > now {
                return Err(Error::TooManyTries((misses.1 - now).div_ceil(1000)));
            }
        }
        let right = {
            let stored = guard.stored.lock().unwrap_or_else(PoisonError::into_inner);
            !stored.hash.is_empty() && hash(&stored.salt, code) == stored.hash
        };
        let mut misses = guard.misses.lock().unwrap_or_else(PoisonError::into_inner);
        if !right {
            misses.0 += 1;
            if misses.0 >= TRIES {
                *misses = (0, now + WAIT_MS);
            }
            return Err(Error::WrongCode);
        }
        *misses = (0, 0);
        drop(misses);
        guard.open.store(true, Ordering::SeqCst);
        guard.publish();
        Ok(guard.status())
    }

    /// Locks parental control again, if it is switched on.
    pub fn lock_parental(&self) -> Parental {
        self.parental.open.store(false, Ordering::SeqCst);
        self.parental.publish();
        self.parental.status()
    }

    /// Switches parental control on or off, with what it allows. Not while it holds; and
    /// not on before a code is set. Switched on, it stays open until it is locked: whoever
    /// switched it on is still at its settings, and it is locked as they are left.
    pub async fn set_parental(
        &self,
        enabled: bool,
        rooms: Vec<String>,
        people: Vec<String>,
    ) -> Result<Parental> {
        self.parental.check()?;
        if enabled && !self.parental.status().has_code {
            return Err(Error::NoCode);
        }
        if enabled {
            self.parental.open.store(true, Ordering::SeqCst);
        }
        self.parental
            .keep(|stored| {
                stored.enabled = enabled;
                stored.rooms = rooms;
                stored.people = people;
            })
            .await
    }

    /// The people of the rooms the user is in (joined, or invited as into a new
    /// conversation of two), without the user: those whom parental control can allow. Each once, in the order of their names.
    pub async fn people_of_rooms(&self) -> Result<Vec<Person>> {
        let own = self.client.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        let mut seen = HashSet::new();
        let mut people = Vec::new();
        for room in self.client.joined_rooms() {
            if hidden(&room) {
                continue;
            }
            // (Asked of the server where this device does not hold them all: a list of rooms
            // does not bring every member along.)
            for member in room
                .members(RoomMemberships::JOIN | RoomMemberships::INVITE)
                .await?
            {
                if member.user_id() == own || !seen.insert(member.user_id().to_owned()) {
                    continue;
                }
                people.push(Person::of(&member));
            }
        }
        people.sort_by_key(|person| {
            person
                .display_name
                .clone()
                .unwrap_or_else(|| person.user_id.clone())
                .to_lowercase()
        });
        Ok(people)
    }
}
