//! The account's identity replaced on another device. A device that was confirmed knows which
//! identity it was confirmed with. When the account has another one afterwards, somebody made
//! that on another device ("Can't confirm?" in Element, "Start over with a new identity" here):
//! mostly the user, who lost their recovery key; it can also be someone else who got into the
//! account. Until 25 December 2026 such a device said no more than a new sign-in does ("Confirm
//! it is you ..."), and nobody could tell from it what had happened. Now it says what did, where
//! it was probably done, and the apps ask whether that was the user.
//!
//! That the identity is another one is the SDK's to know, and it keeps it over restarts
//! (`has_verification_violation` of the account's own identity). What it does not keep is on
//! which device that was done; this does, as it was first seen, for as long as the new identity
//! is not confirmed here.

use futures_util::{Stream, StreamExt, future::ready, stream};
use matrix_sdk::{
    Client,
    ruma::{DeviceId, DeviceKeyAlgorithm, UserId, canonical_json::to_canonical_value},
};
use matrix_sdk_crypto::{store::CryptoStoreError, types::MasterPubkey};
use serde::{Deserialize, Serialize};

use crate::{bidi, rings::now_ms};

/// Where what was first seen of a replacement is kept, in the account's store on this device.
const STORE_KEY: &[u8] = b"smaltino.identity_replaced";

/// How much of a device's name is told: it was chosen by whoever signed in there, and is to
/// leave room for the question beside it.
const NAME_AT_MOST: usize = 40;

/// The account has another identity than the one this device was confirmed with: it was
/// replaced on another device, and nothing here has confirmed the new one yet.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IdentityReplaced {
    /// The device it was probably done on: the only one that had signed the new identity when
    /// it was first seen here, which the device that makes one does. (Being confirmed with it
    /// by a recovery key or by comparing leaves no such mark; another app may leave one then.)
    /// `None` where that says nothing: no device signed it, or more than one had by then.
    pub device_id: Option<String>,
    /// What that device calls itself, cut to a length. Whoever signed in there chose it: it
    /// helps to recognise the device, and proves nothing of who that was.
    pub device_name: Option<String>,
    /// When this device noticed, in milliseconds since the Unix epoch: it may have been done
    /// before, while this device was off. `None` where it was so already when this was first
    /// looked at.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub noticed: Option<u64>,
}

/// What was first seen of a replacement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Noted {
    /// The new identity's key: another replacement after this one is noted anew.
    identity: String,
    /// The device whose name is on the new identity as its only signer.
    by: Option<String>,
    /// Whether that signature was found to be that device's.
    checked: bool,
    /// What the device called itself last; kept for when it is signed out.
    name: Option<String>,
    at: Option<u64>,
}

/// Whether the account's identity was replaced on another device since this one was confirmed,
/// and what is known of that. `live`: whether the account was looked at before, so that what is
/// found for the first time happened (or came in) just now.
pub(crate) async fn look(
    client: &Client,
    live: bool,
) -> Result<Option<IdentityReplaced>, CryptoStoreError> {
    let encryption = client.encryption();
    let (Some(own), Some(this)) = (client.user_id(), client.device_id()) else {
        return Ok(None);
    };
    let Some(identity) = encryption
        .get_user_identity(own)
        .await?
        .filter(matrix_sdk::encryption::identities::UserIdentity::has_verification_violation)
    else {
        return Ok(None);
    };
    let master = identity.master_key();
    let Some(key) = master.get_first_key().map(|key| key.to_base64()) else {
        return Ok(None);
    };
    let before = noted(client).await.filter(|noted| noted.identity == key);
    let mut now = before.clone().unwrap_or_else(|| Noted {
        by: only_signer(master, own, &key).filter(|by| by.as_str() != this.as_str()),
        identity: key,
        checked: false,
        name: None,
        at: live.then(now_ms),
    });
    if let Some(by) = &now.by
        && let Some(device) = encryption.get_device(own, by.as_str().into()).await?
    {
        now.checked = now.checked || signed_it(&device, master, own);
        now.name = device.display_name().and_then(shown_name);
        if !now.checked {
            now.by = None;
            now.name = None;
        }
    }
    if before.as_ref() != Some(&now) {
        keep(client, &now).await;
    }
    // (A signer this device has never seen the keys of is only a claim of the server's.)
    let known = now.checked;
    Ok(Some(IdentityReplaced {
        device_id: now.by.filter(|_| known),
        device_name: now.name.filter(|_| known),
        noticed: now.at,
    }))
}

/// Tells whenever the account's own identity changes, as this device has it: another one came,
/// or it was confirmed here.
pub(crate) async fn news_of_the_identity(client: &Client) -> impl Stream<Item = ()> + use<> {
    let own = client.user_id().map(ToOwned::to_owned);
    let news = client.encryption().user_identities_stream().await;
    if let Err(e) = &news {
        tracing::warn!("no news of the account's identity: {e}");
    }
    stream::iter(news.ok()).flatten().filter_map(move |news| {
        let ours = own
            .as_ref()
            .is_some_and(|own| news.new.contains_key(own) || news.changed.contains_key(own));
        ready(ours.then_some(()))
    })
}

