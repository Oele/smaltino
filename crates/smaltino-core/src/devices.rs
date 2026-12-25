use std::{sync::Arc, time::Duration};

use futures_util::{StreamExt, pin_mut, stream};
use matrix_sdk::{
    Client,
    ruma::{
        OwnedDeviceId,
        api::client::{
            device::get_device,
            uiaa::{AuthData, MatrixUserIdentifier, Password, UserIdentifier},
        },
        events::key::verification::VerificationMethod,
    },
    sleep::sleep,
};
use serde::Serialize;
use tokio::sync::Notify;

use crate::{
    App, Callback, DeviceTrust, Error, Result, Subscription, Verification,
    replaced::news_of_the_identity,
};

/// How often the list of devices is fetched again while someone is looking at it. A device
/// that appears or is verified is noticed at once; one that is signed out elsewhere is not
/// reported by anything, so the list has to be read again to see that it is gone.
const REFRESH: Duration = Duration::from_secs(30);

/// While a listed device has no keys here: how long after each asking they are asked for
/// again, before the asking falls back to once per [`REFRESH`].
const ASK_AGAIN: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];

/// Where the store keeps that this device was given its name ([`App::name_device`]).
const NAMED_KEY: &[u8] = b"smaltino.device_named";

/// What a device of Smaltino is called where nobody chose its name: the name the app gives of
/// itself when it signs in at a server's own page, which the server then calls the device by
/// (`oauth.rs`, `qrlogin.rs`), and the one that every browser gave until 25 December 2026.
const NOBODYS_NAMES: [&str; 2] = ["Smaltino", "Smaltino web"];

/// One sign-in to the account: a phone, a browser, a desktop program.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Device {
    pub id: String,
    /// What the device called itself when it signed in, unless it was renamed.
    pub name: Option<String>,
    /// Whether this is the device the list is shown on.
    pub is_current: bool,
    /// Whether the account's identity vouches for the device. `Unknown` for a device that
    /// has published no keys, which therefore takes no part in encrypted conversations.
    pub trust: DeviceTrust,
    /// When the server last heard from it, in milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub last_seen: Option<u64>,
}

/// Wakes the lists of devices that are being shown when this device changed something
/// about them itself.
pub(crate) type DevicesChanged = Arc<Notify>;

/// The account's devices as the server lists them, each with what this device's keys say
/// about it: this one first, then whichever was heard from last.
///
/// Where the account's identity was replaced on another device, and nobody has said here that
/// this was the user (`replaced.rs`), none counts as verified: it is the new identity that
/// vouches for them, first of all for the device it was made on.
async fn list(client: &Client) -> Result<Vec<Device>> {
    let own_user = client.user_id().ok_or(Error::NotSignedIn)?;
    let current = client.device_id();
    let encryption = client.encryption();
    let keys = encryption.get_user_devices(own_user).await?;
    let replaced = encryption
        .get_user_identity(own_user)
        .await?
        .is_some_and(|identity| identity.has_verification_violation());
    let mut devices: Vec<Device> = client
        .devices()
        .await?
        .devices
        .into_iter()
        .map(|device| Device {
            trust: match keys.get(&device.device_id) {
                Some(keys) if keys.is_cross_signed_by_owner() && !replaced => DeviceTrust::Verified,
                Some(_) => DeviceTrust::Unverified,
                None => DeviceTrust::Unknown,
            },
            is_current: Some(&*device.device_id) == current,
            last_seen: device.last_seen_ts.map(|ts| ts.0.into()),
            name: device.display_name.filter(|name| !name.is_empty()),
            id: device.device_id.to_string(),
        })
        .collect();
    devices.sort_by_key(|d| (!d.is_current, std::cmp::Reverse(d.last_seen), d.id.clone()));
    Ok(devices)
}

/// Asks the server for the keys of the account's devices; what comes is stored by the SDK.
async fn ask_for_keys(client: &Client) {
    if let Some(own_user) = client.user_id()
        && let Err(e) = client.encryption().request_user_identity(own_user).await
    {
        tracing::warn!("could not ask for the account's device keys: {e}");
    }
}

