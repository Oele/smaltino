//! A headless second participant, for trying another client against a real person-shaped
//! peer: signs in as a new device, accepts invitations, and prints every message it
//! receives together with whether it could decrypt it.
//!
//!     cargo run -p smaltino-core --example observer -- http://localhost:38009 grace grace-secret
//!
//! Runs until interrupted, or for the number of seconds given as a fourth argument.
#![recursion_limit = "256"]

use std::{collections::HashMap, time::Duration};

use smaltino_core::{
    App, EventBody, Membership, RoomSummary, StoreConfig, TimelineHandle, TimelineItem,
};
use tokio::sync::mpsc;

fn describe(body: &EventBody) -> String {
    match body {
        EventBody::Text { text, .. }
        | EventBody::Notice { text, .. }
        | EventBody::Emote { text, .. } => {
            format!("{text:?}")
        }
        EventBody::UnableToDecrypt => "[UNABLE TO DECRYPT]".to_owned(),
        EventBody::Membership {
            user_id, change, ..
        } => {
            format!("({user_id} {})", change.as_deref().unwrap_or("membership"))
        }
        other => format!("({})", other.preview()),
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [server, user, password, rest @ ..] = args.as_slice() else {
        eprintln!("usage: observer SERVER USER PASSWORD [SECONDS]");
        std::process::exit(2);
    };
    let seconds: u64 = rest
        .first()
        .and_then(|s| s.parse().ok())
        .unwrap_or(u64::MAX / 4);
    let dir = tempfile::tempdir()?;
    let store = StoreConfig {
        base: dir.path().to_string_lossy().into_owned(),
        key: None,
    };
    let app = App::login(&store, server, user, password, "smaltino observer").await?;
    println!("signed in as {} device {}", app.user_id(), app.device_id());

    let (rooms_tx, mut rooms) = mpsc::unbounded_channel::<Vec<RoomSummary>>();
    let _rooms = app.subscribe_rooms(Box::new(move |list| drop(rooms_tx.send(list.rooms))));
    let (items_tx, mut items) = mpsc::unbounded_channel::<(String, Vec<TimelineItem>)>();
    app.start_sync().await;

    let mut timelines: HashMap<String, TimelineHandle> = HashMap::new();
    let mut shown: HashMap<String, String> = HashMap::new();
    let deadline = tokio::time::sleep(Duration::from_secs(seconds));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            () = &mut deadline => break,
            Some(list) = rooms.recv() => {
                for room in list {
                    if room.membership == Membership::Invited {
                        println!("invited to {:?} ({}): joining", room.name, room.id);
                        if let Err(e) = app.join_room(&room.id).await {
                            println!("could not join: {e}");
                        }
                    } else if room.membership == Membership::Joined && !timelines.contains_key(&room.id) {
                        println!("in {:?} ({}), encrypted: {}", room.name, room.id, room.is_encrypted);
                        let (tx, id) = (items_tx.clone(), room.id.clone());
                        let handle = app
                            .open_timeline(&room.id, Box::new(move |snapshot| drop(tx.send((id.clone(), snapshot)))))
                            .await?;
                        timelines.insert(room.id, handle);
                    }
                }
            }
            Some((room, snapshot)) = items.recv() => {
                for item in snapshot {
                    let TimelineItem::Event { id, sender, body, .. } = item else { continue };
                    let line = format!("{sender}: {}", describe(&body));
                    if shown.get(&id) != Some(&line) {
                        println!("[{}] {line}", &room[..room.len().min(8)]);
                        shown.insert(id, line);
                    }
                }
            }
        }
    }
    Ok(())
}
