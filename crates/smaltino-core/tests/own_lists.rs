//! The user's own lists of conversations (`own_lists.rs`), against a lab server:
//! `SMALTINO_LAB_URL=... cargo test -p smaltino-core --test own_lists`.

mod common;

use common::{channel, lab_url, register, run, syncing, wait_for};
use matrix_sdk::ruma::RoomId;
use serde_json::json;
use smaltino_core::{App, Error, OwnList, RoomListFilter, StoreConfig, Subscription};
use tokio::sync::watch;

const PASSWORD: &str = "lists-secret-1";

/// The lists as "name: how many rooms".
fn told(lists: &[OwnList]) -> Vec<String> {
    lists
        .iter()
        .map(|list| format!("{}: {}", list.name, list.room_ids.len()))
        .collect()
}

/// The lists of `app` on a channel the test can wait on.
async fn lists_of(app: &App) -> (Subscription, watch::Receiver<Vec<OwnList>>) {
    let (on_lists, lists) = channel::<Vec<OwnList>>();
    (app.subscribe_own_lists(on_lists).await, lists)
}

/// Waits until the lists are these, as [`told`] has them.
async fn wait_told(at: &mut watch::Receiver<Vec<OwnList>>, what: &str, wanted: &[&str]) {
    wait_for(at, what, |lists| (told(lists) == wanted).then_some(())).await;
}