/// The one device that signed the identity's key, beside that key itself; `None` for none, and
/// for more than one.
fn only_signer(master: &MasterPubkey, own: &UserId, key: &str) -> Option<String> {
    let mut signers = master
        .signatures()
        .get(own)?
        .keys()
        .filter(|id| id.algorithm() == DeviceKeyAlgorithm::Ed25519)
        .map(|id| id.key_name().as_str())
        .filter(|name| *name != key);
    let first = signers.next()?;
    signers.next().is_none().then(|| first.to_owned())
}

/// Whether the signature of `device` on the identity's key is really that device's.
fn signed_it(
    device: &matrix_sdk::encryption::identities::Device,
    master: &MasterPubkey,
    own: &UserId,
) -> bool {
    let id: &DeviceId = device.device_id();
    let (Some(key), Some(words)) = (device.ed25519_key(), signed_words(master)) else {
        return false;
    };
    master
        .signatures()
        .get(own)
        .into_iter()
        .flatten()
        .filter(|(by, _)| by.key_name() == id)
        .filter_map(|(_, signature)| signature.as_ref().ok()?.ed25519())
        .any(|signature| key.verify(words.as_bytes(), &signature).is_ok())
}

/// What is signed of an identity's key: all of it but the signatures, as canonical JSON.
fn signed_words(master: &MasterPubkey) -> Option<String> {
    let mut whole = serde_json::to_value(master.as_ref()).ok()?;
    let members = whole.as_object_mut()?;
    members.remove("signatures");
    members.remove("unsigned");
    Some(to_canonical_value(whole).ok()?.to_string())
}

/// A device's name as it is told: on one line, cut to a length, and unable to turn the words
/// around it. `None` for a name of nothing.
fn shown_name(name: &str) -> Option<String> {
    let line = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut = if line.chars().count() > NAME_AT_MOST {
        let start: String = line.chars().take(NAME_AT_MOST - 1).collect();
        format!("{}…", start.trim_end())
    } else {
        line
    };
    Some(bidi::cleaned(cut)).filter(|name| !name.is_empty())
}

async fn noted(client: &Client) -> Option<Noted> {
    match client.state_store().get_custom_value(STORE_KEY).await {
        Ok(bytes) => serde_json::from_slice(&bytes?).ok(),
        Err(e) => {
            tracing::warn!("what was noted of the identity's replacement could not be read: {e}");
            None
        }
    }
}

async fn keep(client: &Client, noted: &Noted) {
    let Ok(bytes) = serde_json::to_vec(noted) else {
        return;
    };
    let store = client.state_store();
    if let Err(e) = store.set_custom_value(STORE_KEY, bytes).await {
        tracing::warn!("what was seen of the identity's replacement could not be kept: {e}");
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{UserId, user_id};
    use matrix_sdk_crypto::types::{CrossSigningKey, MasterPubkey};
    use serde_json::json;

    use super::{NAME_AT_MOST, only_signer, shown_name, signed_words};

    const KEY: &str = "nqOvzeuGWT/sRx3h7+MHoInYj3Uk2LD/unI9kDYcHwk";
    const SIGNATURE: &str =
        "Bs7Iw+Dlq+J2aAKzmLnzbKAIJIVnnLZrGfV2uHSbsdqkFFwPqgPnHBxdHrdxYa5CKsH3aZ+lbKMfzV6mlVNrBw";

    fn own() -> &'static UserId {
        user_id!("@ada:example.org")
    }

    /// The key of an identity, signed by itself and by `devices`.
    fn signed_by(devices: &[&str]) -> MasterPubkey {
        let mut signatures = json!({ format!("ed25519:{KEY}"): SIGNATURE });
        for device in devices {
            signatures[format!("ed25519:{device}")] = json!(SIGNATURE);
        }
        let key: CrossSigningKey = serde_json::from_value(json!({
            "user_id": own(),
            "usage": ["master"],
            "keys": { format!("ed25519:{KEY}"): KEY },
            "signatures": { own().as_str(): signatures },
        }))
        .unwrap();
        MasterPubkey::try_from(key).unwrap()
    }

    #[test]
    fn a_device_is_named_only_where_it_alone_signed() {
        let signer = |devices: &[&str]| only_signer(&signed_by(devices), own(), KEY);
        assert_eq!(signer(&[]), None);
        assert_eq!(signer(&["LAPTOP"]).as_deref(), Some("LAPTOP"));
        assert_eq!(signer(&["LAPTOP", "TABLET"]), None);
    }

    #[test]
    fn what_is_signed_leaves_the_signatures_out() {
        assert_eq!(
            signed_words(&signed_by(&["LAPTOP"])).unwrap(),
            format!(
                r#"{{"keys":{{"ed25519:{KEY}":"{KEY}"}},"usage":["master"],"user_id":"@ada:example.org"}}"#
            )
        );
    }

    #[test]
    fn a_device_s_name_is_cut_and_kept_on_its_line() {
        assert_eq!(shown_name("  "), None);
        assert_eq!(
            shown_name("Element\n on  Chrome").as_deref(),
            Some("Element on Chrome")
        );
        assert_eq!(shown_name("\u{202E}Ada").as_deref(), Some("Ada"));
        let long = shown_name(&"confirmed by the bank ".repeat(9)).unwrap();
        assert!(long.chars().count() <= NAME_AT_MOST, "{long}");
        assert!(long.ends_with('…'), "{long}");
    }
}
