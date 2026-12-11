//! The address a new room is made with: the part before the colon of `#pottery:example.org`
//! (its localpart), on the user's own server.
//!
//! A public room is offered one made from its name, as Element X offers one; the user may
//! change it. What may be in it is decided here, once for all the clients: the spec lets an
//! alias's localpart hold anything but `:` and NUL, but an address that is read out, typed and
//! put in links keeps to the characters of a user ID's localpart (the spec's strict grammar):
//! `a-z`, `0-9` and `. _ = - +`. Not its `/`, which a link has to escape. Capitals are made
//! small, a letter with an accent its letter alone (`é` is `e`), white space a `-`, and
//! whatever else there is left out. The web client, which cannot ask the core while one types,
//! keeps the same rules in `web/src/roomAddress.ts`.

use matrix_sdk::ruma::{OwnedRoomAliasId, RoomAliasId, ServerName};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{Error, Result};

/// How long a room's alias may be, in bytes, with its `#` and its server (the spec's limit).
const ALIAS_BYTES: usize = 255;

/// How long a proposed address is at most: an address is typed and read out, and the name it
/// is made from may be long.
const PROPOSAL_CHARS: usize = 64;

/// Whether `c` may stand in an address as it is made here.
fn allowed(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '=' | '-' | '+')
}

/// What is typed as a room's address made into one, character by character: small letters,
/// accents left off, white space a `-`, whatever else may not be in one left out. Nothing is
/// taken off its ends, so that it can be typed on: `my-` becomes `my-room`.
#[must_use]
pub fn room_address_part(typed: &str) -> String {
    typed
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_whitespace() { '-' } else { c })
        .filter(|c| allowed(*c))
        .collect()
}

/// The address proposed for a room of this name: as [`room_address_part`] makes it, with a
/// run of `-` (from `A - B`, or words between which a sign was left out) one, none at its
/// ends, and at most 64 characters. Empty where the name holds nothing an address can.
#[must_use]
pub fn room_address_proposal(name: &str) -> String {
    let mut made = String::new();
    for c in room_address_part(name).chars() {
        if c == '-' && (made.is_empty() || made.ends_with('-')) {
            continue;
        }
        made.push(c);
    }
    let mut made: String = made.chars().take(PROPOSAL_CHARS).collect();
    while made.ends_with('-') {
        made.pop();
    }
    made
}

/// The alias a new room on `server` is to have, from the address part given for it, or an
/// error that says it cannot be one: empty, holding what an address made here may not (a
/// client shows what [`room_address_part`] makes of what is typed), or too long.
pub(crate) fn new_room_alias(part: &str, server: &ServerName) -> Result<OwnedRoomAliasId> {
    let full = format!("#{part}:{server}");
    if part.is_empty() || !part.chars().all(allowed) || full.len() > ALIAS_BYTES {
        return Err(Error::RoomAddressInvalid(full));
    }
    <&RoomAliasId>::try_from(full.as_str())
        .map(ToOwned::to_owned)
        .map_err(|_| Error::RoomAddressInvalid(full.clone()))
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::server_name;

    use super::*;

    #[test]
    fn what_is_typed_is_made_an_address_as_it_is_typed() {
        assert_eq!(room_address_part("Weekend Plans"), "weekend-plans");
        assert_eq!(room_address_part("my-"), "my-");
        assert_eq!(room_address_part("  two  spaces "), "--two--spaces-");
        assert_eq!(room_address_part("Café Peña"), "cafe-pena");
        assert_eq!(room_address_part("#kiln:example.org"), "kilnexample.org");
        assert_eq!(room_address_part("a/b{c}\\d,e"), "abcde");
        assert_eq!(room_address_part("x_y.z=1+2"), "x_y.z=1+2");
        assert_eq!(room_address_part("陶芸"), "");
        assert_eq!(room_address_part("🏺 pots"), "-pots");
    }

    #[test]
    fn a_name_is_made_into_a_clean_proposal() {
        assert_eq!(room_address_proposal("Weekend plans"), "weekend-plans");
        assert_eq!(room_address_proposal("  Glaze & fire!  "), "glaze-fire");
        assert_eq!(room_address_proposal("A - B"), "a-b");
        assert_eq!(
            room_address_proposal("Crème brûlée club"),
            "creme-brulee-club"
        );
        assert_eq!(room_address_proposal("🏺 Pots 🏺"), "pots");
        assert_eq!(room_address_proposal("陶芸"), "");
        assert_eq!(room_address_proposal(""), "");
        let long = room_address_proposal(&"word ".repeat(40));
        assert!(long.chars().count() <= PROPOSAL_CHARS, "{long}");
        assert!(!long.ends_with('-'), "{long}");
    }

    #[test]
    fn only_a_made_address_of_fitting_length_is_an_alias() {
        let server = server_name!("example.org");
        assert_eq!(
            new_room_alias("weekend-plans", server).unwrap().as_str(),
            "#weekend-plans:example.org"
        );
        for wrong in ["", "Weekend", "two words", "a:b", "a/b", "é"] {
            assert!(
                matches!(
                    new_room_alias(wrong, server),
                    Err(Error::RoomAddressInvalid(_))
                ),
                "{wrong:?}"
            );
        }
        let longest = "a".repeat(ALIAS_BYTES - "#:example.org".len());
        assert!(new_room_alias(&longest, server).is_ok());
        assert!(matches!(
            new_room_alias(&format!("{longest}a"), server),
            Err(Error::RoomAddressInvalid(_))
        ));
    }
}
