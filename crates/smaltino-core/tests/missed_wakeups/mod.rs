//! A server that does not wake a device's encryption sync for a message to it. The lab's Synapse
//! does so when several are sent side by side: 2 of 100 came only when the long poll of thirty
//! seconds had run out (1.167.1, 26 December 2026), and one more message to the same device
//! brought them at once (15 of 15). Here the proxy plays that server, for messages that the test
//! chooses, so that every run meets it; the device is to have sent itself that one more message
//! (`src/nudges.rs`).

use std::time::Instant;

use tokio::task::JoinHandle;

use super::*;

/// How long the encryption sync's long poll lasts, and so how long a message that did not wake it
/// stays away.
const LONG_POLL: Duration = Duration::from_secs(30);

/// How long each half of a verification may take in which messages did not wake a device.
const SOON: Duration = Duration::from_secs(15);

const SECRET: &str = "nele-secret-1";

/// What comes to a device encrypted for it alone, such as a key.
const ENCRYPTED_FOR_IT: &str = r#""type": ?"m\.room\.encrypted""#;

/// From now on, `app`'s encryption sync is not woken by the first message of the kind `brings` (a
/// regular expression), nor by those sent to the device after it but the last of `more`: the answer
/// with that message stays at the proxy until so many have been, or until the long poll would have
/// run out. How long it stayed there, once it has gone.
async fn not_woken_by(
    proxy: &Arc<Proxy>,
    app: &App,
    brings: &str,
    more: usize,
) -> JoinHandle<Duration> {
    let sync = json!({ "path": SYNC, "body": ENCRYPTION, "token": token(app), "response": brings });
    let once = json!({ "action": "hold", "times": 1, "seconds": LONG_POLL.as_secs() });
    let rule = proxy.add(&with(&sync, once)).await;
    let (proxy, device) = (proxy.clone(), app.device_id().to_owned());
    tokio::spawn(async move {
        let mut asleep = None;
        loop {
            let answers = proxy.log(&sync).await;
            let kept = answers.iter().find(|a| a.rule == Some(rule));
            match (kept.map(|a| a.state.as_str()), asleep) {
                (Some("held"), None) => {
                    let sent = proxy.log(&json!({})).await;
                    asleep = Some((Instant::now(), sent.last().map(|last| last.id)));
                }
                (Some("held"), Some((_, last))) => {
                    let to_it = json!({
                        "method": "PUT", "path": "/sendToDevice/", "body": device, "since": last,
                    });
                    let sent = proxy.log(&to_it).await;
                    if sent.iter().filter(|s| s.status == Some(200)).count() >= more {
                        proxy.release(rule).await;
                    }
                }
                (Some(_), Some((since, _))) => return since.elapsed(),
                _ => {}
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
}

/// A new device is verified by comparing emoji with one that is trusted, while the server does not
/// wake it for what the emoji are made of, the other device's key, nor for the first nudge after
/// it. The emoji are there within seconds, and so is the rest.
///
/// Until 26 December 2026 the device waited for the long poll to run out, and its user with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_goes_on_where_the_server_does_not_wake_the_device() {
    let Some(lab) = lab_url() else { return };
    let proxy = Arc::new(Proxy::start(&lab));
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("nele{}", common::run());
    register(&lab, &name, SECRET).await;
    let (laptop, _laptop_sub, _laptop_rooms) = syncing(&store, proxy.url(), &name, SECRET).await;
    let (_laptop_security_sub, mut laptop_security) = security(&laptop);
    wait_for(&mut laptop_security, "the first device trusted", is_trusted).await;
    let (_laptop_stage_sub, mut laptop_stage) = verification(&laptop);
    let (phone, _phone_sub, _phone_rooms) = syncing(&store, proxy.url(), &name, SECRET).await;
    let (_phone_security_sub, mut phone_security) = security(&phone);
    wait_for(&mut phone_security, "the phone unverified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Unverified)
            .map(|_| ())
    })
    .await;
    let (_phone_stage_sub, mut phone_stage) = verification(&phone);
    ask_and_see(&phone, &mut laptop_stage).await;

    let key = not_woken_by(&proxy, &phone, r"m\.key\.verification\.key", 2).await;
    laptop.accept_verification().await.unwrap();
    let on_phone = wait_within(SOON, &mut phone_stage, "emoji on the phone", emoji_shown).await;
    let on_laptop = wait_for(&mut laptop_stage, "emoji on the laptop", emoji_shown).await;
    assert_eq!(on_phone, on_laptop);
    eprintln!("the key was kept for {:?}", key.await.unwrap());

    phone.confirm_verification().await.unwrap();
    laptop.confirm_verification().await.unwrap();
    wait_within(SOON, &mut phone_security, "the phone trusted", is_trusted).await;
    both_done(&mut phone_stage, &mut laptop_stage, &mut phone_security).await;
}

/// The device just verified is handed the account's secrets, while the server does not wake the
/// other one for what it is asked, and then not the new one for the secrets themselves. It has them
/// within seconds.
#[tokio::test(flavor = "multi_thread")]
async fn the_accounts_secrets_come_where_the_server_does_not_wake_the_devices() {
    let Some(lab) = lab_url() else { return };
    let proxy = Arc::new(Proxy::start(&lab));
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("neleafter{}", common::run());
    let Comparing {
        laptop,
        mut laptop_stage,
        phone,
        mut phone_stage,
        mut phone_security,
        _kept,
    } = comparing_through(&lab, &proxy, &store, &name).await;

    let asked = not_woken_by(&proxy, &laptop, r"m\.secret\.request", 1).await;
    // (Nothing else has come to the phone encrypted.)
    let secrets = not_woken_by(&proxy, &phone, ENCRYPTED_FOR_IT, 1).await;
    phone.confirm_verification().await.unwrap();
    laptop.confirm_verification().await.unwrap();
    wait_within(SOON, &mut phone_security, "the phone trusted", is_trusted).await;
    both_done(&mut phone_stage, &mut laptop_stage, &mut phone_security).await;
    eprintln!("the asking was kept for {:?}", asked.await.unwrap());
    eprintln!("the secrets were kept for {:?}", secrets.await.unwrap());
}

/// A device that waits for somebody to accept nudges its sync now and then, and not while the app
/// is paused.
#[tokio::test(flavor = "multi_thread")]
async fn a_paused_device_is_not_nudged() {
    let Some(lab) = lab_url() else { return };
    let proxy = Arc::new(Proxy::start(&lab));
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let name = format!("nelepauses{}", common::run());
    register(&lab, &name, SECRET).await;
    let (laptop, _laptop_sub, _laptop_rooms) = syncing(&store, &lab, &name, SECRET).await;
    let (_laptop_security_sub, mut laptop_security) = security(&laptop);
    wait_for(&mut laptop_security, "the first device trusted", is_trusted).await;
    let (_laptop_stage_sub, mut laptop_stage) = verification(&laptop);
    let (phone, _phone_sub, _phone_rooms) = syncing(&store, proxy.url(), &name, SECRET).await;
    ask_and_see(&phone, &mut laptop_stage).await;

    let nudges = nudges_of(&phone);
    let one = |sent: &[Passed]| (!sent.is_empty()).then_some(());
    proxy.wait_for("a nudge while it waits", &nudges, one).await;
    phone.pause().await.unwrap();
    let so_far = proxy.log(&nudges).await.len();
    // (The next would go ten seconds after the last.)
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_eq!(proxy.log(&nudges).await.len(), so_far, "none while paused");
    phone.resume().await.unwrap();
    let another = |sent: &[Passed]| (sent.len() > so_far).then_some(());
    proxy.wait_for("a nudge after it", &nudges, another).await;
}

/// The nudges that `app` sends itself, as a rule's query.
fn nudges_of(app: &App) -> serde_json::Value {
    json!({ "method": "PUT", "path": "/sendToDevice/net.oele.smaltino.nudge/", "token": token(app) })
}

/// Elin and Finn on a homeserver that does not always wake Finn's device, in an encrypted room
/// with just the two of them.
struct Two {
    proxy: Arc<Proxy>,
    elin: App,
    finn: App,
    room: String,
    _kept: (
        tempfile::TempDir,
        [RoomListHandle; 2],
        [watch::Receiver<Vec<RoomSummary>>; 2],
    ),
}

async fn two(lab: &str, purpose: &str) -> Two {
    let proxy = Arc::new(Proxy::start(lab));
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let run = common::run();
    let (elin, finn) = (format!("elin{purpose}{run}"), format!("finn{purpose}{run}"));
    register(lab, &elin, SECRET).await;
    register(lab, &finn, SECRET).await;
    let (elin, elin_sub, mut elin_rooms) = syncing(&store, lab, &elin, SECRET).await;
    let (finn, finn_sub, mut finn_rooms) = syncing(&store, proxy.url(), &finn, SECRET).await;
    let room = shared_room(lab, (&elin, &mut elin_rooms), (&finn, &mut finn_rooms)).await;
    Two {
        proxy,
        elin,
        finn,
        room,
        _kept: (dir, [elin_sub, finn_sub], [elin_rooms, finn_rooms]),
    }
}

/// The key to a message comes on its own, and the server does not wake the device for it: the
/// message can be read within seconds, not once the long poll has run out.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_whose_key_did_not_wake_the_device_is_read_within_seconds() {
    let Some(lab) = lab_url() else { return };
    let two = two(&lab, "says").await;
    let (on_items, mut finn_items) = channel::<Vec<TimelineItem>>();
    let _finns = two.finn.open_timeline(&two.room, on_items).await.unwrap();
    let (on_items, _elin_items) = channel::<Vec<TimelineItem>>();
    let elins = two.elin.open_timeline(&two.room, on_items).await.unwrap();

    let key = not_woken_by(&two.proxy, &two.finn, ENCRYPTED_FOR_IT, 1).await;
    elins.send_text("the kiln is hot").await.unwrap();
    wait_for(&mut finn_items, "a message finn cannot read", |items| {
        let is_unread = |item: &TimelineItem| {
            let TimelineItem::Event { body, .. } = item else {
                return false;
            };
            matches!(body, EventBody::UnableToDecrypt)
        };
        items.iter().any(is_unread).then_some(())
    })
    .await;
    wait_within(SOON, &mut finn_items, "the message read", |items| {
        has_text(items, "the kiln is hot")
    })
    .await;
    eprintln!("the key was kept for {:?}", key.await.unwrap());
}

/// The same for the key that somebody's sound is encrypted with, in a call.
#[tokio::test(flavor = "multi_thread")]
async fn a_media_key_that_did_not_wake_the_device_is_there_within_seconds() {
    let Some(lab) = lab_url() else { return };
    let two = two(&lab, "calls").await;
    let (to_rings, mut finn_rings) = collecting::<Vec<Ring>>();
    let _ringing = two.finn.subscribe_rings(to_rings);
    let Some((_elins, _elin_heard)) = in_a_call(&two.elin, &two.room).await else {
        return;
    };
    // (The key to the ring has come once it rings: the next is the one to her sound.)
    wait_for(&mut finn_rings, "elin rings finn", |all| {
        all.last().and_then(|rings| rings.first()).map(|_| ())
    })
    .await;

    let key = not_woken_by(&two.proxy, &two.finn, ENCRYPTED_FOR_IT, 1).await;
    let (_finns, mut finn_heard) = in_a_call(&two.finn, &two.room).await.expect("a call");
    let elin = two.elin.user_id().to_owned();
    wait_within(SOON, &mut finn_heard, "elin's key", |all| {
        all.iter()
            .any(|u| matches!(u, CallUpdate::Key { key } if !key.own && key.user_id == elin))
            .then_some(())
    })
    .await;
    eprintln!("the key was kept for {:?}", key.await.unwrap());
}
