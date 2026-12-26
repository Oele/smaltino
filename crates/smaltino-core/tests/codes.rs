//! End-to-end tests of verifying by a QR code, a device of one's own and another person,
//! against a lab server: like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set, and
//! with `scripts/lab-proxy.py` where a message must come late or not at all.
//!
//! What a camera would read is handed over as the bytes of the code.

#![recursion_limit = "256"]

use std::{
    io::Write,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use matrix_sdk::ruma::{
    OwnedUserId,
    serde::{Base64, base64::Standard},
};
use serde_json::json;
use smaltino_core::{
    App, DeviceTrust, Membership, QrLogin, RoomSummary, Security, StoreConfig, TimelineItem,
    Verification,
};
use tokio::sync::watch;

mod common;
mod other_app;
use common::{
    Proxy, TIMEOUT, channel, emoji_shown, has_text, is_sent, is_trusted, lab_url, register,
    security, syncing, token, verification, wait_for, wait_until_client_knows, wait_until_known,
};
use other_app::another_app;

const SYNC: &str = "(simplified_msc3575|client/v4)/sync";
const ENCRYPTION: &str = r#""conn_id":"encryption""#;
const ROOMS: &str = r#""conn_id":"room-list""#;
const PASSWORD: &str = "code-secret-1";

/// What somebody reads whose devices do not have the same keys, and what somebody reads
/// whose devices went two ways at once.
const MISMATCH: &str = "The two do not match: someone may be in between";
const COLLIDED: &str = "Both devices began comparing at the same moment. Ask again";

/// All that the core and the SDK log while these tests run, at the finest level: see
/// `the_secret_in_a_code_is_in_no_log`.
#[derive(Clone, Default)]
struct Logged(Arc<Mutex<Vec<u8>>>);

impl Write for Logged {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

static LOGGED: OnceLock<Logged> = OnceLock::new();

/// The lab server, with the log kept (unless it was asked for on stderr).
fn lab() -> Option<String> {
    if std::env::var("SMALTINO_TEST_LOG").is_err() {
        LOGGED.get_or_init(|| {
            let logged = Logged::default();
            let to = logged.clone();
            let _ = tracing_subscriber::fmt()
                .with_env_filter("matrix_sdk=trace,matrix_sdk_base=trace,matrix_sdk_crypto=trace,matrix_sdk_ui=trace,smaltino_core=trace")
                .with_writer(move || to.clone())
                .with_ansi(false)
                .try_init();
            logged
        });
    }
    lab_url()
}

fn store_in(dir: &tempfile::TempDir) -> StoreConfig {
    StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    }
}

fn with(query: &serde_json::Value, more: serde_json::Value) -> serde_json::Value {
    let mut rule = query.clone();
    if let (Some(rule), serde_json::Value::Object(more)) = (rule.as_object_mut(), more) {
        rule.extend(more);
    }
    rule
}

/// One of the two devices that verify each other.
struct Side {
    app: App,
    user: OwnedUserId,
    stage: watch::Receiver<Verification>,
    security: watch::Receiver<Option<Security>>,
    rooms: watch::Receiver<Vec<RoomSummary>>,
    kept: Vec<Box<dyn std::any::Any + Send>>,
}

impl Side {
    async fn new(url: &str, dir: &tempfile::TempDir, name: &str, scans: bool) -> Self {
        let (app, sub, rooms) = syncing(&store_in(dir), url, name, PASSWORD).await;
        app.set_scans_codes(scans);
        let (security_sub, security) = security(&app);
        let (stage_sub, stage) = verification(&app);
        Self {
            user: app.user_id().try_into().unwrap(),
            app,
            stage,
            security,
            rooms,
            kept: vec![Box::new(sub), Box::new(security_sub), Box::new(stage_sub)],
        }
    }

    async fn trusted(&mut self, what: &str) {
        wait_for(&mut self.security, what, is_trusted).await;
    }

    async fn not_trusted_yet(&mut self) {
        wait_for(&mut self.security, "a new device, not verified", |s| {
            s.as_ref()
                .filter(|s| s.device == DeviceTrust::Unverified)
                .map(|_| ())
        })
        .await;
    }

    async fn at(&mut self, stage: Verification, what: &str) {
        wait_for(&mut self.stage, what, |now| (*now == stage).then_some(())).await;
    }

    /// The choice on screen: the code shown, if one is, and whether there is one to scan.
    async fn choosing(&mut self, what: &str) -> (Option<Vec<u8>>, bool) {
        wait_for(&mut self.stage, what, |now| match now {
            Verification::Choosing { code, can_scan } => {
                Some((code.as_ref().map(|code| code.0.clone()), *can_scan))
            }
            _ => None,
        })
        .await
    }

    /// Why it ended, and whether this side ended it.
    async fn cancelled(&mut self, what: &str) -> (String, bool) {
        wait_for(&mut self.stage, what, |now| match now {
            Verification::Cancelled { reason, by_us } => Some((reason.clone(), *by_us)),
            _ => None,
        })
        .await
    }

    async fn scan(&self, code: &[u8]) -> bool {
        self.app.scan_verification_code(code).await.unwrap()
    }
}

/// Two sides, the first asking the second to verify.
struct Two {
    asker: Side,
    other: Side,
    /// Whether they are devices of one account.
    own: bool,
}

/// What each side has on screen once the request was accepted.
struct Shown {
    asker: (Option<Vec<u8>>, bool),
    other: (Option<Vec<u8>>, bool),
}

impl Two {
    /// A new device of an account, to be let in by the account's first one.
    async fn devices(
        lab: &str,
        urls: [&str; 2],
        dir: &tempfile::TempDir,
        name: &str,
        scans: [bool; 2],
    ) -> Self {
        let name = format!("{name}{}", common::run());
        register(lab, &name, PASSWORD).await;
        let mut other = Side::new(urls[1], dir, &name, scans[1]).await;
        other.trusted("the first device trusted").await;
        let mut asker = Side::new(urls[0], dir, &name, scans[0]).await;
        asker.not_trusted_yet().await;
        wait_until_known(&other.app, &asker.app).await;
        Self {
            asker,
            other,
            own: true,
        }
    }

    /// Two people, each on a device that vouches for itself.
    async fn people(
        lab: &str,
        urls: [&str; 2],
        dir: &tempfile::TempDir,
        names: [&str; 2],
        scans: [bool; 2],
    ) -> Self {
        let run = common::run();
        let names = names.map(|name| format!("{name}{run}"));
        for name in &names {
            register(lab, name, PASSWORD).await;
        }
        let mut asker = Side::new(urls[0], dir, &names[0], scans[0]).await;
        let mut other = Side::new(urls[1], dir, &names[1], scans[1]).await;
        asker.trusted("the first one's device trusted").await;
        other.trusted("the second one's device trusted").await;
        Self {
            asker,
            other,
            own: false,
        }
    }

    /// Asks, and has the other side say yes.
    async fn ask(&mut self) {
        let person = (!self.own).then(|| self.other.user.to_string());
        if let Some(person) = person {
            self.asker
                .app
                .request_verification_of_person(&person)
                .await
                .unwrap();
            let joined = self
                .other
                .rooms
                .borrow()
                .iter()
                .any(|r| r.membership == Membership::Joined);
            if !joined {
                let room = wait_for(&mut self.other.rooms, "the invitation", |rooms| {
                    rooms
                        .iter()
                        .find(|r| r.membership == Membership::Invited)
                        .map(|r| r.id.clone())
                })
                .await;
                self.other.app.join_room(&room).await.unwrap();
                let (on_items, _items) = channel::<Vec<TimelineItem>>();
                let timeline = self.other.app.open_timeline(&room, on_items).await.unwrap();
                self.other.kept.push(Box::new(timeline));
            }
        } else {
            self.asker.app.request_verification().await.unwrap();
        }
        wait_for(&mut self.other.stage, "the request", |stage| {
            matches!(stage, Verification::Requested { .. }).then_some(())
        })
        .await;
        self.other.app.accept_verification().await.unwrap();
    }

    /// Asks, and waits for the choice on both sides.
    async fn choose(&mut self) -> Shown {
        self.ask().await;
        Shown {
            other: self.other.choosing("the choice on the side asked").await,
            asker: self
                .asker
                .choosing("the choice on the side that asked")
                .await,
        }
    }

    /// Clears the outcome on both sides.
    async fn end(&mut self) {
        self.asker.app.end_verification().await;
        self.other.app.end_verification().await;
        self.asker
            .at(Verification::Idle, "nothing on the first side")
            .await;
        self.other
            .at(Verification::Idle, "nothing on the second side")
            .await;
    }
}

/// `scanner` scans the code of `shower`, whose user is asked and says yes; and both are done.
async fn scanned_and_done(scanner: &mut Side, shower: &mut Side, code: &[u8]) {
    assert!(scanner.scan(code).await, "the right code");
    scanner
        .at(
            Verification::WeScanned,
            "it worked, on the side that scanned",
        )
        .await;
    shower
        .at(
            Verification::TheyScanned,
            "the question on the side that showed",
        )
        .await;
    // No other word finishes it, and neither is done before the user has said so. Nor does
    // the emoji's step away lead away from the question.
    shower.app.confirm_verification().await.unwrap_err();
    shower.app.compare_emoji_instead().await.unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(*shower.stage.borrow(), Verification::TheyScanned);
    assert_eq!(*scanner.stage.borrow(), Verification::WeScanned);
    shower.app.confirm_code_scanned().await.unwrap();
    shower
        .at(Verification::Done, "done on the side that showed")
        .await;
    scanner
        .at(Verification::Done, "done on the side that scanned")
        .await;
}

/// The bytes of a code from its start up to its first key: the flow it is for is in there.
fn keys_at(code: &[u8]) -> usize {
    10 + usize::from(u16::from_be_bytes([code[8], code[9]]))
}

fn flow_of(code: &[u8]) -> String {
    String::from_utf8(code[10..keys_at(code)].to_vec()).unwrap()
}

/// The secret in a code: what is behind its two keys.
fn secret_of(code: &[u8]) -> &[u8] {
    &code[keys_at(code) + 64..]
}

/// A new device is let in by a code, whichever of the two has the camera: the new one scans
/// what a browser signed in before shows, and a device scans what a new browser shows. The
/// new one is then handed the account's secrets, as after comparing emoji: it reads what
/// was written before it was there.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_device_is_verified_by_a_code_either_way_round() {
    let Some(lab) = lab() else { return };
    for (new_scans, old_scans) in [(true, false), (false, true), (true, true)] {
        let dir = tempfile::tempdir().unwrap();
        let name = format!("codes{}{}", u8::from(new_scans), u8::from(old_scans));
        let mut two = Two::devices(&lab, [&lab, &lab], &dir, &name, [new_scans, old_scans]).await;
        let room = two
            .other
            .app
            .create_room(Some("Notes"), &[], true, None)
            .await
            .unwrap();
        let (on_items, mut items) = channel::<Vec<TimelineItem>>();
        let notes = two.other.app.open_timeline(&room, on_items).await.unwrap();
        notes.send_text("note to self").await.unwrap();
        wait_for(&mut items, "the note sent", |i| is_sent(i, "note to self")).await;

        let shown = two.choose().await;
        assert_eq!(
            (shown.asker.0.is_some(), shown.asker.1),
            (old_scans, new_scans),
            "on the new device"
        );
        assert_eq!(
            (shown.other.0.is_some(), shown.other.1),
            (new_scans, old_scans),
            "on the old device"
        );
        let Two { asker, other, .. } = &mut two;
        if new_scans {
            // Any other QR code is passed over, and the choice stands.
            assert!(!asker.scan(b"https://smaltino.example/menu").await);
            assert!(!asker.scan(b"MATRIX").await);
            assert!(matches!(
                *asker.stage.borrow(),
                Verification::Choosing { .. }
            ));
            scanned_and_done(asker, other, &shown.other.0.unwrap()).await;
        } else {
            scanned_and_done(other, asker, &shown.asker.0.unwrap()).await;
        }
        two.end().await;

        two.asker.trusted("the new device trusted").await;
        wait_for(
            &mut two.asker.rooms,
            "the notes on the new device",
            |rooms| rooms.iter().any(|r| r.id == room).then_some(()),
        )
        .await;
        let (on_items, mut items) = channel::<Vec<TimelineItem>>();
        let _notes = two.asker.app.open_timeline(&room, on_items).await.unwrap();
        wait_for(&mut items, "the old note on the new device", |i| {
            has_text(i, "note to self")
        })
        .await;
    }
}

