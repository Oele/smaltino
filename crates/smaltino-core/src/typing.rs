use tokio::sync::broadcast::error::RecvError;

use crate::{App, Callback, Person, Result, Subscription, rooms::settle};

impl App {
    /// Calls `on_update` with the people who are typing in a room, without the user,
    /// whenever that changes. Nobody is typing until the first call says otherwise.
    pub fn subscribe_typing(
        &self,
        room_id: &str,
        on_update: Callback<Vec<Person>>,
    ) -> Result<Subscription> {
        let room = self.room(room_id)?;
        let (listening, mut typing) = room.subscribe_to_typing_notifications();
        Ok(Subscription::spawn(async move {
            // The SDK stops reporting when this is dropped.
            let _listening = listening;
            loop {
                match typing.recv().await {
                    Ok(users) => {
                        let mut people = Vec::with_capacity(users.len());
                        for user in &users {
                            people.push(Person::in_room(&room, user).await);
                        }
                        on_update(people);
                    }
                    // What was missed is out of date; the next one says who is typing.
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        }))
    }

    /// Tells the room that the user is typing, or has stopped. Call it as often as keys
    /// are pressed: the server is only told when it needs to know. A typing notice lapses
    /// by itself after a few seconds, and sending a message ends it.
    ///
    /// Not while the user keeps their typing to themselves (`Privacy::typing_notices`):
    /// then nothing is sent, whatever the apps call. Only the end of a notice that went
    /// out before that was chosen still goes (the SDK sends a stop only after a start).
    pub async fn set_typing(&self, room_id: &str, typing: bool) -> Result<()> {
        let room = self.room(room_id)?;
        settle(&room).await;
        // Privacy may have changed while the room settled.
        if typing && !self.privacy().await.typing_notices {
            return Ok(());
        }
        room.typing_notice(typing).await?;
        Ok(())
    }
}
