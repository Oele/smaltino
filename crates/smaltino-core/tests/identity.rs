//! The account's identity made anew on another device (`src/replaced.rs`): what a device that
//! was confirmed before says of it, and that signing in never does it unasked.
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set, and need `python3`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use smaltino_core::{
    App, Device, DeviceTrust, IdentityReplaced, IdentityReset, RecoveryStatus, RoomListHandle,
    Security, StoreConfig, Subscription,
};
use tokio::sync::watch;

mod common;
use common::{
    Proxy, channel, collecting, is_trusted, lab_url, register, security, sign_in, syncing, token,
    wait_for,
};

const PASSWORD: &str = "identity-secret-1";

fn store_in(dir: &tempfile::TempDir) -> StoreConfig {
    StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    }
}

type States = watch::Receiver<Vec<Security>>;

/// Everything `app` says of the account's safety, in order.
fn all_states(app: &App) -> (Subscription, States) {
    let (on_change, states) = collecting::<Security>();
    (app.subscribe_security(on_change), states)
}

/// Waits for the latest state to be one that `check` finds something in.
async fn until<R>(
    states: &mut States,
    what: &str,
    mut check: impl FnMut(&Security) -> Option<R>,
) -> R {
    wait_for(states, what, |all| all.last().and_then(&mut check)).await
}

/// Waits for a device to have been asked for its recovery key: unverified, and recovery there.
async fn unconfirmed(states: &mut States, what: &str) {
    until(states, what, |s| {
        (s.device == DeviceTrust::Unverified && s.recovery == RecoveryStatus::Incomplete)
            .then_some(())
    })
    .await;
}

fn is_verified(security: &Security) -> Option<()> {
    (security.device == DeviceTrust::Verified && security.replaced.is_none()).then_some(())
}

/// Closed as an app is, its store left for the next start.
async fn put_away(app: App, rooms: RoomListHandle) -> smaltino_core::Session {
    let session = app.session().clone();
    drop(rooms);
    app.put_away().await.unwrap();
    drop(app);
    session
}

async fn started_again(session: smaltino_core::Session) -> (App, RoomListHandle) {
    let app = App::restore(session, None).await.unwrap();
    let rooms = app.subscribe_rooms(Box::new(|_| ()));
    (app, rooms)
}

/// Gives the account a new identity on `app`, and a recovery key to go with it.
async fn start_over(app: &App) -> String {
    match app.reset_identity().await.unwrap() {
        IdentityReset::Done => {}
        IdentityReset::Password => app
            .confirm_identity_reset(Some(PASSWORD.to_owned()))
            .await
            .unwrap(),
        IdentityReset::Approval { url } => panic!("approval asked at {url}"),
    }
    app.new_recovery_key().await.unwrap()
}

/// Puts the signature of `app`'s device on the account's identity, as the device that makes one
/// does, and as an app may where it is confirmed with it (this one does not).
async fn signs_the_identity(app: &App) {
    let encryption = app.client().encryption();
    let own = app.client().user_id().unwrap().to_owned();
    let identity = encryption.get_user_identity(&own).await.unwrap().unwrap();
    identity.verify().await.unwrap();
}

fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    now.as_millis().try_into().unwrap()
}

/// The key of the account's identity, as the server gives it to `app`'s own account, asked
/// directly.
async fn identity_on_server(lab: &str, app: &App) -> String {
    let answer: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/keys/query"))
        .bearer_auth(token(app))
        .json(&json!({ "device_keys": { app.user_id(): [] } }))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    answer["master_keys"][app.user_id()]["keys"]
        .as_object()
        .and_then(|keys| keys.values().next()?.as_str())
        .unwrap_or_else(|| panic!("no identity: {answer}"))
        .to_owned()
}