/// Whether `other` is a verified person for `side`.
async fn sees_verified(side: &Side, other: &OwnedUserId) {
    let started = std::time::Instant::now();
    loop {
        let identity = side
            .app
            .client()
            .encryption()
            .get_user_identity(other)
            .await
            .unwrap();
        if identity.is_some_and(|identity| identity.is_verified()) {
            return;
        }
        assert!(started.elapsed() < TIMEOUT, "{other} never verified");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Two people, whichever of them scans: the one who asked, or the one asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_is_verified_by_a_code_either_way_round() {
    let Some(lab) = lab() else { return };
    for asker_scans in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let names = if asker_scans {
            ["codewim", "codeyara"]
        } else {
            ["codewilma", "codeyoep"]
        };
        let scans = [asker_scans, !asker_scans];
        let mut two = Two::people(&lab, [&lab, &lab], &dir, names, scans).await;
        let shown = two.choose().await;
        let Two { asker, other, .. } = &mut two;
        if asker_scans {
            assert!(shown.asker.0.is_none() && !shown.other.1);
            scanned_and_done(asker, other, &shown.other.0.unwrap()).await;
        } else {
            assert!(shown.other.0.is_none() && !shown.asker.1);
            scanned_and_done(other, asker, &shown.asker.0.unwrap()).await;
        }
        two.end().await;
        sees_verified(&two.asker, &two.other.user).await;
        sees_verified(&two.other, &two.asker.user).await;
    }
}

/// The emoji, a step away from the code on either side; and without a choice for a device
/// whose other side cannot do codes at all.
#[tokio::test(flavor = "multi_thread")]
async fn the_emoji_are_a_step_away_from_a_code() {
    let Some(lab) = lab() else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut own = Two::devices(&lab, [&lab, &lab], &dir, "codeemoji", [false, true]).await;
    let mut people = Two::people(
        &lab,
        [&lab, &lab],
        &dir,
        ["codewies", "codeyorick"],
        [true, true],
    )
    .await;
    for two in [&mut own, &mut people] {
        for asker_presses in [true, false] {
            two.choose().await;
            let pressed = if asker_presses {
                &two.asker
            } else {
                &two.other
            };
            pressed.app.compare_emoji_instead().await.unwrap();
            let here = wait_for(&mut two.asker.stage, "emoji on one side", emoji_shown).await;
            let there = wait_for(&mut two.other.stage, "emoji on the other", emoji_shown).await;
            assert_eq!(here, there);
            if asker_presses {
                // Different after all: it ends for both, and says what that may mean.
                two.asker.app.reject_verification().await.unwrap();
                assert_eq!(
                    two.asker.cancelled("no match here").await,
                    (MISMATCH.to_owned(), true)
                );
                assert_eq!(
                    two.other.cancelled("no match there").await,
                    (MISMATCH.to_owned(), false)
                );
            } else {
                two.asker.app.confirm_verification().await.unwrap();
                two.other.app.confirm_verification().await.unwrap();
                two.asker.at(Verification::Done, "done here").await;
                two.other.at(Verification::Done, "done there").await;
            }
            two.end().await;
        }
    }

    // An app that has the emoji only: no choice, straight to them.
    let name = format!("codeother{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (other, mut compared) = another_app(
        &lab,
        &name,
        PASSWORD,
        "0000000000",
        Duration::from_millis(150),
    )
    .await;
    let mut new = Side::new(&lab, &dir, &name, true).await;
    new.not_trusted_yet().await;
    wait_until_client_knows(&other, &new.app).await;
    let mut stages = new.stage.clone();
    let seen = tokio::spawn(async move {
        let mut chose = false;
        while stages.changed().await.is_ok() {
            let now = stages.borrow_and_update().clone();
            chose |= matches!(now, Verification::Choosing { .. });
            if emoji_shown(&now).is_some() {
                break;
            }
        }
        chose
    });
    new.app.request_verification().await.unwrap();
    tokio::time::timeout(TIMEOUT, compared.changed())
        .await
        .expect("the other app taking up the request")
        .unwrap();
    wait_for(&mut new.stage, "emoji with the other app", emoji_shown).await;
    assert!(!seen.await.unwrap(), "a choice with an app that has none");
}

/// Makes what is scanned out of the code shown.
type Alter = Box<dyn Fn(&[u8]) -> Vec<u8> + Send>;

/// Codes that are not the right one: each ends the verification on both devices, and says
/// what it was, with nobody verified.
#[tokio::test(flavor = "multi_thread")]
async fn a_code_that_is_not_the_right_one_ends_it_for_both() {
    let Some(lab) = lab() else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut own = Two::devices(&lab, [&lab, &lab], &dir, "coderefuse", [true, true]).await;
    let mut people = Two::people(
        &lab,
        [&lab, &lab],
        &dir,
        ["codewout", "codeyde"],
        [true, true],
    )
    .await;
    let strangers = own.choose().await.other.0.unwrap();
    own.end().await;
    let persons = people.choose().await.other.0.unwrap();
    people.end().await;
    let mut sign_in = b"MATRIX\x02\x03".to_vec();
    sign_in.extend([7; 60]);
    let mut newer_sign_in = b"IO_ELEMENT_MSC4388".to_vec();
    newer_sign_in.extend([1; 40]);
    let other_flow = "That code belongs to another verification. Ask again";
    let other_account = "That code belongs to another account";
    let to_sign_in = "That is a code to sign in with, not to verify with";

    for two in [&mut own, &mut people] {
        let (earlier, foreign) = if two.own {
            (&strangers, &persons)
        } else {
            (&persons, &strangers)
        };
        let fixed = |code: &[u8]| -> Alter {
            let code = code.to_vec();
            Box::new(move |_| code.clone())
        };
        let altered = |key: usize| -> Alter {
            Box::new(move |code| {
                let mut code = code.to_vec();
                // (Another key that is one: they are points on a curve, and not any bytes
                // are.)
                let at = keys_at(&code) + 32 * key;
                let other = matrix_sdk::encryption::vodozemac::Ed25519SecretKey::new();
                code[at..at + 32].copy_from_slice(other.public_key().as_bytes());
                code
            })
        };
        let cases: [(&str, Alter, &str); 6] = [
            ("the shower's key", altered(0), MISMATCH),
            ("the scanner's key", altered(1), MISMATCH),
            ("an earlier flow", fixed(earlier), other_flow),
            ("another account", fixed(foreign), other_account),
            ("a code to sign in with", fixed(&sign_in), to_sign_in),
            ("the newer kind of it", fixed(&newer_sign_in), to_sign_in),
        ];
        for (n, (what, alter, said)) in cases.into_iter().enumerate() {
            let shown = two.choose().await;
            // By turns: the one who asked scans, or the one asked.
            let (scanner, shower, code) = if n % 2 == 0 {
                (&mut two.asker, &mut two.other, shown.other.0.unwrap())
            } else {
                (&mut two.other, &mut two.asker, shown.asker.0.unwrap())
            };
            assert!(scanner.scan(&alter(&code)).await, "{what}: dealt with");
            assert_eq!(
                scanner.cancelled(what).await,
                (said.to_owned(), true),
                "{what}"
            );
            let (there, by_us) = shower.cancelled(what).await;
            assert!(!by_us, "{what}: {there}");
            if said == MISMATCH || said == other_account {
                assert_eq!(there, said, "{what}, on the other side");
            }
            // The right code is too late then.
            assert!(scanner.scan(&code).await);
            assert!(matches!(
                *scanner.stage.borrow(),
                Verification::Cancelled { .. }
            ));
            two.end().await;
        }
    }
    own.asker.not_trusted_yet().await;
    let code = own.choose().await.other.0.unwrap();

    // And the other way round: a code to verify with, scanned to let a new device in.
    let (on_step, _steps) = channel::<Option<()>>();
    let refused = own
        .other
        .app
        .grant_scanned(&QrLogin::new(), &code, Box::new(move |_| on_step(Some(()))))
        .await
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "that is a code to verify a device or a person with, not to sign in with"
    );
}