impl App {
    /// Calls `on_update` with the account's devices, this one first, now and whenever one
    /// appears, is verified, or (within half a minute) is gone.
    pub fn subscribe_devices(&self, on_update: Callback<Vec<Device>>) -> Subscription {
        let client = self.client.clone();
        let changed_here = self.devices_changed.clone();
        Subscription::spawn(async move {
            // What the SDK learns about devices as it happens; without it the list is
            // still read again every so often.
            let updates = client.encryption().devices_stream().await;
            if let Err(e) = &updates {
                tracing::warn!("no news of devices: {e}");
            }
            let updates = stream::iter(updates.ok()).flatten().map(|_| ());
            // (And about the identity that vouches for them.)
            let updates = stream::select(updates, news_of_the_identity(&client).await);
            pin_mut!(updates);
            let mut news_left = true;
            let mut last = None;
            // How often the keys were asked for since a device without any was first seen.
            let mut asked = 0;
            loop {
                let mut keys_missing = false;
                match list(&client).await {
                    Ok(devices) => {
                        keys_missing = devices.iter().any(|d| d.trust == DeviceTrust::Unknown);
                        if last.as_ref() != Some(&devices) {
                            last = Some(devices.clone());
                            on_update(devices);
                        }
                    }
                    Err(e) => tracing::warn!("could not list the account's devices: {e}"),
                }
                // The server lists a device whose keys this one does not have. It may have
                // none; it may be a sign-in so new that its keys are not uploaded yet; or
                // sync never said that the account's devices changed (seen against Synapse
                // under load: a new sign-in stayed "unknown"). So ask: at once, a few
                // times more over a quarter of a minute, and after that whenever the list
                // is read again by the clock. Keys that come are reported by the stream
                // above, which has the list read anew.
                if !keys_missing {
                    asked = 0;
                } else if asked == 0 {
                    ask_for_keys(&client).await;
                    asked = 1;
                    continue;
                }
                let again = keys_missing
                    .then(|| ASK_AGAIN.get(asked - 1).copied())
                    .flatten();
                tokio::select! {
                    update = updates.next(), if news_left => news_left = update.is_some(),
                    () = changed_here.notified() => {}
                    () = sleep(again.unwrap_or(REFRESH)), if again.is_some() => {
                        ask_for_keys(&client).await;
                        asked += 1;
                    }
                    () = sleep(REFRESH) => {
                        if keys_missing {
                            ask_for_keys(&client).await;
                        }
                    }
                }
            }
        })
    }

    /// Has the server call this device `name`, so that the account's devices can be told apart:
    /// one that signs in with a password says its name with that, but one that signs in at the
    /// server's own page, or by a QR code, has no way to, and is called what the server makes
    /// of it. To be asked each time the app has its client: it is done once for a device, and
    /// again at the next start where it did not succeed.
    ///
    /// What somebody renamed the device to is left as it is: for a device that has not just
    /// signed in (`new`), only a name that nobody chose is replaced.
    pub async fn name_device(&self, name: &str, new: bool) {
        if let Err(e) = self.named(name, new).await {
            tracing::warn!("this device could not be given its name: {e}");
        }
    }

    async fn named(&self, name: &str, new: bool) -> Result<()> {
        let store = self.client.state_store();
        let named = store.get_custom_value(NAMED_KEY).await;
        if named.map_err(matrix_sdk::Error::from)?.is_some() {
            return Ok(());
        }
        let device = self.client.device_id().ok_or(Error::NotSignedIn)?;
        let now = self
            .client
            .send(get_device::v3::Request::new(device.to_owned()))
            .await?
            .device
            .display_name
            .unwrap_or_default();
        if now != name && (new || now.is_empty() || NOBODYS_NAMES.contains(&now.as_str())) {
            self.client.rename_device(device, name).await?;
            self.devices_changed.notify_waiters();
        }
        let kept = store.set_custom_value(NAMED_KEY, vec![1]).await;
        kept.map_err(matrix_sdk::Error::from)?;
        Ok(())
    }

    /// Offers to compare emoji with one of the account's other devices. This is how a
    /// device that is already verified vouches for a new sign-in; the flow from here on is
    /// the one [`App::subscribe_verification`] reports.
    pub async fn request_verification_of(&self, device_id: &str) -> Result<()> {
        let own_user = self.client.user_id().ok_or(Error::NotSignedIn)?;
        let device = self
            .client
            .encryption()
            .get_device(own_user, device_id.into())
            .await
            .map_err(matrix_sdk::Error::from)?
            .ok_or_else(|| Error::UnknownDevice(device_id.to_owned()))?;
        self.end_verification().await;
        let request = device
            .request_verification_with_methods(vec![VerificationMethod::SasV1])
            .await?;
        self.verifier
            .begin(request, None, Verification::self_waiting(&self.client));
        Ok(())
    }

    /// Signs other devices of the account out, all at once. The server asks for the
    /// account's password to allow that.
    pub async fn sign_out_devices(&self, device_ids: &[String], password: &str) -> Result<()> {
        let own_user = self.client.user_id().ok_or(Error::NotSignedIn)?;
        let devices: Vec<OwnedDeviceId> = device_ids
            .iter()
            .map(|id| OwnedDeviceId::from(id.as_str()))
            .collect();
        if devices.is_empty() {
            return Ok(());
        }
        // The first attempt is answered with what the server wants to see; the second
        // brings it.
        let Err(asked) = self.client.delete_devices(&devices, None).await else {
            self.devices_changed.notify_waiters();
            return Ok(());
        };
        let Some(wanted) = asked.as_uiaa_response() else {
            return Err(asked.into());
        };
        let mut proof = Password::new(
            UserIdentifier::Matrix(MatrixUserIdentifier::new(own_user.to_string())),
            password.to_owned(),
        );
        proof.session.clone_from(&wanted.session);
        match self
            .client
            .delete_devices(&devices, Some(AuthData::Password(proof)))
            .await
        {
            Ok(_) => {
                self.devices_changed.notify_waiters();
                Ok(())
            }
            // Asked again, or refused: the password was not the right one.
            Err(e)
                if e.as_uiaa_response().is_some()
                    || e.as_client_api_error()
                        .is_some_and(|api| api.status_code.as_u16() == 403) =>
            {
                Err(Error::WrongPassword)
            }
            Err(e) => Err(e.into()),
        }
    }
}