/// A device that was confirmed is told that the account's identity was replaced, and on which
/// device; still so after a restart, with the same words from the first; and no longer once it
/// is confirmed again. The device it was done on, and one signed in after it, are told nothing.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_confirmed_device_is_told_that_the_identity_was_replaced_and_where() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("ida{}", common::run());
    register(&lab, &name, PASSWORD).await;

    let (laptop, laptop_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (laptop_sub, mut on_laptop) = all_states(&laptop);
    until(&mut on_laptop, "the laptop confirmed", is_verified).await;
    laptop.new_recovery_key().await.unwrap();

    // Another device, which has neither that key nor the laptop, starts over.
    let (browser, _browser_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (_browser_sub, mut in_browser) = all_states(&browser);
    unconfirmed(&mut in_browser, "the browser not confirmed").await;
    let (on_devices, mut devices) = channel::<Vec<Device>>();
    let devices_sub = laptop.subscribe_devices(on_devices);
    let before = now_ms();
    let key = start_over(&browser).await;
    until(&mut in_browser, "the browser confirmed", is_verified).await;

    let told = until(&mut on_laptop, "the laptop told", |s| s.replaced.clone()).await;
    assert_eq!(told.device_id.as_deref(), Some(browser.device_id()));
    assert_eq!(told.device_name.as_deref(), Some("core test"));
    let noticed = told.noticed.expect("when it was noticed");
    assert!((before..=now_ms()).contains(&noticed), "{noticed}");
    let last = on_laptop.borrow().last().cloned().unwrap();
    assert_eq!(last.device, DeviceTrust::Unverified);
    // It is the new identity that vouches for the browser: not said to be verified here.
    wait_for(
        &mut devices,
        "no device verified in the laptop's list",
        |d| (d.len() == 2 && d.iter().all(|d| d.trust == DeviceTrust::Unverified)).then_some(()),
    )
    .await;
    // Told once, and nothing else on the way there.
    assert!(
        on_laptop
            .borrow()
            .iter()
            .all(|s| s.device != DeviceTrust::Unverified || s.replaced.is_some()),
        "{:#?}",
        on_laptop.borrow()
    );

    // Closed and opened again: the same, from the first word of it.
    drop((laptop_sub, devices_sub));
    let session = put_away(laptop, laptop_rooms).await;
    let (laptop, laptop_rooms) = started_again(session).await;
    let (laptop_sub, mut on_laptop) = all_states(&laptop);
    let again = until(&mut on_laptop, "the laptop told after a restart", |s| {
        s.replaced.clone()
    })
    .await;
    assert_eq!(again, told);
    laptop.start_sync().await;

    // A device signed in after it, and confirmed there with the new key, puts no name on the
    // identity; one that does, as another app may, is not taken for the one that made it.
    let (tablet, _tablet_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (_tablet_sub, mut on_tablet) = all_states(&tablet);
    unconfirmed(&mut on_tablet, "the tablet not confirmed").await;
    tablet.recover(&key).await.unwrap();
    until(&mut on_tablet, "the tablet confirmed", is_verified).await;
    let own = laptop.client().user_id().unwrap().to_owned();
    // (Beside the devices, the identity itself.)
    let signers = async || {
        let identity = laptop
            .client()
            .encryption()
            .request_user_identity(&own)
            .await
            .unwrap()
            .unwrap();
        let signatures = identity.master_key().signatures();
        signatures
            .get(&own)
            .map_or(0, std::collections::BTreeMap::len)
    };
    assert_eq!(signers().await, 2, "the browser alone signed it");
    signs_the_identity(&tablet).await;
    let started = std::time::Instant::now();
    while signers().await < 3 {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the tablet's signature never came"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        on_laptop.borrow().last().unwrap().replaced.as_ref(),
        Some(&told)
    );
    // Neither of the others was ever told of a replacement.
    for (states, whose) in [(&in_browser, "browser"), (&on_tablet, "tablet")] {
        let states = states.borrow();
        assert!(
            states.iter().all(|s| s.replaced.is_none()),
            "the {whose}: {states:#?}"
        );
    }

    // Confirmed again: no longer said, nor after another restart.
    laptop.recover(&key).await.unwrap();
    until(&mut on_laptop, "the laptop confirmed again", is_verified).await;
    drop(laptop_sub);
    let session = put_away(laptop, laptop_rooms).await;
    let (laptop, _laptop_rooms) = started_again(session).await;
    let (_laptop_sub, mut on_laptop) = all_states(&laptop);
    laptop.start_sync().await;
    until(&mut on_laptop, "the laptop confirmed still", is_verified).await;
    assert!(on_laptop.borrow().iter().all(|s| s.replaced.is_none()));
}

/// A device that was away, and finds the new identity signed by two devices already, cannot
/// tell which of them made it: it is told of the replacement, and no device is named.
#[tokio::test(flavor = "multi_thread")]
async fn no_device_is_named_for_a_new_identity_that_two_had_signed() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("joke{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (laptop, laptop_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (laptop_sub, mut on_laptop) = all_states(&laptop);
    until(&mut on_laptop, "the laptop confirmed", is_verified).await;
    laptop.new_recovery_key().await.unwrap();
    drop(laptop_sub);
    let session = put_away(laptop, laptop_rooms).await;

    let (browser, _browser_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (_browser_sub, mut in_browser) = all_states(&browser);
    unconfirmed(&mut in_browser, "the browser not confirmed").await;
    let key = start_over(&browser).await;
    let (tablet, _tablet_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (_tablet_sub, mut on_tablet) = all_states(&tablet);
    unconfirmed(&mut on_tablet, "the tablet not confirmed").await;
    tablet.recover(&key).await.unwrap();
    until(&mut on_tablet, "the tablet confirmed", is_verified).await;
    signs_the_identity(&tablet).await;

    let (laptop, _laptop_rooms) = started_again(session).await;
    let (_laptop_sub, mut on_laptop) = all_states(&laptop);
    laptop.start_sync().await;
    let told = until(&mut on_laptop, "the laptop told", |s| s.replaced.clone()).await;
    assert!(
        matches!(
            told,
            IdentityReplaced {
                device_id: None,
                device_name: None,
                noticed: Some(_)
            }
        ),
        "{told:?}"
    );
}

/// The last of what to do where it was somebody else: the device that was told starts over
/// itself. It is confirmed with an identity of its own making, nothing is in question there any
/// more, also after a restart, and the device that made the other identity does not count as
/// verified, whatever that one vouched for: now it is the one to be told.
#[tokio::test(flavor = "multi_thread")]
async fn starting_over_on_the_device_that_was_told_ends_it() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("kim{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (laptop, laptop_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (laptop_sub, mut on_laptop) = all_states(&laptop);
    until(&mut on_laptop, "the laptop confirmed", is_verified).await;
    laptop.new_recovery_key().await.unwrap();
    let first = identity_on_server(&lab, &laptop).await;

    let (browser, _browser_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (_browser_sub, mut in_browser) = all_states(&browser);
    unconfirmed(&mut in_browser, "the browser not confirmed").await;
    start_over(&browser).await;
    until(&mut in_browser, "the browser confirmed", is_verified).await;
    until(&mut on_laptop, "the laptop told", |s| s.replaced.clone()).await;
    let theirs = identity_on_server(&lab, &laptop).await;
    assert_ne!(theirs, first);

    start_over(&laptop).await;
    until(
        &mut on_laptop,
        "the laptop confirmed by itself",
        is_verified,
    )
    .await;
    let ours = identity_on_server(&lab, &laptop).await;
    assert!(ours != theirs && ours != first);
    let (on_devices, mut devices) = channel::<Vec<Device>>();
    let _devices_sub = laptop.subscribe_devices(on_devices);
    let trust = |listed: &[Device], of: &App| {
        listed
            .iter()
            .find(|device| device.id == of.device_id())
            .map(|device| device.trust)
    };
    wait_for(&mut devices, "only the laptop verified in its list", |d| {
        (trust(d, &laptop) == Some(DeviceTrust::Verified)
            && trust(d, &browser) == Some(DeviceTrust::Unverified))
        .then_some(())
    })
    .await;
    let told = until(&mut in_browser, "the browser told", |s| s.replaced.clone()).await;
    assert_eq!(told.device_id.as_deref(), Some(laptop.device_id()));

    // Nothing comes back with a restart.
    drop(laptop_sub);
    let session = put_away(laptop, laptop_rooms).await;
    let (laptop, _laptop_rooms) = started_again(session).await;
    let (_laptop_sub, mut on_laptop) = all_states(&laptop);
    laptop.start_sync().await;
    until(&mut on_laptop, "the laptop confirmed still", is_verified).await;
    assert!(on_laptop.borrow().iter().all(|s| s.replaced.is_none()));
    assert_eq!(identity_on_server(&lab, &laptop).await, ours);
}

/// What a server answers about the account's keys without its identity, as the rule of a proxy.
fn identity_withheld() -> serde_json::Value {
    json!({ "action": "strip", "path": "/keys/query$", "member": ["master_keys"] })
}

/// Signs in where the server gives no identity for the account although there is one, and
/// checks that this made no other: `with_key` is whether the account has a recovery key,
/// besides the backup of message keys that it always has.
async fn signed_in_without_the_identity(who: &str, with_key: bool) {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("{who}{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (laptop, _laptop_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (_laptop_trust, mut laptop_trust) = security(&laptop);
    wait_for(&mut laptop_trust, "the laptop backing up", is_trusted).await;
    let key = if with_key {
        Some(laptop.new_recovery_key().await.unwrap())
    } else {
        None
    };
    let identity = identity_on_server(&lab, &laptop).await;

    let proxy = Proxy::start(&lab);
    let withheld = proxy.add(&identity_withheld()).await;
    let (browser, browser_rooms, _) = syncing(&store, proxy.url(), &name, PASSWORD).await;
    let (browser_sub, mut in_browser) = all_states(&browser);
    // Said to be what it is, a device that nothing vouches for: not looked into for good, and
    // not confirmed by an identity of its own making.
    until(&mut in_browser, "the browser not confirmed", |s| {
        (s.device == DeviceTrust::Unverified).then_some(())
    })
    .await;
    assert_eq!(identity_on_server(&lab, &laptop).await, identity);
    let put_up = json!({ "method": "POST", "path": "/keys/device_signing/upload$" });
    assert_eq!(proxy.log(&put_up).await.len(), 0);
    // It says so of the recovery key too, which is right and proves nothing yet.
    if let Some(key) = &key {
        let recovered = browser.recover(key).await;
        assert!(
            matches!(
                recovered,
                Err(smaltino_core::Error::RecoveryWithoutIdentity)
            ),
            "{recovered:?}"
        );
    }

    // Nor does the next start make one.
    drop(browser_sub);
    let before = proxy.log(&json!({ "path": "/keys/query$" })).await.len();
    let session = put_away(browser, browser_rooms).await;
    let (browser, _browser_rooms) = started_again(session).await;
    let (_browser_sub, mut in_browser) = all_states(&browser);
    browser.start_sync().await;
    until(&mut in_browser, "the browser not confirmed still", |s| {
        (s.device == DeviceTrust::Unverified).then_some(())
    })
    .await;
    assert!(proxy.log(&json!({ "path": "/keys/query$" })).await.len() > before);
    assert_eq!(proxy.log(&put_up).await.len(), 0);
    assert_eq!(identity_on_server(&lab, &laptop).await, identity);

    // Once the server gives the identity, the key confirms the device with it.
    proxy.remove(withheld).await;
    if let Some(key) = key {
        browser.recover(&key).await.unwrap();
        until(&mut in_browser, "the browser confirmed", is_verified).await;
    }
    assert_eq!(identity_on_server(&lab, &laptop).await, identity);
    let laptop_now = laptop_trust.borrow().clone().unwrap();
    assert_eq!(
        (laptop_now.device, laptop_now.replaced),
        (DeviceTrust::Verified, None)
    );
}

/// Until 25 December 2026 a sign-in made the account a new identity whenever the server gave
/// none, with the password that was just typed, and without a word: every other device of the
/// account was unverified from then on.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_makes_no_new_identity_for_an_account_with_a_recovery_key() {
    signed_in_without_the_identity("kees", true).await;
}

/// The same where only the backup of message keys tells that there was an identity.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_makes_no_new_identity_for_an_account_with_a_backup() {
    signed_in_without_the_identity("lies", false).await;
}

/// The backup a device made itself is no sign of an identity from before: where the first
/// device of an account could not put its identity up, the next start does.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_device_whose_identity_did_not_get_there_tries_again() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("mies{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let proxy = Proxy::start(&lab);
    let refused = proxy
        .add(&json!({
            "action": "fail", "status": 400, "path": "/keys/device_signing/upload$",
            "json": { "errcode": "M_UNKNOWN", "error": "not now" },
        }))
        .await;
    let first = sign_in(&store_in(&dir), proxy.url(), &name, PASSWORD).await;
    first
        .client()
        .encryption()
        .wait_for_e2ee_initialization_tasks()
        .await;
    let rooms = first.subscribe_rooms(Box::new(|_| ()));
    first.start_sync().await;
    proxy
        .wait_for(
            "the backup made",
            &json!({ "method": "POST", "path": "/room_keys/version$" }),
            |made| made.iter().any(|m| m.status == Some(200)).then_some(()),
        )
        .await;
    let session = put_away(first, rooms).await;
    proxy.remove(refused).await;
    let (first, _rooms) = started_again(session).await;
    let (_sub, mut states) = all_states(&first);
    first.start_sync().await;
    until(&mut states, "the first device confirmed", is_verified).await;
}

/// A new device is told what could confirm it: another device of the account, a recovery key,
/// or nothing, where the account's only confirmed device was signed out without such a key.
/// Another device that is not confirmed itself is no help.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_device_hears_what_could_confirm_it() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("noor{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let asked = |s: &Security| {
        (s.device == DeviceTrust::Unverified && s.recovery != RecoveryStatus::Unknown)
            .then_some((s.recovery, s.other_device))
    };

    let (laptop, _laptop_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (laptop_sub, mut on_laptop) = all_states(&laptop);
    let known = until(&mut on_laptop, "the laptop confirmed", |s| {
        is_verified(s).map(|()| s.other_device)
    })
    .await;
    assert_eq!(known, None, "nothing to say for a confirmed device");

    let (browser, _browser_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (_browser_sub, mut on_browser) = all_states(&browser);
    let now = until(&mut on_browser, "the browser asked", asked).await;
    assert_eq!(now, (RecoveryStatus::Disabled, Some(true)));

    // The laptop is signed out: the next device has only the browser beside it.
    drop(laptop_sub);
    laptop.logout().await.unwrap();
    let (tablet, _tablet_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let (_tablet_sub, mut on_tablet) = all_states(&tablet);
    let now = until(&mut on_tablet, "the tablet asked", asked).await;
    assert_eq!(now, (RecoveryStatus::Disabled, Some(false)));

    // Started over there, with a recovery key: the browser hears of both.
    start_over(&tablet).await;
    until(&mut on_browser, "the browser told", |s| {
        (asked(s)? == (RecoveryStatus::Incomplete, Some(true))).then_some(())
    })
    .await;
}