/// Given up at each stage by each side, and "no" to the question: it ends on both, with
/// nobody verified, and can be asked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_code_given_up_at_each_stage_ends_it_for_both() {
    let Some(lab) = lab() else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut own = Two::devices(&lab, [&lab, &lab], &dir, "codegiveup", [true, false]).await;
    let mut people = Two::people(
        &lab,
        [&lab, &lab],
        &dir,
        ["codewanda", "codeyves"],
        [true, false],
    )
    .await;
    for two in [&mut own, &mut people] {
        for scanned in [false, true] {
            for scanner_ends in [false, true] {
                let code = two.choose().await.other.0.unwrap();
                let Two { asker, other, .. } = &mut *two;
                if scanned {
                    assert!(asker.scan(&code).await);
                    asker.at(Verification::WeScanned, "it worked").await;
                    other.at(Verification::TheyScanned, "the question").await;
                }
                let what = format!("scanned: {scanned}, ended by the scanner: {scanner_ends}");
                let (ends, hears) = if scanner_ends {
                    (&mut *asker, &mut *other)
                } else {
                    (&mut *other, &mut *asker)
                };
                ends.app.end_verification().await;
                ends.at(Verification::Idle, &what).await;
                let (_, by_us) = hears.cancelled(&what).await;
                assert!(!by_us, "{what}");
                // A "yes" that comes too late changes nothing.
                if !scanner_ends || scanned {
                    let _ = other.app.confirm_code_scanned().await;
                }
                two.end().await;
            }
        }
        let code = two.choose().await.other.0.unwrap();
        // "No" before anybody scanned it is no answer to anything.
        two.other.app.deny_code_scanned().await.unwrap();
        assert!(two.asker.scan(&code).await);
        two.other
            .at(Verification::TheyScanned, "the question")
            .await;
        two.other.app.deny_code_scanned().await.unwrap();
        let (said, by_us) = two.other.cancelled("no, here").await;
        assert!(
            by_us && said.contains("another one may have scanned"),
            "{said}"
        );
        assert_eq!(
            two.asker.cancelled("no, there").await,
            (MISMATCH.to_owned(), false)
        );
        two.end().await;
    }
    own.asker.not_trusted_yet().await;
}

