//! Trust and history: whether this device is vouched for by its owner, and whether the keys
//! to old messages are safe on the server under a recovery key.

use futures_util::{Stream, StreamExt, future::ready, pin_mut, stream};
use std::{collections::BTreeMap, sync::atomic::Ordering, time::Duration};

use matrix_sdk::{
    Client, EncryptionState, RoomState,
    encryption::{
        CrossSigningResetAuthType, Encryption, VerificationState,
        backups::BackupState,
        recovery::{IdentityResetHandle, RecoveryError, RecoveryState},
        secret_storage::SecretStorageError,
    },
    ruma::{
        api::client::{
            keys::get_keys,
            uiaa::{AuthData, MatrixUserIdentifier, UserIdentifier},
        },
        events::GlobalAccountDataEventType,
        serde::Raw,
        time::Instant,
    },
    sleep::sleep,
    timeout::timeout,
};
use serde::Serialize;

use crate::{
    App, Callback, Error, IdentityReplaced, Result, Subscription, app::while_leaving, replaced,
};

/// How often, and how far apart, `recover` looks for this device's keys on the server
/// before it goes ahead without them.
const OWN_KEYS_CHECKS: u32 = 40;
const OWN_KEYS_INTERVAL: Duration = Duration::from_millis(250);

/// How long the device that has just made the account's identity may take to be vouched for by
/// it before it is said not to be.
const OWN_IDENTITY_SIGNS: Duration = Duration::from_secs(10);

/// Whether the user's own identity has vouched for this device. Other people's clients show
/// messages from a device that is not verified with a warning.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceTrust {
    /// Not known yet; it is right after signing in.
    Unknown,
    Verified,
    Unverified,
}

/// Whether the account's secrets (its identity and the key to the message backup) are stored
/// on the server under a recovery key.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryStatus {
    Unknown,
    /// There is a recovery key and this device holds everything it protects.
    Enabled,
    /// The account has no recovery key: losing all devices loses the message history.
    Disabled,
    /// There is a recovery key, but this device has not been given the secrets yet. Entering
    /// the key, or verifying with another device, fixes that.
    Incomplete,
}

/// The state behind every "is my account safe" prompt.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Security {
    pub device: DeviceTrust,
    pub recovery: RecoveryStatus,
    /// Whether message keys are being saved to the server-side backup from this device.
    pub backing_up: bool,
    /// Where this device was confirmed, and the account's identity was replaced on another one
    /// after that: what is known of it, for the user to say whether that was them. `device` is
    /// unverified then, whatever the new identity vouches for. Gone once this device is
    /// confirmed again.
    pub replaced: Option<IdentityReplaced>,
    /// For a device that is not verified: whether the account has another one that could confirm
    /// it, which is one its identity vouches for. `None` where that is not known (yet), and for
    /// a device that needs no confirming. With `recovery` disabled and none of these, nothing
    /// can confirm this device.
    pub other_device: Option<bool>,
}

fn read(encryption: &Encryption) -> Security {
    Security {
        device: match encryption.verification_state().get() {
            VerificationState::Unknown => DeviceTrust::Unknown,
            VerificationState::Verified => DeviceTrust::Verified,
            VerificationState::Unverified => DeviceTrust::Unverified,
        },
        recovery: match encryption.recovery().state() {
            RecoveryState::Unknown => RecoveryStatus::Unknown,
            RecoveryState::Enabled => RecoveryStatus::Enabled,
            RecoveryState::Disabled => RecoveryStatus::Disabled,
            RecoveryState::Incomplete => RecoveryStatus::Incomplete,
        },
        backing_up: matches!(
            encryption.backups().state(),
            BackupState::Enabled | BackupState::Downloading
        ),
        // (Both read from the store: `App::subscribe_security`.)
        replaced: None,
        other_device: None,
    }
}

/// Whether the account has another device that could confirm this one ([`Security::other_device`]),
/// as this device has them: nothing is asked of the server, which may be out of reach.
async fn other_device(client: &Client) -> Option<bool> {
    let encryption = client.encryption();
    let own = client.user_id()?;
    // (Without the identity, nothing has been heard of the account's devices yet either.)
    encryption.get_user_identity(own).await.ok()??;
    let devices = encryption.get_user_devices(own).await.ok()?;
    let found = devices.devices().any(|device| {
        Some(device.device_id()) != client.device_id()
            && device.is_cross_signed_by_owner()
            && device.curve25519_key().is_some()
            && !device.is_dehydrated()
    });
    Some(found)
}

