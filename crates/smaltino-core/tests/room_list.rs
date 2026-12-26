//! What the list says of itself for the three apps to do the same with: whether
//! the invitations are folded away (`src/invites.rs`).
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set.

use smaltino_core::{App, Membership, RoomList, RoomListHandle, StoreConfig};
use tokio::sync::watch;

mod common;
use common::{
    api_create_encrypted_room, channel, find, lab_url, register, run, sign_in, token, wait_for,
};

const PASSWORD: &str = "list-secret-1";

fn store_in(dir: &tempfile::TempDir) -> StoreConfig {
    StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    }
}

fn listed(app: &App) -> (RoomListHandle, watch::Receiver<RoomList>) {
    let (on_list, list) = channel::<RoomList>();
    (app.subscribe_rooms(Box::new(on_list)), list)
}

/// Waits until the list has these invitations and no other, and says whether they are folded away.
async fn invited(list: &mut watch::Receiver<RoomList>, what: &str, rooms: &[&str]) -> bool {
    wait_for(list, what, |list| {
        let mut now: Vec<&str> = list
            .rooms
            .iter()
            .filter(|room| room.membership == Membership::Invited)
            .map(|room| room.id.as_str())
            .collect();
        let mut wanted = rooms.to_vec();
        now.sort_unstable();
        wanted.sort_unstable();
        (now == wanted).then_some(list.invitations_folded)
    })
    .await
}

async fn folded(list: &mut watch::Receiver<RoomList>, what: &str, wanted: bool) {
    wait_for(list, what, |list| {
        (list.invitations_folded == wanted).then_some(())
    })
    .await;
}

/// The invitations stand open by themselves. Folded away they stay so, over a new start of the app
/// and while one of them is answered, until one comes that was not among them.
#[tokio::test(flavor = "multi_thread")]
async fn invitations_stand_open_until_folded_away_and_again_for_a_new_one() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (ada, bo) = (format!("listada{}", run()), format!("listbo{}", run()));
    let me = register(&lab, &ada, PASSWORD).await;
    register(&lab, &bo, PASSWORD).await;
    let ada = sign_in(&store, &lab, &ada, PASSWORD).await;
    let bo = sign_in(&store, &lab, &bo, PASSWORD).await;
    let invites = async |name: &str| api_create_encrypted_room(&lab, &token(&bo), name, &me).await;
    let (handle, mut list) = listed(&ada);
    ada.start_sync().await;

    let kiln = invites("Kiln").await;
    assert!(!invited(&mut list, "the first", &[&kiln]).await);
    ada.fold_invitations(true).await.unwrap();
    folded(&mut list, "folded away", true).await;

    // A new start: folded from the first word of it.
    let session = ada.session().clone();
    drop((handle, list));
    ada.put_away().await.unwrap();
    drop(ada);
    let ada = App::restore(session, None).await.unwrap();
    let (_handle, mut list) = listed(&ada);
    assert!(invited(&mut list, "after a new start", &[&kiln]).await);
    ada.start_sync().await;

    // A new one: open again, and folded away with that one among them.
    let glaze = invites("Glaze").await;
    assert!(!invited(&mut list, "a second", &[&kiln, &glaze]).await);
    ada.fold_invitations(true).await.unwrap();
    folded(&mut list, "folded away again", true).await;
    // One answered: the other stays as it was. The same room again is a new one.
    ada.leave_room(&glaze).await.unwrap();
    assert!(invited(&mut list, "one declined", &[&kiln]).await);
    let (_his, mut theirs) = listed(&bo);
    bo.start_sync().await;
    wait_for(&mut theirs, "the room at who asked", |list| {
        find(&list.rooms, &glaze).map(|_| ())
    })
    .await;
    bo.invite(&glaze, me.as_str()).await.unwrap();
    assert!(!invited(&mut list, "invited once more", &[&kiln, &glaze]).await);

    // Opened by the user, they stay so.
    ada.fold_invitations(true).await.unwrap();
    folded(&mut list, "folded away a third time", true).await;
    ada.fold_invitations(false).await.unwrap();
    folded(&mut list, "opened", false).await;
    for app in [ada, bo] {
        app.logout().await.unwrap();
    }
}