/// Both sides scan each other's code in the same moment, or one scans as the other takes
/// the emoji: each has gone a way that the other's message does not fit, and the SDK leaves
/// one of the two waiting for good. It ends on both, which say so.
#[tokio::test(flavor = "multi_thread")]
async fn two_ways_at_once_end_it_for_both() {
    let Some(lab) = lab() else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut own = Two::devices(&lab, [&lab, &lab], &dir, "codecross", [true, true]).await;
    let mut people = Two::people(
        &lab,
        [&lab, &lab],
        &dir,
        ["codewybe", "codeyfke"],
        [true, true],
    )
    .await;
    for two in [&mut own, &mut people] {
        for case in ["both scan", "the asker scans", "the one asked scans"] {
            let shown = two.choose().await;
            let (theirs, ours) = (shown.other.0.unwrap(), shown.asker.0.unwrap());
            let (asker, other) = (&two.asker.app, &two.other.app);
            match case {
                "both scan" => {
                    let (a, b) = tokio::join!(
                        asker.scan_verification_code(&theirs),
                        other.scan_verification_code(&ours)
                    );
                    assert!(a.unwrap() && b.unwrap());
                }
                "the asker scans" => {
                    let (a, b) = tokio::join!(
                        asker.scan_verification_code(&theirs),
                        other.compare_emoji_instead()
                    );
                    assert!(a.unwrap());
                    b.unwrap();
                }
                _ => {
                    let (a, b) = tokio::join!(
                        asker.compare_emoji_instead(),
                        other.scan_verification_code(&ours)
                    );
                    a.unwrap();
                    assert!(b.unwrap());
                }
            }
            let (here, _) = two.asker.cancelled(case).await;
            let (there, _) = two.other.cancelled(case).await;
            eprintln!("{case}: {here} / {there}");
            assert!(here == COLLIDED || there == COLLIDED, "{here} / {there}");
            two.end().await;
        }
        // And neither is left in the way of the next.
        let code = two.choose().await.other.0.unwrap();
        scanned_and_done(&mut two.asker, &mut two.other, &code).await;
        two.end().await;
    }
}

