//! Another app on the account, made of the SDK's own client: what a device of smaltino
//! meets when the account's other device runs an app that begins the comparison of emoji
//! itself. A module of its own, beside `common`: its sync needs the `recursion_limit` that
//! only some of the test files set.

use std::time::Duration;

use futures_util::StreamExt;
use matrix_sdk::{
    encryption::verification::{SasVerification, VerificationRequestState},
    ruma::events::key::verification::{
        VerificationMethod, request::ToDeviceKeyVerificationRequestEvent,
    },
};
use tokio::sync::watch;

/// How long the other app's sync waits for something new before it asks again.
const LONG_POLL: Duration = Duration::from_secs(3);

/// A device of another app, signed in as the account's first device and so its verified
/// one, under a device ID of the test's choosing. What it does with a request to verify is
/// what the SDK's own controller for apps does, plus one thing some apps do: it accepts,
/// and then begins the comparison itself, at once or after `pause` (an app takes a moment
/// to get from the one to the other), without waiting for the device that asked to begin
/// it. The comparison it is in comes out of the returned channel, the latest one last: its
/// own, or the asking device's if that is the one that stands.
///
/// It has synced once when this returns, as an app that has been running for a while has.
/// Its sync is the SDK's plain one (`/v3/sync`): the SDK looks up the account's devices
/// right before the first sync, and that first answer, which follows nothing, tells of no
/// changed devices; unlike a sliding sync that starts afresh, the SDK does not look them up
/// again after it. A new device whose keys reach the server between the two is never heard
/// of, and the app drops its every request. The new device signed in at the moment this
/// returned while that first sync was still to come, and now and then it fell in between:
/// "the other app never took up the request" after ten requests in the nightly soak against
/// asaroton (2026-11-17, -20 and -21). With the first sync held at the lab proxy until the
/// new device's keys were up, the app had not heard of it 45 seconds later, against
/// asaroton and Synapse alike (2026-12-01).
///
/// Its long poll ends after [`LONG_POLL`], not the SDK's thirty seconds: the lab's Synapse,
/// busy with the whole lab program, now and then does not wake a waiting `/v3/sync` for a
/// message to the device. The other app's sync went on waiting for the thirty seconds while
/// the device that asked had accepted the comparison a second after the other app began it,
/// and the test's thirty seconds for the emoji ran out ("last seen: Starting", 2026-12-19).
pub async fn another_app(
    lab: &str,
    name: &str,
    password: &str,
    device_id: &str,
    pause: Duration,
) -> (matrix_sdk::Client, watch::Receiver<Option<SasVerification>>) {
    let app = matrix_sdk::Client::builder()
        .homeserver_url(lab)
        .with_encryption_settings(matrix_sdk::encryption::EncryptionSettings {
            auto_enable_cross_signing: true,
            ..Default::default()
        })
        .build()
        .await
        .unwrap();
    app.matrix_auth()
        .login_username(name, password)
        .device_id(device_id)
        .initial_device_display_name("another app")
        .send()
        .await
        .unwrap();
    app.encryption().wait_for_e2ee_initialization_tasks().await;
    let (comparing, compared) = watch::channel(None);
    app.add_event_handler(
        move |event: ToDeviceKeyVerificationRequestEvent, app: matrix_sdk::Client| {
            let comparing = comparing.clone();
            async move {
                let asked = app
                    .encryption()
                    .get_verification_request(&event.sender, &event.content.transaction_id)
                    .await;
                let Some(request) = asked else { return };
                let mut changes = Box::pin(request.changes());
                tokio::spawn(async move {
                    while let Some(state) = changes.next().await {
                        if let VerificationRequestState::Transitioned { verification } = state
                            && let Some(sas) = verification.sas()
                        {
                            // Nothing to accept when the start is this device's own.
                            let _ = sas.accept().await;
                            comparing.send_replace(Some(sas));
                        }
                    }
                });
                if request
                    .accept_with_methods(vec![VerificationMethod::SasV1])
                    .await
                    .is_ok()
                {
                    tokio::time::sleep(pause).await;
                    let _ = request.start_sas().await;
                }
            }
        },
    );
    let settings = || matrix_sdk::config::SyncSettings::default().timeout(LONG_POLL);
    app.sync_once(settings()).await.unwrap();
    let syncing = app.clone();
    tokio::spawn(async move {
        let _ = syncing.sync(settings()).await;
    });
    (app, compared)
}