/// Tells whenever a device of the account itself comes, changes or goes.
async fn news_of_own_devices(client: &Client) -> impl Stream<Item = ()> + use<> {
    let own = client.user_id().map(ToOwned::to_owned);
    let news = client.encryption().devices_stream().await;
    if let Err(e) = &news {
        tracing::warn!("no news of the account's devices: {e}");
    }
    stream::iter(news.ok()).flatten().filter_map(move |news| {
        let ours = own
            .as_ref()
            .is_some_and(|own| news.new.contains_key(own) || news.changed.contains_key(own));
        ready(ours.then_some(()))
    })
}

/// Whether this device holds the keys the account's identity vouches with.
async fn holds_identity(encryption: &Encryption) -> bool {
    encryption
        .cross_signing_status()
        .await
        .is_some_and(|keys| keys.has_self_signing)
}

/// What signing this device out would cost, which decides what the user is asked first
/// ([`App::sign_out_risk`]). Element and Element X ask the same.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignOutRisk {
    /// Nothing: no conversation of the account is encrypted, so nothing is readable with
    /// this device's keys alone.
    NothingEncrypted,
    /// The account has a recovery key, and a device signed in later reads the encrypted
    /// messages with it: the user is asked whether they have it.
    KeyNeeded,
    /// No recovery key, but another device of the account can read the encrypted messages:
    /// from here on they are readable there only.
    OtherDevices,
    /// No recovery key and no other device: the encrypted messages are lost for good.
    LastDevice,
}

/// What a reset of the account's identity waits for before it can be done.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IdentityReset {
    /// Nothing: it is done.
    Done,
    /// The account's password, handed to [`App::confirm_identity_reset`].
    Password,
    /// An approval at the server's own page, at `url` (servers that sign in there);
    /// [`App::confirm_identity_reset`] then waits for it, two minutes at most.
    Approval { url: String },
}

/// A reset of the identity that waits for the password or an approval.
#[derive(Debug)]
pub(crate) struct WaitingReset {
    handle: IdentityResetHandle,
    /// The account's master key when the reset began (`None`: it had none), to tell
    /// afterwards whether the server took the new one.
    master_before: Option<String>,
}

impl App {
    /// Reports the security state now and on every change.
    ///
    /// An account's first device makes the identity and signs itself with it, and hears of its
    /// own signature when it next asks for the account's keys. In between, for a moment or for
    /// seconds on a slow line, the SDK calls it unverified, and the apps would ask its user to
    /// confirm it: with what, on a first device? So a device of which nothing is known yet,
    /// and that holds the identity's own keys, stays unknown until its signature is there; or
    /// until that has taken [`OWN_IDENTITY_SIGNS`], for one whose signature never got there.
    ///
    /// Whether the account's identity was replaced since this device was confirmed is in the
    /// store, and takes a moment to look up: until then a device that nothing vouches for is
    /// `Unknown`, so that nobody is asked to confirm it before it is known what to say of it.
    pub fn subscribe_security(&self, on_change: Callback<Security>) -> Subscription {
        let client = self.client.clone();
        let encryption = client.encryption();
        let mut last = read(&encryption);
        if last.device == DeviceTrust::Unverified {
            last.device = DeviceTrust::Unknown;
        }
        on_change(last.clone());
        let changes = stream::select(
            stream::select(
                encryption.verification_state().map(|_| ()),
                encryption.recovery().state_stream().map(|_| ()),
            ),
            encryption.backups().state_stream().map(|_| ()),
        );
        Subscription::spawn(async move {
            // (The identity itself too: confirmed here, it is no longer in question, before
            // anything else changes.)
            let changes = stream::select(changes, replaced::news_of_the_identity(&client).await);
            let changes = stream::select(changes, news_of_own_devices(&client).await);
            pin_mut!(changes);
            let mut looked_before = false;
            let mut signing_since = None;
            loop {
                let mut now = read(&encryption);
                now.replaced = match replaced::look(&client, looked_before).await {
                    Ok(replaced) => replaced,
                    // (The stores closed for a pause, say.)
                    Err(e) => {
                        tracing::warn!("could not look at the account's identity: {e}");
                        last.replaced.clone()
                    }
                };
                looked_before = true;
                let mut signs_within = None;
                if now.replaced.is_some() {
                    // The new identity can vouch for this device without being asked to, and
                    // that says nothing while nobody here has said the identity is theirs.
                    now.device = DeviceTrust::Unverified;
                } else if now.device == DeviceTrust::Unverified
                    && last.device == DeviceTrust::Unknown
                    && holds_identity(&encryption).await
                {
                    let since = *signing_since.get_or_insert_with(Instant::now);
                    signs_within = OWN_IDENTITY_SIGNS.checked_sub(since.elapsed());
                    if signs_within.is_some() {
                        now.device = DeviceTrust::Unknown;
                    }
                }
                if now.device == DeviceTrust::Unverified {
                    now.other_device = other_device(&client).await;
                }
                if now != last {
                    last = now.clone();
                    on_change(now);
                }
                let more = match signs_within {
                    // (Its time is up: looked at once more.)
                    Some(wait) => timeout(changes.next(), wait).await.unwrap_or(Some(())),
                    None => changes.next().await,
                };
                if more.is_none() {
                    return;
                }
            }
        })
    }