/// Sends an event to `to`'s device, or into the room of the flow, with `from`'s access
/// token: a message of its app that comes when the test wants it to.
async fn say(
    lab: &str,
    two: &Two,
    from: &Side,
    to: &Side,
    kind: &str,
    flow: &str,
    more: serde_json::Value,
) {
    let txn = format!("test-{}-{}", common::run(), flow.len() + kind.len());
    let (url, body) = if two.own {
        let content = with(&json!({ "transaction_id": flow }), more);
        (
            format!("{lab}/_matrix/client/v3/sendToDevice/{kind}/{txn}"),
            json!({ "messages": { to.app.user_id(): { to.app.device_id(): content } } }),
        )
    } else {
        let room = from.rooms.borrow()[0].id.clone();
        let relates = json!({ "m.relates_to": { "rel_type": "m.reference", "event_id": flow } });
        (
            format!("{lab}/_matrix/client/v3/rooms/{room}/send/{kind}/{txn}"),
            with(&relates, more),
        )
    };
    let response = reqwest::Client::new()
        .put(url)
        .bearer_auth(token(&from.app))
        .json(&body)
        .send()
        .await
        .expect("lab server reachable");
    assert!(response.status().is_success(), "{kind}: {response:?}");
}

/// Waits until an answer of `side`'s sync has brought it something with `kind` in it, and
/// that answer has been dealt with.
async fn has_heard(proxy: &Proxy, side: &Side, kind: &str) {
    let sync = json!({ "path": SYNC, "token": token(&side.app) });
    let brings = json!({ "response": kind.replace('.', r"\.") });
    let (id, body) = proxy
        .wait_for(
            kind,
            &with(&with(&sync, brings), json!({ "bodies": true })),
            |answers| {
                answers
                    .iter()
                    .find(|a| a.state == "done")
                    .map(|a| (a.id, a.body.clone().unwrap_or_default()))
            },
        )
        .await;
    let connection = if body.contains(ENCRYPTION) {
        ENCRYPTION
    } else {
        ROOMS
    };
    proxy
        .wait_for(
            "the next sync request behind it",
            &with(&sync, json!({ "since": id, "body": connection })),
            |next| (!next.is_empty()).then_some(()),
        )
        .await;
}

