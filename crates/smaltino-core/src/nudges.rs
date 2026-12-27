//! Waking this device's encryption sync, for when the server does not.
//!
//! What devices send one another (the steps of a verification, the keys to messages, the account's
//! secrets, the keys of a call) comes with the encryption sync, whose requests wait at the server
//! for up to thirty seconds and are to be answered the moment something is there. Synapse now and
//! then does not: of messages sent side by side to twenty users, 2 in 100 came only once the
//! request had run out, up to 40 seconds late (1.167.1, measured on 26 December 2026 without any
//! app; Asaroton: none). The app stands still meanwhile. One more message to the same device
//! brought what was missed at once (15 of 15). So a device sends itself one, a nudge: a to-device
//! event of our own that says nothing.
//!
//! Nudges go out:
//!
//! - where the SDK has something queued that leaves only with the sync's next request
//!   ([`Nudges::nudge`]). One that is not back within [`BACK_WITHIN`] was itself missed, and goes
//!   again, [`AGAIN_AT_MOST`] times ([`Nudges::repeat_lost`]);
//! - while this device waits for something that comes with the sync, after pauses that whoever waits
//!   names, and no more than those ([`Nudges::until`], [`Nudges::while_it_stands`]): a step of a
//!   verification and the secrets after one (`verification.rs`), the key to a message and those of
//!   a call (`late_keys.rs`).
//!
//! Those who wait at the same time share their nudges: a pause counts from the last one, whoever
//! sent it. With nothing waited for no clock runs here. Nor does a nudge go out while the device
//! does not sync (stopped, paused, offline, its session ended): what waits for one then waits for
//! the sync, whose first request brings all there is.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use matrix_sdk::{
    Client,
    config::RequestConfig,
    ruma::{
        MilliSecondsSinceUnixEpoch, TransactionId,
        api::client::to_device::send_event_to_device,
        events::{AnyToDeviceEventContent, ToDeviceEvent, macros::EventContent},
        serde::Raw,
        to_device::DeviceIdOrAllDevices,
    },
    sleep::sleep,
};
use matrix_sdk_ui::sync_service::{State, SyncService};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::{Subscription, pause::Pausing};

/// The type of the to-device event this device sends itself.
const NUDGE_EVENT_TYPE: &str = "net.oele.smaltino.nudge";

/// That event as it comes back.
#[derive(Clone, Debug, Deserialize, Serialize, EventContent)]
#[ruma_event(type = "net.oele.smaltino.nudge", kind = ToDevice)]
struct NudgeEventContent {
    /// Which nudge it is: a higher number than that of any before it. (Those of before
    /// 27 December 2026 have none.)
    #[serde(default)]
    number: u64,
}

/// How long a nudge may take to come back before it goes again. It takes well under a second
/// as a rule.
const BACK_WITHIN: Duration = Duration::from_secs(3);

/// How often a nudge that does not come back goes again.
const AGAIN_AT_MOST: u32 = 3;

/// How long [`Nudges::nudge_through`] waits for a nudge to come back.
const THROUGH_WITHIN: Duration = Duration::from_secs(2);

/// How long the server may take to accept a nudge: what this device has to send in a
/// verification waits for it (see [`Nudges::sending`]).
const ACCEPTED_WITHIN: Duration = Duration::from_secs(10);

/// The nudges of an app, with what sends them by itself for as long as the app is there.
pub(crate) struct Nudging {
    pub(crate) nudges: Arc<Nudges>,
    /// Those that were lost, sent again ([`Nudges::repeat_lost`]); those for the keys to messages
    /// that came before them (`late_keys.rs`); and those for the devices of people newly followed
    /// (`key_queries.rs`).
    _by_itself: [Subscription; 3],
}

impl Nudging {
    pub(crate) fn begin(client: &Client, sync: &Arc<SyncService>, pausing: &Arc<Pausing>) -> Self {
        let nudges = Nudges::new(client, sync, pausing);
        Self {
            _by_itself: [
                nudges.repeat_lost(),
                crate::late_keys::of_messages(client, &nudges),
                crate::key_queries::ask_at_once(client, &nudges),
            ],
            nudges,
        }
    }
}