    /// Creates a recovery key and returns it, to be shown once and kept somewhere safe by the
    /// user. It puts the account's secrets on the server, encrypted with that key, and makes
    /// sure message keys are backed up. If the account already had a recovery key, this
    /// replaces it; that needs a device that holds the secrets, which a verified one does.
    pub async fn new_recovery_key(&self) -> Result<String> {
        let encryption = self.client.encryption();
        // Right after signing in the SDK is still creating the identity and the backup in
        // the background; asking in the middle of that fails with "a backup already exists".
        encryption.wait_for_e2ee_initialization_tasks().await;
        // So it does while a reset of the identity is being finished: once the new identity
        // is with the server, the SDK deletes the old backup, switches recovery off and makes
        // a new backup (#7551, in matrix-sdk 0.21: before it, the first two came before the
        // password). Since matrix-sdk 0.20 the device counts as verified as soon as the new
        // identity has signed it (#7325), before all that, and the apps offer a new recovery
        // key from then on (2026-12-01: the web's test of a reset, 6 times in 20). Where a
        // request failed in the middle of that, what was left undone is done first.
        self.finish_identity_reset().await?;
        let recovery = encryption.recovery();
        Ok(match recovery.state() {
            RecoveryState::Enabled => recovery.reset_key().await?,
            _ => recovery.enable().await?,
        })
    }

    /// Proves with the recovery key that this device belongs to the account: the device
    /// becomes verified and can read the message history from the backup. Fails with
    /// [`Error::RecoveryWithoutIdentity`] where the key is right but the account's identity
    /// did not come with it, so that nothing was proven.
    pub async fn recover(&self, recovery_key: &str) -> Result<()> {
        let encryption = self.client.encryption();
        // Recovering signs this device with the account's identity, and a server refuses
        // a signature for a device whose own keys it does not hold yet. In the first
        // moments after signing in they can still be on their way; the SDK does not wait
        // for them here, and does not notice the refusal either.
        self.wait_for_own_device_keys().await;
        // People paste keys with stray whitespace around them.
        encryption
            .recovery()
            .recover(recovery_key.trim())
            .await
            .map_err(|e| match e {
                RecoveryError::SecretStorage(
                    SecretStorageError::SecretStorageKey(_)
                    | SecretStorageError::MissingKeyInfo { .. },
                ) => Error::WrongRecoveryKey,
                other => other.into(),
            })?;
        // What proves this device's place in the account is the identity's master key, kept
        // on the server under the recovery key. Since matrix-sdk-crypto 0.20.1 the SDK trusts
        // the account's identity only once it found that key there, matching the identity
        // the server gives (GHSA-f7mj-mq4w-h54w; before, it trusted whatever identity the
        // server gave, key or not). A server that keeps the identity's keys back leaves the
        // key right and nothing proven, and the SDK says nothing of it: this says so.
        let own = self.client.user_id().ok_or(Error::NotSignedIn)?;
        let trusted = encryption
            .get_user_identity(own)
            .await
            .map_err(matrix_sdk::Error::from)?
            .is_some_and(|identity| identity.is_verified());
        if trusted {
            Ok(())
        } else {
            Err(Error::RecoveryWithoutIdentity)
        }
    }