/// The device that scanned has nothing left to wait for, and an app may send its "done"
/// right behind the word that it scanned: before the user of the other one has said yes. The
/// SDK dropped it, and waited for it for good after the yes. It counts once the yes is
/// there, and not before (our change to matrix-sdk-crypto, vendor/README.md). The done that
/// smaltino itself sends, later, does not reach the other side here.
#[tokio::test(flavor = "multi_thread")]
async fn a_done_before_the_yes_counts_after_it() {
    let Some(lab) = lab() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let urls = [proxy.url(), proxy.url()];
    let own = Two::devices(&lab, urls, &dir, "codeearly", [true, false]).await;
    // The other way round too: here it is the new device that is told yes, and that has
    // the secrets to ask for behind its done.
    let own_back = Two::devices(&lab, urls, &dir, "codeearlyback", [false, true]).await;
    let people = Two::people(&lab, urls, &dir, ["codewessel", "codeylva"], [true, false]).await;
    for (mut two, asker_scans) in [(own, true), (own_back, false), (people, true)] {
        let shown = two.choose().await;
        let code = if asker_scans {
            shown.other.0
        } else {
            shown.asker.0
        }
        .unwrap();
        let flow = flow_of(&code);
        let (scanner, shower) = if asker_scans {
            (&two.asker, &two.other)
        } else {
            (&two.other, &two.asker)
        };
        assert!(scanner.scan(&code).await);
        let mut stage = shower.stage.clone();
        wait_for(&mut stage, "the question", |s| {
            (*s == Verification::TheyScanned).then_some(())
        })
        .await;
        say(
            &lab,
            &two,
            scanner,
            shower,
            "m.key.verification.done",
            &flow,
            json!({}),
        )
        .await;
        has_heard(&proxy, shower, "m.key.verification.done").await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(*stage.borrow(), Verification::TheyScanned, "no yes yet");

        let path = if two.own {
            r"/sendToDevice/m\.key\.verification\.done/"
        } else {
            r"/send/m\.room\.encrypted/"
        };
        let answer = json!({ "event_id": "$kept_at_the_proxy" });
        proxy
            .add(&json!({
                "method": "PUT", "path": path, "token": token(&scanner.app),
                "action": "answer", "json": answer,
            }))
            .await;
        shower.app.confirm_code_scanned().await.unwrap();
        wait_for(&mut stage, "done on the side that showed", |s| {
            (*s == Verification::Done).then_some(())
        })
        .await;
        two.asker.at(Verification::Done, "done here").await;
        two.other.at(Verification::Done, "done there").await;
        if two.own {
            two.asker.trusted("the new device trusted").await;
        } else {
            sees_verified(&two.other, &two.asker.user).await;
            sees_verified(&two.asker, &two.other.user).await;
        }
    }
}

