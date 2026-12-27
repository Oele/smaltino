//! What becomes of those who listen to the SDK's crypto machine when it is made anew, as it is in
//! the app after another process had its stores: the extension that shows notifications on an
//! iPhone. (A change of ours to the SDK, vendor/README.md.) With a server, in `tests/lab.rs`:
//! `a_key_that_comes_late_is_heard_of_after_another_process_had_the_store`.

use std::{collections::BTreeMap, pin::pin, sync::Arc};

use futures_util::{FutureExt, StreamExt};
use matrix_sdk::ruma::{OwnedDeviceId, RoomId, TransactionId, UserId, api::client::keys::get_keys};
use matrix_sdk_crypto::{
    EncryptionSettings, OlmMachine, OlmMachineBuilder, store::MemoryStore,
    types::requests::AnyOutgoingRequest,
};

/// Ben's machine on `store`.
async fn on(store: &Arc<MemoryStore>) -> OlmMachine {
    let user = <&UserId>::try_from("@ben:example.org").unwrap();
    let id = OwnedDeviceId::from("PHONE");
    let builder = OlmMachineBuilder::new(user, &id).with_crypto_store(store.clone());
    builder.build().await.unwrap()
}

/// Has `here` learn of a new device of `name`.
async fn learns_of(here: &OlmMachine, name: &str) {
    let user = UserId::parse(format!("@{name}:example.org")).unwrap();
    let id = OwnedDeviceId::from("WHEEL");
    let requests = OlmMachine::new(&user, &id).await.outgoing_requests().await;
    let keys = requests.unwrap().iter().find_map(|r| match r.request() {
        AnyOutgoingRequest::KeysUpload(upload) => upload.device_keys.clone(),
        _ => None,
    });
    let mut answer = get_keys::v3::Response::new();
    let devices = BTreeMap::from([(id, keys.unwrap())]);
    answer.device_keys.insert(user, devices);
    here.mark_request_as_sent(&TransactionId::new(), &answer)
        .await
        .unwrap();
}

/// Has `here` make a key for a room, and store it.
async fn makes_a_key(here: &OlmMachine, room: &str) {
    let room = RoomId::parse(format!("!{room}:example.org")).unwrap();
    let nobody = std::iter::empty::<&UserId>();
    let shared = here.share_room_key(&room, nobody, EncryptionSettings::default());
    shared.await.unwrap();
}

/// Who listens for keys is told that there is another machine, though somebody follows the
/// devices, which holds on to the old one. Who follows the devices hears of what the new one
/// learns, also after yet another.
#[tokio::test]
async fn a_new_machine_goes_on_with_the_news_of_the_old() {
    let store = Arc::new(MemoryStore::new());
    let first = on(&store).await;
    let mut devices = pin!(first.store().devices_stream());
    let mut identities = pin!(first.store().user_identities_stream());
    let mut keys = pin!(first.store().room_keys_received_stream());
    makes_a_key(&first, "ada").await;
    assert!(matches!(keys.next().now_or_never(), Some(Some(Ok(_)))));
    learns_of(&first, "ada").await;
    let news = devices.next().now_or_never().flatten().expect("Ada");
    assert_eq!(news.new.len(), 1);
    identities.next().now_or_never();

    let mut before = first;
    for name in ["eve", "dirk"] {
        let next = on(&store).await;
        next.take_over_news(&before);
        assert!(
            matches!(keys.next().now_or_never(), Some(None)),
            "nobody is told of the new machine"
        );
        drop(before);
        keys.set(next.store().room_keys_received_stream());
        makes_a_key(&next, name).await;
        assert!(matches!(keys.next().now_or_never(), Some(Some(Ok(_)))));
        learns_of(&next, name).await;
        let news = devices.next().now_or_never().flatten();
        let news = news.unwrap_or_else(|| panic!("no news of {name}"));
        assert!(
            news.new.keys().any(|user| user.localpart() == name),
            "{news:?}"
        );
        assert!(
            matches!(identities.next().now_or_never(), Some(Some(_))),
            "no news of identities"
        );
        before = next;
    }
}