pub(crate) struct Nudges {
    client: Client,
    sync: Arc<SyncService>,
    pausing: Arc<Pausing>,
    /// See [`Self::sending`].
    sending: tokio::sync::Mutex<()>,
    /// The number of the last nudge that went out.
    sent: watch::Sender<u64>,
    /// That of the last one that came back.
    back: watch::Sender<u64>,
}

impl Nudges {
    // In the browser nothing here is `Send`, and nothing needs to be: there is one thread.
    #[allow(clippy::arc_with_non_send_sync)]
    pub(crate) fn new(
        client: &Client,
        sync: &Arc<SyncService>,
        pausing: &Arc<Pausing>,
    ) -> Arc<Self> {
        // (From the time on, so that one of an earlier run of the app, still at the server, is not
        // taken for one of this run.)
        let before_the_first = MilliSecondsSinceUnixEpoch::now().0.into();
        let nudges = Arc::new(Self {
            client: client.clone(),
            sync: sync.clone(),
            pausing: pausing.clone(),
            sending: tokio::sync::Mutex::new(()),
            sent: watch::Sender::new(before_the_first),
            back: watch::Sender::new(before_the_first),
        });
        // The client keeps its event handlers, so the handler must not keep the client.
        let weak = Arc::downgrade(&nudges);
        client.add_event_handler(move |event: ToDeviceEvent<NudgeEventContent>| {
            if let Some(nudges) = weak.upgrade() {
                nudges.back.send_if_modified(|last| {
                    let is_newer = event.content.number > *last;
                    *last = event.content.number.max(*last);
                    is_newer
                });
            }
            async {}
        });
        nudges
    }

    /// Held while a message of a verification is being sent, so that no nudge flushes a
    /// queued answer meanwhile. Such an answer must not overtake the message being sent: the
    /// other's MAC can arrive while our own MAC is still on its way, and the `done` it queues
    /// would then reach the room before our MAC, where their SAS waits for a `done` that it
    /// has already seen (1 in 40 runs before this). That alone did not stop the SDK's own
    /// sync loop from sending the done, in a room or to a device; since 2026-12-01 the SDK
    /// keeps it until our MAC is sent (vendor/README.md), and this stays as a second guard.
    pub(crate) async fn sending(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.sending.lock().await
    }

    /// Makes the SDK send what its crypto machine has queued, once nothing of ours is in
    /// flight ([`Self::sending`]). A verification message that answers one received in a room
    /// (the key after an accept, the done after a mac) is queued for the next request of the
    /// encryption sync, and the SDK sends that request only once the current long poll has
    /// returned: up to 30 seconds later, at every step. A to-device event to this very device
    /// returns that poll at once. (matrix-sdk 0.20 sends what an answer of the encryption sync
    /// makes due right after it, #6753, but a room's messages come with the room list's sync,
    /// whose answers send nothing: without this, a verification with another person stayed at
    /// its start in the lab, 2026-12-01.) Also what has the devices of people newly followed
    /// asked for at once (`key_queries.rs`).
    pub(crate) async fn nudge(&self) {
        let _sending = self.sending().await;
        self.send().await;
    }

    /// [`Self::nudge`], and then waits until the nudge has come back: by then the encryption
    /// sync has sent everything that was queued when the nudge left, the queries for keys
    /// among it.
    pub(crate) async fn nudge_through(&self) {
        let mut back = self.back.subscribe();
        self.nudge().await;
        let number = *self.sent.borrow();
        tokio::select! {
            _ = back.wait_for(|back| *back >= number) => {}
            () = sleep(THROUGH_WITHIN) => tracing::debug!("a nudge did not come back in time"),
        }
    }

    /// Sends what was not heard back of once more, for as long as the subscription is kept:
    /// one watch over all nudges, however many are asked for at once.
    pub(crate) fn repeat_lost(self: &Arc<Self>) -> Subscription {
        let (sent, back) = (self.sent.subscribe(), self.back.subscribe());
        let nudges = self.clone();
        Subscription::spawn(repeat_lost(sent, back, move |seen| {
            let nudges = nudges.clone();
            async move {
                // (Not syncing, it would not come back.)
                let syncs = nudges.is_syncing();
                if syncs {
                    tracing::debug!("a nudge did not come back; sending another");
                    nudges.again(seen).await;
                }
                syncs
            }
        }))
    }

