//! Being woken by the homeserver while the app sleeps. The app tells the homeserver of a
//! *pusher*: a push gateway and the key by which that gateway reaches this device. For
//! what the user's notification settings find worth it, the homeserver then posts to the
//! gateway, which wakes the app, which fetches the message itself.

use matrix_sdk::ruma::{
    api::client::push::{PusherIds, PusherInit, PusherKind, get_pushers},
    push::{HttpPusherData, PushFormat},
};

use crate::{App, Result, app::while_leaving};

impl App {
    /// Has the homeserver wake this device through a push gateway. `gateway` is the
    /// gateway's address for notifications, `app_id` and `pushkey` what it knows the app
    /// and this device by. Only which event in which room is passed on, nothing of what
    /// was said. Asking again with the same key changes nothing, but for `account`, which
    /// takes the place of the one given before.
    ///
    /// `account` is a tag the app gives this account on this device, for a device that is
    /// woken through one key for several accounts and has to know whose a push is (iOS's
    /// extension for notifications): it goes into the pusher's `data`, which the homeserver
    /// passes to the gateway with every notification (`devices[].data.account`), and the
    /// gateway on to the device beside the room and the event. A tag of the app's own, never
    /// the Matrix ID: the gateway is not to learn whose the device is.
    ///
    /// `among_several`: this account is one of several that the device is woken for through
    /// that key. A homeserver counts what is unread for its own account alone, and iOS puts
    /// the number that comes in a push on the app's icon by itself; the gateway then gives
    /// it to the app instead (`devices[].data.several`), which knows of them all.
    #[allow(clippy::too_many_arguments)]
    pub async fn set_pusher(
        &self,
        gateway: &str,
        app_id: &str,
        pushkey: &str,
        device_name: &str,
        language: &str,
        account: Option<&str>,
        among_several: bool,
    ) -> Result<()> {
        let mut data = HttpPusherData::new(gateway.to_owned());
        data.format = Some(PushFormat::EventIdOnly);
        if let Some(account) = account {
            data.data.insert("account".to_owned(), account.into());
        }
        if among_several {
            data.data.insert("several".to_owned(), true.into());
        }
        let pusher = PusherInit {
            ids: PusherIds::new(pushkey.to_owned(), app_id.to_owned()),
            kind: PusherKind::Http(data),
            app_display_name: "Smaltino".to_owned(),
            device_display_name: device_name.to_owned(),
            profile_tag: None,
            lang: language.to_owned(),
        };
        // "Append": a device has one key, and may be signed in to several accounts of one
        // homeserver, each of which is to be woken through it. Without it the homeserver
        // would take the key away from the others. An account that signs out takes its
        // own pusher away (`remove_pusher`).
        self.client().pusher().set(pusher.into(), true).await?;
        Ok(())
    }

    /// Has the homeserver wake this browser through a push gateway, with Web Push: for a
    /// browser with no tab of the app open. `endpoint` is the address of the browser's push
    /// service for this subscription, `p256dh` its public key (the pusher's key) and `auth`
    /// its secret, both in base64url, as the subscription gives them: the gateway encrypts
    /// for the browser with them. A browser cannot fetch the message itself, so the
    /// homeserver passes on the names of the room and of who wrote, which its notification
    /// says; what was said the gateway leaves out. Asking again with the same key changes
    /// nothing.
    #[allow(clippy::too_many_arguments)]
    pub async fn set_web_pusher(
        &self,
        gateway: &str,
        app_id: &str,
        endpoint: &str,
        p256dh: &str,
        auth: &str,
        device_name: &str,
        language: &str,
    ) -> Result<()> {
        let mut data = HttpPusherData::new(gateway.to_owned());
        data.data.insert("endpoint".to_owned(), endpoint.into());
        data.data.insert("auth".to_owned(), auth.into());
        let pusher = PusherInit {
            ids: PusherIds::new(p256dh.to_owned(), app_id.to_owned()),
            kind: PusherKind::Http(data),
            app_display_name: "Smaltino".to_owned(),
            device_display_name: device_name.to_owned(),
            profile_tag: None,
            lang: language.to_owned(),
        };
        // "Append", as for a phone: one browser may be signed in to several accounts.
        self.client().pusher().set(pusher.into(), true).await?;
        Ok(())
    }

    /// Whether the homeserver lists a pusher of `app_id` with `pushkey`: whether it would
    /// wake this device. It can forget one, as when the gateway has said that the key no
    /// longer works.
    pub async fn has_pusher(&self, app_id: &str, pushkey: &str) -> Result<bool> {
        let pushers = self
            .client()
            .send(get_pushers::v3::Request::new())
            .await?
            .pushers;
        Ok(pushers
            .iter()
            .any(|pusher| pusher.ids.app_id == app_id && pusher.ids.pushkey == pushkey))
    }

    /// Stops the homeserver waking this device through that key. Asked before signing out, so
    /// it does not wait long for a server that is gone.
    pub async fn remove_pusher(&self, app_id: &str, pushkey: &str) -> Result<()> {
        let ids = PusherIds::new(pushkey.to_owned(), app_id.to_owned());
        while_leaving(async { Ok(self.client().pusher().delete(ids).await?) }).await
    }
}