/// The word that a code was scanned, or that the user said yes, that the server does not
/// take: nothing sends it again, so it ends there, for both, and can be asked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_word_that_cannot_be_sent_ends_it_for_both() {
    let Some(lab) = lab() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let mut two = Two::devices(
        &lab,
        [proxy.url(), proxy.url()],
        &dir,
        "codeunsent",
        [true, false],
    )
    .await;
    let unsent = "A message of the verification could not be sent. Ask again";
    let refuse = |kind: &str| {
        json!({
            "method": "PUT", "path": format!("/sendToDevice/{}/", kind.replace('.', r"\.")),
            "action": "fail", "status": 403, "times": 1,
            "json": { "errcode": "M_FORBIDDEN", "error": "not now" },
        })
    };

    let code = two.choose().await.other.0.unwrap();
    proxy.add(&refuse("m.key.verification.start")).await;
    assert!(two.asker.scan(&code).await);
    let ended = (unsent.to_owned(), true);
    assert_eq!(two.asker.cancelled("the scan").await, ended);
    assert!(!two.other.cancelled("the scan, there").await.1);
    two.end().await;

    let code = two.choose().await.other.0.unwrap();
    assert!(two.asker.scan(&code).await);
    let question = Verification::TheyScanned;
    two.other.at(question, "the question").await;
    proxy.add(&refuse("m.key.verification.done")).await;
    two.other.app.confirm_code_scanned().await.unwrap();
    assert_eq!(two.other.cancelled("the yes").await, ended);
    assert!(!two.asker.cancelled("the yes, there").await.1);
    two.asker.not_trusted_yet().await;
    two.end().await;

    let code = two.choose().await.other.0.unwrap();
    scanned_and_done(&mut two.asker, &mut two.other, &code).await;
}

/// Somebody who has not seen the code says that they scanned it: it ends for both, and the
/// user is never asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_scan_without_the_secret_ends_it_for_both() {
    let Some(lab) = lab() else { return };
    let dir = tempfile::tempdir().unwrap();
    let own = Two::devices(&lab, [&lab, &lab], &dir, "codeguess", [true, false]).await;
    let people = Two::people(
        &lab,
        [&lab, &lab],
        &dir,
        ["codewolf", "codeyuna"],
        [true, false],
    )
    .await;
    for mut two in [own, people] {
        let code = two.choose().await.other.0.unwrap();
        let guess: Base64 = Base64::new(vec![7; 16]);
        let start = json!({
            "from_device": two.asker.app.device_id(),
            "method": "m.reciprocate.v1",
            "secret": guess.encode(),
        });
        let mut stages = two.other.stage.clone();
        let other = tokio::spawn(async move {
            while stages.changed().await.is_ok() {
                match *stages.borrow_and_update() {
                    Verification::TheyScanned => return true,
                    Verification::Cancelled { .. } => return false,
                    _ => {}
                }
            }
            true
        });
        say(
            &lab,
            &two,
            &two.asker,
            &two.other,
            "m.key.verification.start",
            &flow_of(&code),
            start,
        )
        .await;
        assert_eq!(
            two.other.cancelled("a wrong secret").await,
            (MISMATCH.to_owned(), true)
        );
        assert_eq!(
            two.asker.cancelled("a wrong secret, there").await,
            (MISMATCH.to_owned(), false)
        );
        assert!(!other.await.unwrap(), "the user was asked");
        two.end().await;
        // Nothing of it is in the way of the next.
        let code = two.choose().await.other.0.unwrap();
        scanned_and_done(&mut two.asker, &mut two.other, &code).await;
    }
}