    /// For somebody who waits for something that comes with the encryption sync: nudges after
    /// each of `pauses`, until `is_there` says that it has come.
    pub(crate) async fn until<There: Future<Output = bool>>(
        &self,
        pauses: impl IntoIterator<Item = Duration>,
        is_there: impl Fn() -> There,
    ) {
        after_each(pauses, self.sent.subscribe(), async |seen| {
            self.syncing().await;
            let waits = !is_there().await;
            if waits {
                self.again(seen).await;
            }
            waits
        })
        .await;
    }

    /// For as long as `stage` stands as it does, nudges after each of the pauses that `pauses`
    /// gives for it; anew at every change, while the subscription is kept.
    pub(crate) fn while_it_stands<T: Send + Sync + 'static>(
        self: &Arc<Self>,
        stage: watch::Receiver<T>,
        pauses: fn(&T) -> Vec<Duration>,
    ) -> Subscription {
        let nudges = self.clone();
        Subscription::spawn(at_every_change(stage, move |stage| {
            let (nudges, pauses) = (nudges.clone(), pauses(stage));
            async move {
                nudges.until(pauses, || std::future::ready(false)).await;
            }
        }))
    }

    fn is_syncing(&self) -> bool {
        self.pausing.is_awake() && matches!(self.sync.state().get(), State::Running)
    }

    /// Returns once the device syncs: at once, most of the time.
    async fn syncing(&self) {
        let mut states = self.sync.state();
        loop {
            // (It stops the sync, which starts again after it.)
            self.pausing.over().await;
            if matches!(states.get(), State::Running) {
                return;
            }
            if states.next().await.is_none() {
                // There is no more of this app.
                std::future::pending::<()>().await;
            }
        }
    }

    /// [`Self::nudge`], unless another has gone out since the one numbered `seen`.
    async fn again(&self, seen: u64) {
        let _sending = self.sending().await;
        if *self.sent.borrow() == seen {
            self.send().await;
        }
    }

    /// Sends a nudge, where the device syncs. With [`Self::sending`] held.
    async fn send(&self) {
        let (Some(user), Some(device)) = (self.client.user_id(), self.client.device_id()) else {
            return;
        };
        if !self.is_syncing() {
            return;
        }
        let number = *self.sent.borrow() + 1;
        let content = Raw::<AnyToDeviceEventContent>::from_json(
            serde_json::value::to_raw_value(&NudgeEventContent { number }).expect("a number"),
        );
        let mut messages = send_event_to_device::v3::Messages::new();
        messages.insert(
            user.to_owned(),
            BTreeMap::from([(DeviceIdOrAllDevices::DeviceId(device.to_owned()), content)]),
        );
        let request = send_event_to_device::v3::Request::new_raw(
            NUDGE_EVENT_TYPE.into(),
            TransactionId::new(),
            messages,
        );
        // (Said before it leaves: it can be back before the server has answered. One that did
        // not get there is not back in time, and goes again: the SDK need not try.)
        self.sent.send_replace(number);
        let once = RequestConfig::new()
            .disable_retry()
            .timeout(ACCEPTED_WITHIN);
        if let Err(e) = self.client.send(request).with_request_config(once).await {
            tracing::warn!("could not nudge the encryption sync: {e}");
        }
    }
}

/// Has a nudge that is not back in time followed by another: `again`, given the number of the last
/// one that went out (`sent`), sends it, or says that this is of no use now. `back`: the number of
/// the last one that came back.
async fn repeat_lost<Sent: Future<Output = bool>>(
    mut sent: watch::Receiver<u64>,
    mut back: watch::Receiver<u64>,
    again: impl Fn(u64) -> Sent,
) {
    // (Until the first one no clock runs, nor between one that is back and the next.)
    while sent.changed().await.is_ok() {
        for repeats in 0..=AGAIN_AT_MOST {
            let last = *sent.borrow_and_update();
            tokio::select! {
                _ = back.wait_for(|back| *back >= last) => break,
                () = sleep(BACK_WITHIN) => {}
            }
            if repeats == AGAIN_AT_MOST || !again(last).await {
                break;
            }
        }
    }
}