    /// Says what signing this device out would cost (see [`SignOutRisk`]), for the question
    /// asked before it. A conversation whose encryption is not known yet counts as
    /// encrypted, as does an account whose recovery is not known yet as one without; and
    /// when the account's devices cannot be asked for, this one is taken to be the last.
    pub async fn sign_out_risk(&self) -> SignOutRisk {
        // (Only conversations that were read here: an invitation holds no messages yet.)
        let encrypted = self.client.rooms().iter().any(|room| {
            !matches!(room.state(), RoomState::Invited | RoomState::Knocked)
                && !matches!(room.encryption_state(), EncryptionState::NotEncrypted)
        });
        if !encrypted {
            return SignOutRisk::NothingEncrypted;
        }
        let encryption = self.client.encryption();
        // Right after signing in the SDK is still finding out whether there is recovery. It goes
        // on with that for a quarter of an hour where the server is gone: not waited for that long.
        let set_up = async {
            encryption.wait_for_e2ee_initialization_tasks().await;
            Ok(())
        };
        if while_leaving(set_up).await.is_err() {
            tracing::warn!(
                "encryption is still being set up; asking what signing out costs without it"
            );
        }
        match encryption.recovery().state() {
            // (Where this device has not been given the secrets yet, the key still opens
            // the backup on the next one.)
            RecoveryState::Enabled | RecoveryState::Incomplete => SignOutRisk::KeyNeeded,
            RecoveryState::Disabled | RecoveryState::Unknown => {
                // The devices that can read: those with keys, which the SDK holds.
                // (Asked on the way out: a server that is gone is not waited for long.)
                let recovery = encryption.recovery();
                match while_leaving(async { Ok(recovery.is_last_device().await?) }).await {
                    Ok(false) => SignOutRisk::OtherDevices,
                    Ok(true) => SignOutRisk::LastDevice,
                    Err(e) => {
                        tracing::warn!("could not ask for the account's devices: {e}");
                        SignOutRisk::LastDevice
                    }
                }
            }
        }
    }

    /// Says whether `recovery_key` is the account's recovery key, without using it: nothing
    /// changes on this device either way. For the user to be sure of their key before
    /// signing out. Fails only when the server cannot be asked.
    pub async fn check_recovery_key(&self, recovery_key: &str) -> Result<bool> {
        // People paste keys with stray whitespace around them.
        match self
            .client
            .encryption()
            .secret_storage()
            .open_secret_store(recovery_key.trim())
            .await
        {
            Ok(_) => Ok(true),
            // Not a key at all, not this one, or the account has none.
            Err(
                SecretStorageError::SecretStorageKey(_) | SecretStorageError::MissingKeyInfo { .. },
            ) => Ok(false),
            Err(e) => Err(RecoveryError::from(e).into()),
        }
    }

    /// Begins giving the account a new identity, for when nothing is left to prove the old
    /// one with: no other device of the account, no recovery key. A new identity is made,
    /// and this device is signed with it; what only the old identity could open is given up
    /// (the backup of message keys and the secrets kept on the server); other people are
    /// told the identity changed, and those who verified it are asked to verify again. The
    /// server may first want the account's password, or an approval at its own page: then
    /// [`App::confirm_identity_reset`] finishes it, and nothing is given up before (since
    /// matrix-org/matrix-rust-sdk#7551, in matrix-sdk 0.21). Afterwards there is no recovery
    /// key until a new one is made ([`App::new_recovery_key`]).
    ///
    /// Sync rests from here until the new keys are with the server: a query of the account's
    /// keys answered before then brings back the old identity, and the SDK takes that as a
    /// reset made elsewhere and drops the new private keys (matrix-sdk-crypto 0.19.1,
    /// `check_private_identity`; seen in the lab, where the device came out verified but
    /// unable to vouch for anything or to keep its secrets under a recovery key).
    ///
    /// A request that fails once the server has taken the new identity does not undo it;
    /// what the reset gives up of the old identity is then switched off here all the same,
    /// and only if that fails too is it an error ([`Error::IdentityResetUnfinished`]: the
    /// confirmation tried again, or a new recovery key, finishes it).
    pub async fn reset_identity(&self) -> Result<IdentityReset> {
        self.parental.check()?;
        self.cancel_identity_reset().await;
        let encryption = self.client.encryption();
        encryption.wait_for_e2ee_initialization_tasks().await;
        self.sync.stop().await;
        let master_before = self.own_master_key().await;
        let handle = match encryption.recovery().reset_identity().await {
            Ok(Some(handle)) => handle,
            // (Taken at once: the server wanted nothing to allow it.)
            Ok(None) => {
                self.sync_back().await;
                return Ok(IdentityReset::Done);
            }
            Err(error) => {
                let after = if self.taken_since(master_before.as_deref()).await {
                    self.finish_after(&error).await
                } else {
                    Err(error.into())
                };
                self.sync_back().await;
                after?;
                return Ok(IdentityReset::Done);
            }
        };
        let waits = match handle.auth_type() {
            CrossSigningResetAuthType::Uiaa(_) => IdentityReset::Password,
            CrossSigningResetAuthType::OAuth(info) => IdentityReset::Approval {
                url: info.approval_url.to_string(),
            },
        };
        // (In the browser the handle is not `Send`: everything there runs on one thread.)
        #[allow(clippy::arc_with_non_send_sync)]
        let waiting = std::sync::Arc::new(WaitingReset {
            handle,
            master_before,
        });
        *self.identity_reset.lock().expect("identity reset") = Some(waiting);
        Ok(waits)
    }

