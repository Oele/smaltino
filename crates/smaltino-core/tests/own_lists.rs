//! The user's own lists of conversations (`own_lists.rs`), against a lab server:
//! `SMALTINO_LAB_URL=... cargo test -p smaltino-core --test own_lists`.

mod common;

use common::{channel, lab_url, register, run, syncing, wait_for};
use matrix_sdk::ruma::RoomId;
use serde_json::json;
use smaltino_core::{App, Error, OwnList, StoreConfig};

const PASSWORD: &str = "lists-secret-1";

/// The lists as "name: how many rooms".
fn told(lists: &[OwnList]) -> Vec<String> {
    lists
        .iter()
        .map(|list| format!("{}: {}", list.name, list.room_ids.len()))
        .collect()
}

/// The user's own tags of a room, as the server has them.
async fn tags_at_server(lab: &str, app: &App, room: &str) -> Vec<String> {
    let url = format!(
        "{lab}/_matrix/client/v3/user/{}/rooms/{room}/tags",
        app.user_id()
    );
    let answer: serde_json::Value = reqwest::Client::new()
        .get(url)
        .bearer_auth(common::token(app))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut tags: Vec<String> = answer["tags"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    tags.sort();
    tags
}

/// A list is made, filled, renamed, ordered and deleted on one device and shows the same on
/// another; its rooms carry the tag that the specification has for it, and only that.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_list_made_on_one_device_is_there_on_another() {
    let Some(lab) = lab_url() else { return };
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = |dir: &tempfile::TempDir| StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("lister{}", run());
    register(&lab, &name, PASSWORD).await;
    let (one, _one_sub, _) = syncing(&store(&here), &lab, &name, PASSWORD).await;
    let mut rooms = Vec::new();
    for named in ["Kiln", "Glaze", "Wheel"] {
        rooms.push(
            one.create_room(Some(named), &[], false, None)
                .await
                .unwrap(),
        );
    }
    let (other, _other_sub, mut other_rooms) = syncing(&store(&there), &lab, &name, PASSWORD).await;
    wait_for(&mut other_rooms, "the rooms on the other device", |all| {
        (all.len() == 3).then_some(())
    })
    .await;
    let (on_one, mut at_one) = channel::<Vec<OwnList>>();
    let _one_lists = one.subscribe_own_lists(on_one).await;
    let (on_other, mut at_other) = channel::<Vec<OwnList>>();
    let _other_lists = other.subscribe_own_lists(on_other).await;
    let are = |wanted: &'static [&'static str]| {
        move |lists: &Vec<OwnList>| (told(lists) == wanted).then_some(())
    };

    // One with two rooms in it, and one with nothing yet.
    let made = one
        .make_own_list("  Pottery ", rooms[..2].to_vec())
        .await
        .unwrap();
    assert_eq!(made, "Pottery");
    one.make_own_list("Müsli 🥣", Vec::new()).await.unwrap();
    for at in [&mut at_one, &mut at_other] {
        wait_for(at, "both lists", are(&["Pottery: 2", "Müsli 🥣: 0"])).await;
    }
    assert_eq!(tags_at_server(&lab, &one, &rooms[0]).await, ["u.Pottery"]);
    assert_eq!(tags_at_server(&lab, &one, &rooms[2]).await, [""; 0]);

    // A name that is taken, whatever its case, and one that is none.
    for (name, taken) in [("pottery", true), ("  ", false)] {
        let refused = other.make_own_list(name, Vec::new()).await.unwrap_err();
        assert!(
            matches!(
                (&refused, taken),
                (Error::ListNameTaken, true) | (Error::ListName, false)
            ),
            "{name:?}: {refused:?}"
        );
    }

    // On the other device: what is in it chosen anew, renamed, and put last. The first one
    // that is shown there is not chosen; the second was not shown, and stays.
    other
        .choose_in_own_list(
            "Pottery",
            vec![rooms[0].clone(), rooms[2].clone()],
            vec![rooms[2].clone()],
        )
        .await
        .unwrap();
    other
        .rename_own_list("Pottery", "Clay and fire")
        .await
        .unwrap();
    other
        .order_own_lists(vec!["Müsli 🥣".to_owned(), "Clay and fire".to_owned()])
        .await
        .unwrap();
    for at in [&mut at_one, &mut at_other] {
        let lists = wait_for(at, "renamed, and in the other order", |lists| {
            (told(lists) == ["Müsli 🥣: 0", "Clay and fire: 2"]).then(|| lists.clone())
        })
        .await;
        let mut held = lists[1].room_ids.clone();
        held.sort();
        let mut wanted = rooms[1..].to_vec();
        wanted.sort();
        assert_eq!(held, wanted);
    }
    assert_eq!(tags_at_server(&lab, &one, &rooms[0]).await, [""; 0]);
    assert_eq!(
        tags_at_server(&lab, &one, &rooms[1]).await,
        ["u.Clay and fire"]
    );

    // A room that is left is in it no more; a list that is deleted leaves its rooms alone.
    one.leave_room(&rooms[1]).await.unwrap();
    for at in [&mut at_one, &mut at_other] {
        wait_for(
            at,
            "without the room that was left",
            are(&["Müsli 🥣: 0", "Clay and fire: 1"]),
        )
        .await;
    }
    one.delete_own_list("Clay and fire").await.unwrap();
    for at in [&mut at_one, &mut at_other] {
        wait_for(at, "the list gone", are(&["Müsli 🥣: 0"])).await;
    }
    assert_eq!(tags_at_server(&lab, &one, &rooms[2]).await, [""; 0]);
}