/// Calls `again` after each of `pauses`, with the number of the last nudge that went out (`sent`),
/// until it says that nothing is waited for any more. A nudge that another sends meanwhile takes
/// the place of the one after that pause.
async fn after_each<Waits: Future<Output = bool>>(
    pauses: impl IntoIterator<Item = Duration>,
    mut sent: watch::Receiver<u64>,
    again: impl Fn(u64) -> Waits,
) {
    for pause in pauses {
        let last = *sent.borrow_and_update();
        tokio::select! {
            another = sent.changed() => if another.is_err() { return },
            () = sleep(pause) => if !again(last).await { return },
        }
    }
}

/// Does `work` for what `stage` is now, from the start again whenever that changes.
async fn at_every_change<T, Work: Future<Output = ()>>(
    mut stage: watch::Receiver<T>,
    work: impl Fn(&T) -> Work,
) {
    loop {
        let work = work(&stage.borrow_and_update());
        let work = async {
            work.await;
            // Then nothing, until something changes.
            std::future::pending::<()>().await;
        };
        tokio::select! {
            changed = stage.changed() => if changed.is_err() { return },
            () = work => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::{Ready, ready},
        sync::{Mutex, PoisonError},
        time::Duration,
    };

    use tokio::{sync::watch, time::Instant};

    use super::{after_each, at_every_change, repeat_lost};
    use crate::Verification;

    const NONE: [Duration; 0] = [];

    /// The nudges of a device before a server that brings none back by itself.
    struct Counted {
        sent: watch::Sender<u64>,
        back: watch::Sender<u64>,
        began: Instant,
        /// When one went out that nobody had asked for, in seconds from the beginning.
        repeated: Mutex<Vec<u64>>,
    }

    impl Counted {
        fn new() -> Self {
            Self {
                sent: watch::Sender::new(0),
                back: watch::Sender::new(0),
                began: Instant::now(),
                repeated: Mutex::default(),
            }
        }

        fn nudge(&self) {
            self.sent.send_modify(|number| *number += 1);
        }

        /// As `Nudges::again`.
        fn again(&self, seen: u64) -> Ready<bool> {
            if *self.sent.borrow() == seen {
                self.nudge();
                let mut repeated = self.repeated.lock().unwrap_or_else(PoisonError::into_inner);
                repeated.push(self.began.elapsed().as_secs());
            }
            ready(true)
        }

        /// The one watch over all of them.
        async fn repeat_lost(&self) {
            let (sent, back) = (self.sent.subscribe(), self.back.subscribe());
            repeat_lost(sent, back, |seen| self.again(seen)).await;
        }

        fn repeated(&self) -> Vec<u64> {
            self.repeated.lock().unwrap().clone()
        }
    }

    /// Does `story` beside `nudging`, for an hour after it.
    async fn beside(nudging: impl Future<Output = ()>, story: impl Future<Output = ()>) {
        tokio::select! {
            biased;
            () = nudging => {}
            () = async {
                story.await;
                seconds(3600).await;
            } => {}
        }
    }

    async fn seconds(seconds: u64) {
        tokio::time::sleep(Duration::from_secs(seconds)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_nudge_that_is_back_is_not_repeated() {
        let nudges = Counted::new();
        beside(nudges.repeat_lost(), async {
            for _ in 0..3 {
                nudges.nudge();
                seconds(1).await;
                nudges.back.send_replace(*nudges.sent.borrow());
                seconds(20).await;
            }
        })
        .await;
        assert!(nudges.repeated().is_empty(), "{:?}", nudges.repeated());
    }

    #[tokio::test(start_paused = true)]
    async fn nudges_that_do_not_come_back_are_repeated_a_few_times_together() {
        let nudges = Counted::new();
        beside(nudges.repeat_lost(), async {
            for _ in 0..5 {
                nudges.nudge();
            }
        })
        .await;
        assert_eq!(nudges.repeated(), [3, 6, 9]);

        // The next one asked for has as many; and none once one of them is back.
        let nudges = Counted::new();
        beside(nudges.repeat_lost(), async {
            nudges.nudge();
            seconds(100).await;
            nudges.nudge();
            seconds(4).await;
            nudges.back.send_replace(*nudges.sent.borrow());
        })
        .await;
        assert_eq!(nudges.repeated(), [3, 6, 9, 103]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_nudge_is_not_repeated_while_the_device_does_not_sync() {
        let nudges = Counted::new();
        let asked = Mutex::new(0);
        let (sent, back) = (nudges.sent.subscribe(), nudges.back.subscribe());
        let offline = |_| {
            *asked.lock().unwrap() += 1;
            ready(false)
        };
        beside(repeat_lost(sent, back, offline), async {
            nudges.nudge();
        })
        .await;
        assert_eq!(*asked.lock().unwrap(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn who_waits_nudges_after_its_pauses_and_no_more() {
        let nudges = Counted::new();
        let pauses = [3, 3, 10].map(Duration::from_secs);
        let waiting = after_each(pauses, nudges.sent.subscribe(), |seen| nudges.again(seen));
        waiting.await;
        assert_eq!(nudges.repeated(), [3, 6, 16]);

        // Another's nudge takes the place of the first, and the next pause counts from it.
        let nudges = Counted::new();
        let waiting = after_each(pauses, nudges.sent.subscribe(), |seen| nudges.again(seen));
        tokio::join!(waiting, async {
            seconds(2).await;
            nudges.nudge();
        });
        assert_eq!(nudges.repeated(), [5, 15]);

        // It ends with what was waited for.
        let nudges = Counted::new();
        after_each(pauses, nudges.sent.subscribe(), async |seen| {
            nudges.again(seen).await;
            nudges.repeated().len() < 2
        })
        .await;
        assert_eq!(nudges.repeated(), [3, 6]);
    }

    /// What waits and what looks for lost ones have the same moment for it: one goes.
    #[tokio::test(start_paused = true)]
    async fn who_waits_shares_the_nudges_that_are_repeated() {
        let nudges = Counted::new();
        nudges.nudge();
        let pauses = [Duration::from_secs(3); 5];
        let waiting = || after_each(pauses, nudges.sent.subscribe(), |seen| nudges.again(seen));
        beside(nudges.repeat_lost(), async {
            nudges.nudge();
            tokio::join!(waiting(), waiting());
        })
        .await;
        let repeated = nudges.repeated();
        assert!(
            repeated.windows(2).all(|two| two[1] - two[0] == 3),
            "{repeated:?}"
        );
        // (Five for those who wait, and then those of the watch alone.)
        assert!((6..=8).contains(&repeated.len()), "{repeated:?}");
    }

    /// The stages of a verification, in the order of an ordinary one, but for the user of each
    /// device, who takes a while.
    #[tokio::test(start_paused = true)]
    async fn a_verification_nudges_while_the_other_side_has_something_to_do() {
        let nudges = Counted::new();
        let stage = watch::Sender::new(Verification::Idle);
        let during = at_every_change(stage.subscribe(), |stage: &Verification| {
            let pauses = stage.nudged_after();
            after_each(pauses, nudges.sent.subscribe(), |seen| nudges.again(seen))
        });
        let waiting = Verification::Waiting {
            user_id: String::new(),
            user_name: None,
            is_self: true,
        };
        let comparing = Verification::Comparing {
            emoji: Vec::new(),
            numbers: Vec::new(),
        };
        beside(during, async {
            seconds(100).await;
            for (now, lasts) in [
                (waiting, 20),
                (Verification::Starting, 2),
                (comparing, 200),
                (Verification::Confirmed, 7),
                (Verification::Done, 100),
            ] {
                stage.send_replace(now);
                seconds(lasts).await;
            }
            stage.send_replace(Verification::Idle);
        })
        .await;
        assert_eq!(nudges.repeated(), [105, 115, 325, 328]);
    }

    /// Where nothing more comes from the other side, it ends.
    #[test]
    fn a_step_of_a_verification_is_not_nudged_for_without_end() {
        let of_a_device = Verification::Starting.nudged_after();
        assert_eq!(of_a_device.iter().sum::<Duration>().as_secs(), 60);
        assert_eq!(of_a_device.len(), 20);
        let of_a_person = Verification::WeScanned.nudged_after();
        let of_a_person: Vec<_> = of_a_person.iter().map(Duration::as_secs).collect();
        assert_eq!(of_a_person[..5], [5, 10, 20, 40, 60]);
        assert_eq!(of_a_person.len(), 12);
        assert!(of_a_person.iter().sum::<u64>() <= 600);
        assert_eq!(Verification::Idle.nudged_after(), NONE);
        assert_eq!(Verification::TheyScanned.nudged_after(), NONE);
    }
}