    /// Finishes a reset of the identity that waited: with the account's password, or,
    /// without one, once it was approved at the server's page; only then are the old backup
    /// and recovery given up, and sync goes on again. Anything that goes wrong before the
    /// server takes the new identity (a wrong password, no approval within two minutes)
    /// leaves the reset waiting, to be tried again or given up
    /// ([`App::cancel_identity_reset`]). What goes wrong after that is as in
    /// [`App::reset_identity`]: sync goes on all the same, and this, called again, finishes
    /// what is left.
    pub async fn confirm_identity_reset(&self, password: Option<String>) -> Result<()> {
        let waiting = self.identity_reset.lock().expect("identity reset").clone();
        let Some(waiting) = waiting else {
            if self.identity_reset_unfinished.load(Ordering::SeqCst) {
                return self.finish_identity_reset().await;
            }
            return Err(Error::NoIdentityReset);
        };
        let handle = &waiting.handle;
        let auth = match (handle.auth_type(), password) {
            (CrossSigningResetAuthType::Uiaa(asked), Some(password)) => {
                let own = self.client.user_id().ok_or(Error::NotSignedIn)?;
                asked.as_password_auth_data(
                    UserIdentifier::Matrix(MatrixUserIdentifier::new(own.to_string())),
                    password,
                )
            }
            // Without a password: whatever was done for the session elsewhere. (matrix-sdk
            // 0.20 takes no reset without some proof; the server asks again if there is none,
            // as it did when this went without.)
            (CrossSigningResetAuthType::Uiaa(asked), None) => {
                AuthData::fallback_acknowledgement(asked.session().to_owned())
            }
            // Approved at the server's page: the session of that approval.
            (CrossSigningResetAuthType::OAuth(info), _) => info.as_auth_data(),
        };
        let finishing = self.identity_reset_finishing.lock().await;
        let reset = handle.reset(auth).await;
        drop(finishing);
        let error = match reset {
            Ok(()) => {
                self.identity_reset.lock().expect("identity reset").take();
                self.sync_back().await;
                return Ok(());
            }
            Err(error) => error,
        };
        // Taken by the server, and then a request failed. The handle would not do the rest
        // (called again it says it is done), so the reset waits no more.
        if self.taken_since(waiting.master_before.as_deref()).await {
            self.identity_reset.lock().expect("identity reset").take();
            let after = self.finish_after(&error).await;
            self.sync_back().await;
            return after;
        }
        match error {
            // Asked again, or refused: the password was not the right one.
            RecoveryError::Sdk(e)
                if matches!(handle.auth_type(), CrossSigningResetAuthType::Uiaa(_))
                    && (e.as_uiaa_response().is_some()
                        || e.as_client_api_error()
                            .is_some_and(|api| api.status_code.as_u16() == 403)) =>
            {
                Err(Error::WrongPassword)
            }
            e => Err(e.into()),
        }
    }

    /// Gives up a reset of the identity that waited, and sync goes on again. Until the server
    /// has allowed it nothing has changed: the old identity, its backup and the recovery key
    /// stay as they were. One that the server took but that failed after it cannot be given
    /// up: what is left of it is finished instead, as far as the server lets it now.
    pub async fn cancel_identity_reset(&self) {
        let waiting = self.identity_reset.lock().expect("identity reset").take();
        if let Some(waiting) = waiting {
            waiting.handle.cancel().await;
            self.sync_back().await;
        }
        if self.identity_reset_unfinished.load(Ordering::SeqCst)
            && let Err(e) = self.finish_identity_reset().await
        {
            tracing::warn!("{}", e.message());
        }
    }