/// Makes unencrypted rooms with these names.
async fn rooms_of(app: &App, names: &[&str]) -> Vec<String> {
    let mut rooms = Vec::new();
    for name in names {
        rooms.push(app.create_room(Some(name), &[], false, None).await.unwrap());
    }
    rooms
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

/// Waits until the server has these tags of a room: a list that is renamed or deleted has its
/// rooms' tags changed after that was answered.
async fn wait_tags(lab: &str, app: &App, room: &str, wanted: &[&str]) {
    let begun = std::time::Instant::now();
    loop {
        let tags = tags_at_server(lab, app, room).await;
        if tags == wanted {
            return;
        }
        assert!(
            begun.elapsed() < common::TIMEOUT,
            "{tags:?} at the server, not {wanted:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// What the account's data says of the lists, as the server has it.
async fn kept_at_server(lab: &str, app: &App) -> serde_json::Value {
    let url = format!(
        "{lab}/_matrix/client/v3/user/{}/account_data/net.oele.smaltino.lists",
        app.user_id()
    );
    let http = reqwest::Client::new();
    let asked = http.get(url).bearer_auth(common::token(app)).send().await;
    asked.unwrap().json().await.unwrap()
}

fn in_dir(dir: &tempfile::TempDir) -> StoreConfig {
    StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    }
}

/// Gives a room a tag as another app does.
async fn tag_elsewhere(app: &App, room: &str, name: &str) {
    use matrix_sdk::ruma::events::tag::{TagInfo, TagName};
    let room = app.client().get_room(&RoomId::parse(room).unwrap());
    let tag = TagName::User(format!("u.{name}").parse().unwrap());
    room.unwrap().set_tag(tag, TagInfo::new()).await.unwrap();
}

/// Writes the account data as an app leaves it that ended right after it wrote down that
/// "Choir" is "Singing" now, before it changed any room's tag.
async fn renaming_broken_off(app: &App) {
    let kept = json!({ "lists": ["Singing"], "given_up": { "Choir": "Singing" } });
    let kept = matrix_sdk::ruma::serde::Raw::new(&kept).unwrap();
    app.client()
        .account()
        .set_account_data_raw("net.oele.smaltino.lists".into(), kept.cast_unchecked())
        .await
        .unwrap();
}

/// A list is made, filled, renamed, ordered and deleted on one device and shows the same on
/// another; its rooms carry the tag that the specification has for it, and only that.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_list_made_on_one_device_is_there_on_another() {
    let Some(lab) = lab_url() else { return };
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let name = format!("lister{}", run());
    register(&lab, &name, PASSWORD).await;
    let (one, _one_sub, _) = syncing(&in_dir(&here), &lab, &name, PASSWORD).await;
    let rooms = rooms_of(&one, &["Kiln", "Glaze", "Wheel"]).await;
    let (other, _other_sub, mut other_rooms) =
        syncing(&in_dir(&there), &lab, &name, PASSWORD).await;
    wait_for(&mut other_rooms, "the rooms on the other device", |all| {
        (all.len() == 3).then_some(())
    })
    .await;
    let (_one_lists, mut at_one) = lists_of(&one).await;
    let (_other_lists, mut at_other) = lists_of(&other).await;

    // One with two rooms in it, and one with nothing yet.
    assert_eq!(one.make_own_list("  Pottery ").await.unwrap(), "Pottery");
    one.choose_in_own_list("Pottery", rooms.clone(), rooms[..2].to_vec())
        .await
        .unwrap();
    one.make_own_list("Müsli 🥣").await.unwrap();
    for at in [&mut at_one, &mut at_other] {
        wait_told(at, "both lists", &["Pottery: 2", "Müsli 🥣: 0"]).await;
    }
    assert_eq!(tags_at_server(&lab, &one, &rooms[0]).await, ["u.Pottery"]);
    assert_eq!(tags_at_server(&lab, &one, &rooms[2]).await, [""; 0]);

    // A name that is taken, whatever its case, and one that is none.
    let taken = other.make_own_list("pottery").await;
    assert!(matches!(taken, Err(Error::ListNameTaken)), "{taken:?}");
    let taken = other.rename_own_list("Müsli 🥣", "POTTERY").await;
    assert!(matches!(taken, Err(Error::ListNameTaken)), "{taken:?}");
    let none = other.make_own_list("  ").await;
    assert!(matches!(none, Err(Error::ListName)), "{none:?}");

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
    // (Its rooms can still have the old tag here: what is chosen goes by the new name.)
    other
        .choose_in_own_list("Clay and fire", vec![rooms[1].clone()], Vec::new())
        .await
        .unwrap();
    other
        .choose_in_own_list("Clay and fire", rooms[1..2].to_vec(), rooms[1..2].to_vec())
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
    wait_tags(&lab, &one, &rooms[0], &[]).await;
    wait_tags(&lab, &one, &rooms[1], &["u.Clay and fire"]).await;
    wait_tags(&lab, &one, &rooms[2], &["u.Clay and fire"]).await;

    // A room that is left is in it no more, and is passed over where the list is still being
    // edited with it.
    one.leave_room(&rooms[1]).await.unwrap();
    for at in [&mut at_one, &mut at_other] {
        let wanted = ["Müsli 🥣: 0", "Clay and fire: 1"];
        wait_told(at, "without the room that was left", &wanted).await;
    }
    let shown = vec![rooms[1].clone(), rooms[0].clone()];
    one.choose_in_own_list("Clay and fire", shown.clone(), shown)
        .await
        .unwrap();
    for at in [&mut at_one, &mut at_other] {
        let wanted = ["Müsli 🥣: 0", "Clay and fire: 2"];
        wait_told(at, "with the one after it", &wanted).await;
    }

    // A list that is deleted leaves its rooms alone; and its name is let go of.
    one.delete_own_list("Clay and fire").await.unwrap();
    for at in [&mut at_one, &mut at_other] {
        wait_told(at, "the list gone", &["Müsli 🥣: 0"]).await;
    }
    for room in [&rooms[0], &rooms[2]] {
        wait_tags(&lab, &one, room, &[]).await;
    }
    let gone = other
        .choose_in_own_list("Clay and fire", rooms.clone(), rooms.clone())
        .await;
    assert!(matches!(gone, Err(Error::NoSuchList)), "{gone:?}");
    let begun = std::time::Instant::now();
    while kept_at_server(&lab, &one).await != json!({ "lists": ["Müsli 🥣"] }) {
        assert!(begun.elapsed() < common::TIMEOUT, "the name is still kept");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// A tag that another app gave a room is a list here too. And a list whose renaming was broken
/// off shows as renamed, whatever the tags still say; the name it had is had anew only once
/// they are changed.
#[tokio::test(flavor = "multi_thread")]
async fn another_apps_tag_is_a_list_and_a_name_given_up_can_be_had_anew() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("tagger{}", run());
    register(&lab, &name, PASSWORD).await;
    let (app, _sub, _) = syncing(&in_dir(&dir), &lab, &name, PASSWORD).await;
    let rooms = rooms_of(&app, &["Kiln", "Glaze"]).await;
    let (_lists, mut lists) = lists_of(&app).await;
    for room in &rooms {
        tag_elsewhere(&app, room, "Choir").await;
    }
    wait_told(&mut lists, "the other app's list", &["Choir: 2"]).await;

    renaming_broken_off(&app).await;
    wait_told(
        &mut lists,
        "the new name, for the old tags",
        &["Singing: 2"],
    )
    .await;
    assert_eq!(tags_at_server(&lab, &app, &rooms[0]).await, ["u.Choir"]);

    app.make_own_list("Choir").await.unwrap();
    app.choose_in_own_list("Choir", rooms.clone(), rooms[1..].to_vec())
        .await
        .unwrap();
    wait_told(&mut lists, "both", &["Singing: 2", "Choir: 1"]).await;
    assert_eq!(tags_at_server(&lab, &app, &rooms[0]).await, ["u.Singing"]);
    assert_eq!(
        tags_at_server(&lab, &app, &rooms[1]).await,
        ["u.Choir", "u.Singing"]
    );
}

/// A device that has yet to learn of the account's rooms goes on with a renaming that was
/// broken off as one does that knows them: the server is asked which rooms there are, and the
/// name is not let go of before all of them have the new one.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_knows_no_rooms_yet_leaves_none_with_the_old_name() {
    let Some(lab) = lab_url() else { return };
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let name = format!("newcomer{}", run());
    register(&lab, &name, PASSWORD).await;
    let (one, _one_sub, _) = syncing(&in_dir(&here), &lab, &name, PASSWORD).await;
    let rooms = rooms_of(&one, &["Kiln", "Glaze", "Wheel"]).await;
    for room in &rooms[..2] {
        tag_elsewhere(&one, room, "Choir").await;
    }
    renaming_broken_off(&one).await;

    // (It does not sync at all here, and so knows of no room.)
    let other = common::sign_in(&in_dir(&there), &lab, &name, PASSWORD).await;
    assert!(other.client().rooms().is_empty());
    other.make_own_list("Choir").await.unwrap();
    for (room, tags) in rooms.iter().zip([&["u.Singing"][..], &["u.Singing"], &[]]) {
        assert_eq!(tags_at_server(&lab, &one, room).await, tags);
    }
    assert_eq!(
        kept_at_server(&lab, &one).await,
        json!({ "lists": ["Singing", "Choir"] })
    );

    // And a renaming of its own.
    other.rename_own_list("Singing", "Humming").await.unwrap();
    wait_tags(&lab, &one, &rooms[1], &["u.Humming"]).await;
    wait_tags(&lab, &one, &rooms[0], &["u.Humming"]).await;
    let (_one_lists, mut lists) = lists_of(&one).await;
    wait_told(&mut lists, "as it is", &["Humming: 2", "Choir: 0"]).await;
}

/// A device that shows the lists goes on by itself, after a minute, with a renaming that
/// another left half done.
#[tokio::test(flavor = "multi_thread")]
async fn a_renaming_broken_off_is_gone_on_with_by_any_device() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("goeson{}", run());
    register(&lab, &name, PASSWORD).await;
    let (app, _sub, _) = syncing(&in_dir(&dir), &lab, &name, PASSWORD).await;
    let rooms = rooms_of(&app, &["Kiln"]).await;
    let (_lists, mut lists) = lists_of(&app).await;
    tag_elsewhere(&app, &rooms[0], "Choir").await;
    renaming_broken_off(&app).await;
    wait_told(&mut lists, "the new name, for the old tag", &["Singing: 1"]).await;
    tokio::time::sleep(std::time::Duration::from_secs(50)).await;
    wait_tags(&lab, &app, &rooms[0], &["u.Singing"]).await;
    wait_told(&mut lists, "still the same", &["Singing: 1"]).await;
}

/// A room that is upgraded is in its lists as the one that came in its place, and is taken out
/// of them as that one, whatever the server does with the tags of the old one. The names are
/// ones that need care in the address of a request.
#[tokio::test(flavor = "multi_thread")]
async fn an_upgraded_room_stays_in_its_lists() {
    use matrix_sdk::ruma::{RoomVersionId, api::client::room::create_room};

    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = format!("upgrader{}", run());
    register(&lab, &name, PASSWORD).await;
    let (app, _sub, _) = syncing(&in_dir(&dir), &lab, &name, PASSWORD).await;
    let mut request = create_room::v3::Request::new();
    request.name = Some("Old kiln".to_owned());
    request.room_version = Some(RoomVersionId::V11);
    let old = app.client().create_room(request).await.unwrap();
    let old = old.room_id().to_string();
    let (_lists, mut lists) = lists_of(&app).await;
    let names = ["Klei/50% & meer?", "عائلة 👩‍🍳"];
    for name in names {
        assert_eq!(app.make_own_list(name).await.unwrap(), name);
        app.choose_in_own_list(name, vec![old.clone()], vec![old.clone()])
            .await
            .unwrap();
    }
    let with_one = |name: &str| format!("{name}: 1");
    let both = names.map(with_one);
    let both = [both[0].as_str(), both[1].as_str()];
    wait_told(&mut lists, "in both", &both).await;

    let new = app.upgrade_room(&old).await.unwrap();
    let holds = |room: &str| {
        let room = room.to_owned();
        move |lists: &Vec<OwnList>| {
            let is = |list: &OwnList| list.room_ids == [room.clone()];
            (lists.len() == 2 && lists.iter().all(is)).then_some(())
        }
    };
    wait_for(&mut lists, "the new room in both", holds(&new)).await;
    eprintln!(
        "NOTED: the server gives the new room the tags {:?}",
        tags_at_server(&lab, &app, &new).await
    );
    app.rename_own_list(names[1], "Familie").await.unwrap();
    wait_told(&mut lists, "renamed", &[both[0], "Familie: 1"]).await;
    app.choose_in_own_list("Familie", vec![new.clone()], Vec::new())
        .await
        .unwrap();
    wait_told(&mut lists, "taken out of one", &[both[0], "Familie: 0"]).await;
    app.choose_in_own_list("Familie", vec![new.clone()], vec![new.clone()])
        .await
        .unwrap();
    wait_for(&mut lists, "and put in again", holds(&new)).await;
}

/// The conversations of a list are shown as any others: narrowed by the filters, and a page at
/// a time; what is unread in them is counted. Under parental control only what it allows is
/// there, and nothing of the lists can be changed.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_is_narrowed_counted_and_held_by_parental_control() {
    let Some(lab) = lab_url() else { return };
    // (Of the whole process: more than any other test here has rooms.)
    smaltino_core::set_room_page(4);
    let (dir, friends) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (name, friend) = (format!("reader{}", run()), format!("writer{}", run()));
    register(&lab, &name, PASSWORD).await;
    let friend_id = register(&lab, &friend, PASSWORD).await;
    let (app, sub, mut rows) = syncing(&in_dir(&dir), &lab, &name, PASSWORD).await;
    let (writer, _writer_sub, mut invited) =
        syncing(&in_dir(&friends), &lab, &friend, PASSWORD).await;
    let mut rooms = rooms_of(&app, &["One", "Two", "Three", "Four", "Outside"]).await;
    let shared = app
        .create_room(Some("Shared"), &[friend_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut invited, "the invitation", |rooms| {
        common::find(rooms, &shared).map(|_| ())
    })
    .await;
    writer.join_room(&shared).await.unwrap();
    let outside = rooms.pop().unwrap();
    rooms.push(shared.clone());

    let (_lists, mut lists) = lists_of(&app).await;
    app.make_own_list("Work").await.unwrap();
    app.choose_in_own_list("Work", rooms.clone(), rooms.clone())
        .await
        .unwrap();
    app.make_own_list("Later").await.unwrap();
    app.choose_in_own_list("Later", vec![outside.clone()], vec![outside.clone()])
        .await
        .unwrap();
    wait_told(&mut lists, "both lists", &["Work: 5", "Later: 1"]).await;

    let ids = lists.borrow()[0].room_ids.clone();
    sub.set_filter(Vec::new(), Some(ids.clone()));
    wait_for(&mut rows, "a page of the list's rooms", |rows| {
        (rows.len() == 4 && rows.iter().all(|row| ids.contains(&row.id))).then_some(())
    })
    .await;
    sub.show_more();
    wait_for(&mut rows, "all of them", |rows| {
        (rows.len() == 5 && rows.iter().all(|row| ids.contains(&row.id))).then_some(())
    })
    .await;

    writer
        .client()
        .get_room(&RoomId::parse(&shared).unwrap())
        .unwrap()
        .send(matrix_sdk::ruma::events::room::message::RoomMessageEventContent::text_plain("Hello"))
        .await
        .unwrap();
    wait_for(&mut lists, "what is unread counted", |lists| {
        (lists[0].unread == 1 && lists[1].unread == 0).then_some(())
    })
    .await;
    sub.set_filter(vec![RoomListFilter::Unread], Some(ids));
    wait_for(&mut rows, "only the unread one", |rows| {
        (rows.len() == 1 && rows[0].id == shared).then_some(())
    })
    .await;

    app.set_parental_code("12345").await.unwrap();
    app.set_parental(true, vec![rooms[0].clone()], Vec::new())
        .await
        .unwrap();
    app.lock_parental();
    wait_told(&mut lists, "only what is allowed", &["Work: 1"]).await;
    for refused in [
        app.make_own_list("Secret").await.map(|_| ()),
        app.rename_own_list("Work", "Play").await.map(|_| ()),
        app.delete_own_list("Work").await,
        app.order_own_lists(vec!["Work".to_owned()]).await,
        app.choose_in_own_list("Work", rooms.clone(), Vec::new())
            .await,
    ] {
        assert!(
            matches!(refused, Err(Error::ParentalControl)),
            "{refused:?}"
        );
    }
    app.unlock_parental("12345").unwrap();
    wait_told(&mut lists, "all of it", &["Work: 5", "Later: 1"]).await;
}