/// A tag that another app gave a room is a list here too. And a list whose renaming was broken
/// off shows as renamed, whatever the tags still say, until the next change goes on with it.
#[tokio::test(flavor = "multi_thread")]
async fn another_apps_tag_is_a_list_and_a_renaming_broken_off_goes_on() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("tagger{}", run());
    register(&lab, &name, PASSWORD).await;
    let (app, _sub, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let mut rooms = Vec::new();
    for named in ["Kiln", "Glaze"] {
        rooms.push(
            app.create_room(Some(named), &[], false, None)
                .await
                .unwrap(),
        );
    }
    let (on_lists, mut lists) = channel::<Vec<OwnList>>();
    let _lists = app.subscribe_own_lists(on_lists).await;
    for room in &rooms {
        let room = app
            .client()
            .get_room(&RoomId::parse(room).unwrap())
            .unwrap();
        let tag = "u.Choir".parse().unwrap();
        room.set_tag(
            matrix_sdk::ruma::events::tag::TagName::User(tag),
            matrix_sdk::ruma::events::tag::TagInfo::new(),
        )
        .await
        .unwrap();
    }
    wait_for(&mut lists, "the other app's list", |lists| {
        (told(lists) == ["Choir: 2"]).then_some(())
    })
    .await;

    // As an app leaves it that ended right after it wrote down the new name.
    app.client()
        .account()
        .set_account_data_raw(
            "net.oele.smaltino.lists".into(),
            matrix_sdk::ruma::serde::Raw::new(&json!({
                "lists": ["Singing"], "given_up": { "Choir": "Singing" },
            }))
            .unwrap()
            .cast_unchecked(),
        )
        .await
        .unwrap();
    wait_for(&mut lists, "the new name, for the old tags", |lists| {
        (told(lists) == ["Singing: 2"]).then_some(())
    })
    .await;
    assert_eq!(tags_at_server(&lab, &app, &rooms[0]).await, ["u.Choir"]);

    // The old name is free again once that is done.
    app.make_own_list("Choir", vec![rooms[1].clone()])
        .await
        .unwrap();
    wait_for(&mut lists, "both", |lists| {
        (told(lists) == ["Singing: 2", "Choir: 1"]).then_some(())
    })
    .await;
    assert_eq!(tags_at_server(&lab, &app, &rooms[0]).await, ["u.Singing"]);
    assert_eq!(
        tags_at_server(&lab, &app, &rooms[1]).await,
        ["u.Choir", "u.Singing"]
    );
}