    /// Whether the server has taken a new identity since the account's master key was
    /// `before`.
    async fn taken_since(&self, before: Option<&str>) -> bool {
        self.own_master_key()
            .await
            .is_some_and(|now| Some(now.as_str()) != before)
    }

    /// After a reset of the identity that the server took failed in what comes after it:
    /// that done here.
    async fn finish_after(&self, error: &RecoveryError) -> Result<()> {
        tracing::warn!("the server took the new identity, and then the reset failed: {error}");
        self.identity_reset_unfinished.store(true, Ordering::SeqCst);
        self.finish_identity_reset().await
    }

    /// Switches off what a reset of the identity that the server took gives up of the old
    /// identity, where a request failed before the SDK had done it; nothing where none did.
    /// A new recovery key waits for it, as for the reset itself.
    async fn finish_identity_reset(&self) -> Result<()> {
        let _finishing = self.identity_reset_finishing.lock().await;
        if !self.identity_reset_unfinished.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.give_up_old_recovery()
            .await
            .map_err(|e| Error::IdentityResetUnfinished(Box::new(e)))?;
        self.identity_reset_unfinished
            .store(false, Ordering::SeqCst);
        Ok(())
    }

    /// What `IdentityResetHandle::reset` does once the server has taken the new identity
    /// (in `CrossSigningResetHandle::auth` from the upload on, then in
    /// `Recovery::reset_backup_and_recovery`, which the SDK keeps to itself), each part again
    /// as it may be the one that failed: this device signed with the new identity, the old
    /// recovery switched off and the old backup deleted, and a new backup made where the SDK
    /// makes one by itself.
    async fn give_up_old_recovery(&self) -> Result<()> {
        let encryption = self.client.encryption();
        if let Some(device) = encryption.get_own_device().await?
            && !device.is_cross_signed_by_owner()
        {
            device.verify().await?;
        }
        // (Account data cannot be deleted: the SDK writes it empty.) Before the backup goes,
        // since that makes the SDK work out anew whether there is recovery, and nothing else
        // here does.
        self.client
            .account()
            .set_account_data_raw(
                GlobalAccountDataEventType::SecretStorageDefaultKey,
                Raw::new(&serde_json::json!({}))?.cast_unchecked(),
            )
            .await?;
        encryption.backups().disable_and_delete().await?;
        if !encryption.backups().fetch_exists_on_server().await?
            && !self.backups_switched_off().await?
        {
            encryption.recovery().enable_backup().await?;
        }
        Ok(())
    }

    /// Whether the account's backups were switched off on purpose (`m.key_backup`, or its
    /// older unstable form), in which case the SDK makes none by itself.
    async fn backups_switched_off(&self) -> Result<bool> {
        let account = self.client.account();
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

    /// The public part of the account's master key as the server has it, or, when the server
    /// cannot be asked, as this device last heard of it; `None` without one.
    async fn own_master_key(&self) -> Option<String> {
        let user = self.client.user_id()?;
        let mut request = get_keys::v3::Request::new();
        request.device_keys.insert(user.to_owned(), Vec::new());
        match self.client.send(request).await {
            Ok(response) => response.master_keys.get(user).and_then(|key| {
                key.get_field::<BTreeMap<String, String>>("keys")
                    .ok()
                    .flatten()?
                    .into_values()
                    .next()
            }),
            Err(e) => {
                tracing::warn!("could not ask for the account's keys: {e}");
                let own = self.client.encryption().get_user_identity(user).await;
                own.ok()
                    .flatten()?
                    .master_key()
                    .get_first_key()
                    .map(|key| key.to_base64())
            }
        }
    }

    /// Returns once the server lists this device's keys, or after a few seconds without.
    async fn wait_for_own_device_keys(&self) {
        let (Some(user), Some(device)) = (self.client.user_id(), self.client.device_id()) else {
            return;
        };
        for _ in 0..OWN_KEYS_CHECKS {
            let mut request = get_keys::v3::Request::new();
            request.device_keys.insert(user.to_owned(), Vec::new());
            let listed = self.client.send(request).await.is_ok_and(|response| {
                response
                    .device_keys
                    .get(user)
                    .is_some_and(|devices| devices.contains_key(device))
            });
            if listed {
                return;
            }
            sleep(OWN_KEYS_INTERVAL).await;
        }
        tracing::warn!("this device's keys have not reached the server yet");
    }
}