/// The word that a person's device scanned the code comes in their room before the key that
/// reads it (theirs is a new one: a device of the other person has just gone). Read late, it
/// cannot be answered any more; the verification is called off and asked again by itself, and
/// the new code does.
#[tokio::test(flavor = "multi_thread")]
async fn a_scan_that_arrives_before_its_key_is_asked_again() {
    let Some(lab) = lab() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let urls = [lab.as_str(), proxy.url()];
    let mut two = Two::people(&lab, urls, &dir, ["codewendel", "codeyentl"], [true, false]).await;
    let name = two.other.user.localpart().to_owned();
    let second = Side::new(&lab, &dir, &name, false).await;
    let devices = async |app: &App, user: &OwnedUserId| {
        let encryption = app.client().encryption();
        encryption
            .get_user_devices(user)
            .await
            .unwrap()
            .devices()
            .count()
    };
    let knows = async |two: &Two, wanted: usize| {
        let started = std::time::Instant::now();
        while devices(&two.asker.app, &two.other.user).await != wanted {
            assert!(started.elapsed() < TIMEOUT, "never {wanted} devices");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let code = two.choose().await.other.0.unwrap();
    knows(&two, 2).await;
    let second_device = second.app.device_id();
    two.other
        .app
        .sign_out_devices(&[second_device.to_owned()], PASSWORD)
        .await
        .unwrap();
    knows(&two, 1).await;

    let key = json!({
        "path": SYNC, "body": ENCRYPTION, "token": token(&two.other.app),
        "response": r"m\.room\.encrypted",
    });
    let held = proxy
        .add(&with(&key, json!({ "action": "hold", "times": 1 })))
        .await;
    // (The sync that waits for the room's news now, or the next one, brings the word.)
    let rooms = json!({ "path": SYNC, "body": ROOMS, "token": token(&two.other.app) });
    let asked = proxy.log(&rooms).await;
    let since = asked.last().map_or(0, |last| {
        last.id - u64::from(last.state != "done" && last.state != "gone")
    });
    assert!(two.asker.scan(&code).await);
    two.asker.at(Verification::WeScanned, "it worked").await;
    proxy
        .wait_for("the key, kept at the proxy", &key, |answers| {
            answers.iter().any(|a| a.state == "held").then_some(())
        })
        .await;
    // Not before the word is there is the key let go: the server took seconds over it in a
    // full run (2026-12-26), and with the key there first it is simply read.
    let brings = json!({ "since": since, "response": r"m\.room\.encrypted" });
    proxy
        .wait_for("the word, unread", &with(&rooms, brings), |answers| {
            answers.iter().any(|a| a.state == "done").then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(matches!(
        *two.other.stage.borrow(),
        Verification::Choosing { .. }
    ));
    proxy.release(held).await;

    // The other's "accept" holds for the request that takes its place.
    let newer = wait_for(&mut two.other.stage, "a new code", |stage| match stage {
        Verification::Choosing {
            code: Some(now), ..
        } if now.0 != code => Some(now.0.clone()),
        _ => None,
    })
    .await;
    two.asker.choosing("the choice again").await;
    scanned_and_done(&mut two.asker, &mut two.other, &newer).await;
}

/// The secret in a code proves that it was scanned: whoever reads it elsewhere could say so
/// without having seen the screen. It is in nothing that the core or the SDK logs, at the
/// finest level.
#[tokio::test(flavor = "multi_thread")]
async fn the_secret_in_a_code_is_in_no_log() {
    let Some(lab) = lab() else { return };
    let Some(logged) = LOGGED.get() else { return };
    let dir = tempfile::tempdir().unwrap();
    let own = Two::devices(&lab, [&lab, &lab], &dir, "codelog", [true, true]).await;
    let people = Two::people(
        &lab,
        [&lab, &lab],
        &dir,
        ["codewiebe", "codeyana"],
        [true, true],
    )
    .await;
    for mut two in [own, people] {
        let shown = two.choose().await;
        let (scanned, unused) = (shown.other.0.unwrap(), shown.asker.0.unwrap());
        scanned_and_done(&mut two.asker, &mut two.other, &scanned).await;
        two.end().await;
        let log = String::from_utf8_lossy(&logged.0.lock().unwrap()).into_owned();
        // (The log is there, and is about this.)
        assert!(log.contains(&flow_of(&scanned)), "the flow is in the log");
        for code in [scanned, unused] {
            let secret = secret_of(&code);
            assert!(secret.len() >= 8);
            let written: Base64<Standard, _> = Base64::new(secret);
            let listed = format!("{secret:?}");
            for form in [written.encode(), listed.trim_matches(['[', ']']).to_owned()] {
                let line = log.lines().find(|line| line.contains(&form));
                assert!(line.is_none(), "the secret is logged: {}", line.unwrap());
            }
        }
    }
}
