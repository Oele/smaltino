//! What a reset of the account's identity leaves behind when the server took the new identity
//! and a request after that failed: the recovery and the backup of the old identity, which the
//! user gave up with the reset (`security.rs`). Until they are gone the account takes no new
//! recovery key ("a backup already exists"), and it has one that opens only what was given up.
//!
//! What was given up is known when the reset begins, and kept in the account's store until it
//! is gone: what is left is given up at the next try of the reset, before a new recovery key,
//! and when the app begins again. (Until 26 December 2026 an app that was ended in between
//! forgot it.) Only that recovery and that backup: another device may have made new ones since,
//! for the new identity.

use std::sync::{Arc, Mutex};

use matrix_sdk::{
    Client,
    ruma::{
        api::{client::backup::get_latest_backup_info, error::ErrorKind},
        events::GlobalAccountDataEventType,
        serde::Raw,
    },
};
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Where what is still to be given up is kept, in the account's store on this device.
const STORE_KEY: &[u8] = b"smaltino.identity_reset_left";

/// The recovery and the backup that an account had when a reset of its identity began.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GivenUp {
    /// The key that the account's secrets lay under (`m.secret_storage.default_key`).
    recovery: Option<String>,
    /// The version of the backup of message keys.
    backup: Option<String>,
}

impl GivenUp {
    /// What the server has now, to be given up by a reset that begins.
    pub(crate) async fn of(client: &Client) -> Result<Self> {
        Ok(Self {
            recovery: recovery(client).await?,
            backup: backup(client).await?,
        })
    }
}

/// What is left of a reset that the server took, if anything is.
#[derive(Default)]
pub(crate) struct ResetLeft {
    left: Mutex<Option<GivenUp>>,
    /// Held while a reset is being finished: a new recovery key waits for it.
    pub(crate) finishing: tokio::sync::Mutex<()>,
}

impl ResetLeft {
    /// With what the app before this one left, which is given up now, in the background.
    pub(crate) async fn load(client: &Client) -> Arc<Self> {
        let left = match client.state_store().get_custom_value(STORE_KEY).await {
            Ok(bytes) => bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok()),
            Err(e) => {
                tracing::warn!("what a reset of the identity left could not be read: {e}");
                None
            }
        };
        let some = left.is_some();
        let this = Arc::new(Self {
            left: Mutex::new(left),
            finishing: tokio::sync::Mutex::default(),
        });
        if some {
            let (client, this) = (client.clone(), this.clone());
            matrix_sdk::executor::spawn(async move {
                client
                    .encryption()
                    .wait_for_e2ee_initialization_tasks()
                    .await;
                if let Err(e) = this.finish(&client).await {
                    tracing::warn!("{}", e.message());
                }
            });
        }
        this
    }

    /// Whether something is left.
    pub(crate) fn is_some(&self) -> bool {
        self.left.lock().expect("reset left").is_some()
    }

    /// The server took a reset that gave up `given_up`, and then a request failed.
    pub(crate) async fn note(&self, client: &Client, given_up: GivenUp) {
        let bytes = serde_json::to_vec(&given_up).unwrap_or_default();
        *self.left.lock().expect("reset left") = Some(given_up);
        if let Err(e) = client
            .state_store()
            .set_custom_value(STORE_KEY, bytes)
            .await
        {
            tracing::warn!("what a reset of the identity left could not be kept: {e}");
        }
    }

    /// Switches off what a reset of the identity that the server took gives up of the old
    /// identity, where a request failed before the SDK had done it; nothing where none did.
    /// A new recovery key waits for it, as for the reset itself.
    pub(crate) async fn finish(&self, client: &Client) -> Result<()> {
        let _finishing = self.finishing.lock().await;
        let left = self.left.lock().expect("reset left").clone();
        let Some(given_up) = left else {
            return Ok(());
        };
        give_up(client, &given_up)
            .await
            .map_err(|e| Error::IdentityResetUnfinished(Box::new(e)))?;
        *self.left.lock().expect("reset left") = None;
        if let Err(e) = client.state_store().remove_custom_value(STORE_KEY).await {
            // (Done once more at the next start, then: it finds nothing of it.)
            tracing::warn!("what a reset of the identity left is still kept: {e}");
        }
        Ok(())
    }
}

/// What `IdentityResetHandle::reset` does once the server has taken the new identity
/// (in `CrossSigningResetHandle::auth` from the upload on, then in
/// `Recovery::reset_backup_and_recovery`, which the SDK keeps to itself), each part again
/// as it may be the one that failed: this device signed with the new identity, the old
/// recovery switched off and the old backup deleted, and a new backup made where the SDK
/// makes one by itself.
async fn give_up(client: &Client, given_up: &GivenUp) -> Result<()> {
    let encryption = client.encryption();
    if let Some(device) = encryption.get_own_device().await?
        && !device.is_cross_signed_by_owner()
    {
        device.verify().await?;
    }
    // (Account data cannot be deleted: the SDK writes it empty.) Before the backup goes,
    // since that makes the SDK work out anew whether there is recovery, and nothing else
    // here does: so also where it is empty already.
    let now = recovery(client).await?;
    if now.is_none() || now == given_up.recovery {
        client
            .account()
            .set_account_data_raw(
                GlobalAccountDataEventType::SecretStorageDefaultKey,
                Raw::new(&serde_json::json!({}))?.cast_unchecked(),
            )
            .await?;
    }
    let now = backup(client).await?;
    if now.is_none() || now == given_up.backup {
        encryption.backups().disable_and_delete().await?;
    }
    if !encryption.backups().fetch_exists_on_server().await?
        && !backups_switched_off(client).await?
    {
        encryption.recovery().enable_backup().await?;
    }
    Ok(())
}

/// The key that the account's secrets lie under now, asked of the server.
async fn recovery(client: &Client) -> Result<Option<String>> {
    Ok(client
        .account()
        .fetch_account_data(GlobalAccountDataEventType::SecretStorageDefaultKey)
        .await?
        .and_then(|raw| raw.get_field::<String>("key").ok().flatten())
        .filter(|key| !key.is_empty()))
}

/// The version of the account's backup now, asked of the server.
async fn backup(client: &Client) -> Result<Option<String>> {
    match client
        .send(get_latest_backup_info::v3::Request::new())
        .await
    {
        Ok(latest) => Ok(Some(latest.version)),
        Err(e) if e.client_api_error_kind() == Some(&ErrorKind::NotFound) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Whether the account's backups were switched off on purpose (`m.key_backup`, or its
/// older unstable form), in which case the SDK makes none by itself.
async fn backups_switched_off(client: &Client) -> Result<bool> {
    let account = client.account();
    if let Some(stable) = account
        .fetch_account_data(GlobalAccountDataEventType::from("m.key_backup"))
        .await?
    {
        return Ok(stable.get_field::<bool>("enabled").ok().flatten() == Some(false));
    }
    let unstable = account
        .fetch_account_data(GlobalAccountDataEventType::from(
            "m.org.matrix.custom.backup_disabled",
        ))
        .await?;
    Ok(unstable
        .and_then(|raw| raw.get_field::<bool>("disabled").ok().flatten())
        .unwrap_or(false))
}
