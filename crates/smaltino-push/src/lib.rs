//! The push gateway of the smaltino apps.
//!
//! A phone that is asleep hears nothing from its homeserver. So the app registers a
//! *pusher* there: the address of this gateway and the token Firebase gave the app. When
//! something happens that the user should hear of, the homeserver posts a notification
//! here ([the push gateway API](https://spec.matrix.org/latest/push-gateway-api/)), and the
//! gateway hands it to Firebase Cloud Messaging, which wakes the phone. The app then
//! fetches the message itself and decrypts it: nothing of what was said passes through
//! here or through Google, only which event in which room, and how much is unread. And,
//! where the app made its pusher with one, the tag it gave the account the pusher is for:
//! a device signed in to several accounts is woken through one key for all of them, and
//! learns so whose a push is. The tag is the app's own, not the Matrix ID: who the account
//! is, the gateway does not learn.
//!
//! The gateway keeps nothing. What it needs is the key of a Firebase service account,
//! with which it asks Google for a short-lived token whenever the one it has runs out.
//!
//! The same gateway serves smaltino in a browser, with no tab open ([`webpush`]): there the
//! pusher's key is the browser's own public key, and what goes to the browser's push service
//! is encrypted for that browser, signed with a key of the gateway's (VAPID). A browser is
//! told the room, the event, the names of the room and of who wrote, and whether it is an
//! invitation, a call or a message, to say so in its notification; never what was said.
//!
//! And it serves smaltino on Apple's devices ([`apns`]): there the pusher's key is the token
//! Apple gave the app, and Apple is told what Google is, and shows a notification for it.

pub mod apns;
pub mod webpush;

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{rand::SystemRandom, signature};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

/// What Google lets a token for sending messages be asked for.
const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

/// Where messages are sent, unless the settings say otherwise (a test's stand-in).
pub const FCM: &str = "https://fcm.googleapis.com";

/// The key of a Firebase service account, as Google's console writes it to a file.
#[derive(Clone, Deserialize)]
pub struct ServiceAccount {
    pub project_id: String,
    pub client_email: String,
    /// PKCS#8, in PEM.
    pub private_key: String,
    pub token_uri: String,
}

/// What the gateway is run with.
pub struct Settings {
    pub account: ServiceAccount,
    /// The apps whose notifications are passed on: anything else is rejected.
    pub app_ids: Vec<String>,
    /// Where messages are sent: [`FCM`].
    pub fcm: String,
    /// Web Push, for browsers: the gateway's key and the web apps it serves; none, none.
    pub web: Option<WebSettings>,
    /// Apple's push service, for iPhones and iPads: the gateway's key for it and the apps
    /// it serves; none, none.
    pub apple: Option<apns::AppleSettings>,
}

/// Web Push, for smaltino in a browser.
pub struct WebSettings {
    pub vapid: webpush::Vapid,
    /// The web apps whose notifications go to browsers.
    pub app_ids: Vec<String>,
    /// Whether a browser's push service may be anywhere: on this machine or a private
    /// network, over plain HTTP. Only for tests, whose push service is a stand-in on this
    /// machine. A browser's address comes from whoever posts the notification, and the
    /// gateway takes notifications from anyone: otherwise anyone could have it post to a
    /// server behind it (see `may_post_to`).
    pub anywhere: bool,
}

/// The gateway while it runs.
pub struct Gateway {
    settings: Settings,
    key: signature::RsaKeyPair,
    http: reqwest::Client,
    /// For browsers' push services, which the notification names: one that follows no
    /// redirection, and reaches a name only at its addresses on the internet (unless
    /// [`WebSettings::anywhere`]).
    web_http: reqwest::Client,
    token: Mutex<Option<(String, SystemTime)>>,
}

/// The most devices one notification is passed on to. A homeserver sends one at a time
/// (Synapse, asaroton). Without a limit, a notification of 64 KiB, all that the gateway's
/// site takes, had it post some hundreds of times, to wherever it was told.
const DEVICES_AT_MOST: usize = 20;

/// Why a notification could not be handed on.
#[derive(Debug)]
pub enum Failure {
    /// Google gave no token: the key is wrong or withdrawn, or Google cannot be reached.
    Token(String),
    /// Firebase did not take the message, and not because the phone is gone.
    Sending(String),
    /// Apple did not take the message, and not because the device is gone.
    Apple(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Token(why) => write!(f, "no token from Google: {why}"),
            Self::Sending(why) => write!(f, "Firebase did not take the message: {why}"),
            Self::Apple(why) => write!(f, "Apple did not take the message: {why}"),
        }
    }
}

/// What a homeserver posts: one notification for one or more devices.
#[derive(Deserialize)]
struct Notify {
    notification: Notification,
}

#[derive(Deserialize)]
struct Notification {
    event_id: Option<String>,
    room_id: Option<String>,
    /// Given unless the pusher asked for the event's ID only (a browser's does not).
    room_name: Option<String>,
    sender_display_name: Option<String>,
    /// Who wrote, by Matrix ID: named by its local part where they have no name.
    sender: Option<String>,
    /// The event's type, and whether the user is the one a membership event is about: which
    /// say whether this is an invitation, a call or a message, for a browser.
    #[serde(rename = "type")]
    event_type: Option<String>,
    user_is_target: Option<bool>,
    /// Read only for whether a membership event is an invitation; never passed on.
    content: Option<serde_json::Value>,
    prio: Option<String>,
    counts: Option<Counts>,
    #[serde(default)]
    devices: Vec<Device>,
}

#[derive(Deserialize)]
struct Counts {
    unread: Option<u64>,
}

#[derive(Deserialize)]
struct Device {
    app_id: String,
    pushkey: String,
    /// What the pusher was made with, but the gateway's address: for a browser, its push
    /// service's address and its secret.
    #[serde(default)]
    data: DeviceData,
    /// How the homeserver's rules want it announced (`Device::sounds`).
    #[serde(default)]
    tweaks: Value,
}

#[derive(Default, Deserialize)]
struct DeviceData {
    endpoint: Option<String>,
    auth: Option<String>,
    /// Which account of the device the pusher is for, by a tag the app gave it (never the
    /// Matrix ID): for an app that is woken for several accounts through one key, to know
    /// whose a push is. Passed on beside the room and the event. Read leniently: a pusher
    /// made with something else there is passed on without it (`Device::account`).
    #[serde(default)]
    account: Value,
    /// Whether the device is woken for several accounts, of which this is one (`true`): how
    /// much is unread is then for the app to add up (`Device::among_several`). Read leniently
    /// too.
    #[serde(default)]
    several: Value,
}

/// The longest tag of an account that is passed on (the apps' are 32 characters): it goes
/// into a push, which Apple and Google take only so much of.
const ACCOUNT_TAG_AT_MOST: usize = 64;

impl Device {
    /// Whether it is to be heard: where the rules said a `sound`. The specification has the
    /// tweaks by name (`{"sound": "default"}`); a homeserver may also send them as its rules
    /// hold them, a list of actions (`[{"set_tweak": "sound", "value": "default"}]`: Lattice
    /// did in November 2026), and then an iPhone got every notification in silence.
    fn sounds(&self) -> bool {
        let sound = match &self.tweaks {
            Value::Array(actions) => actions
                .iter()
                .find(|action| action["set_tweak"] == "sound")
                .map(|action| &action["value"]),
            tweaks => tweaks.get("sound"),
        };
        sound
            .and_then(Value::as_str)
            .is_some_and(|sound| !sound.is_empty())
    }

    /// The tag of the account the pusher is for, where it was made with one that can be
    /// passed on.
    fn account(&self) -> Option<&str> {
        self.data
            .account
            .as_str()
            .filter(|tag| !tag.is_empty() && tag.len() <= ACCOUNT_TAG_AT_MOST)
    }

    /// Whether the device is woken for other accounts too: a homeserver's number is then not
    /// the one for the app's icon.
    fn among_several(&self) -> bool {
        self.data.several == Value::Bool(true)
    }
}

/// The answer: the push keys that will never work again, for the homeserver to forget.
#[derive(Serialize)]
struct Notified {
    rejected: Vec<String>,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    expires_in: u64,
}

impl Gateway {
    /// A gateway with these settings, or what is wrong with the service account's key.
    pub fn new(settings: Settings) -> Result<Arc<Self>, String> {
        let pem: String = settings
            .account
            .private_key
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let der = STANDARD
            .decode(pem.trim())
            .map_err(|e| format!("the private key is not PEM: {e}"))?;
        let key = signature::RsaKeyPair::from_pkcs8(&der)
            .map_err(|e| format!("the private key is not an RSA key in PKCS#8: {e}"))?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| format!("no HTTP client: {e}"))?;
        let mut web_http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none());
        if !settings.web.as_ref().is_some_and(|web| web.anywhere) {
            web_http = web_http.dns_resolver(OnTheInternet);
        }
        let web_http = web_http
            .build()
            .map_err(|e| format!("no HTTP client: {e}"))?;
        Ok(Arc::new(Self {
            settings,
            key,
            http,
            web_http,
            token: Mutex::new(None),
        }))
    }

    /// The routes of the gateway.
    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            // (Posted to by a homeserver, and by smaltino in a browser that sends itself a
            // test notification: see `open_to_browsers`.)
            .route(
                "/_matrix/push/v1/notify",
                post(notify)
                    .options(preflight)
                    .layer(middleware::map_response(open_to_browsers)),
            )
            .route("/_smaltino/push/vapid", get(vapid))
            .with_state(Arc::clone(self))
    }

    /// Hands one notification to a browser's push service, encrypted for that browser.
    /// `Ok(false)`: the browser gave this subscription up, for good; `Ok(true)`: handed on, or
    /// refused in a way that trying again would not change.
    async fn send_web(
        &self,
        web: &WebSettings,
        device: &Device,
        notification: &Notification,
    ) -> Result<bool, Failure> {
        let (Some(endpoint), Some(auth)) = (&device.data.endpoint, &device.data.auth) else {
            // A pusher made without them never works.
            return Ok(false);
        };
        // Nor does one whose push service is not where browsers' are.
        if !web.anywhere && !may_post_to(endpoint) {
            tracing::info!(key = %shown(&device.pushkey), "a push service not on the internet over HTTPS");
            return Ok(false);
        }
        let (Ok(key), Ok(secret)) = (
            URL_SAFE_NO_PAD.decode(device.pushkey.trim_end_matches('=')),
            URL_SAFE_NO_PAD.decode(auth.trim_end_matches('=')),
        ) else {
            return Ok(false);
        };
        // Without an event only how much is unread, as a homeserver says when the user read
        // on another device: of use to a browser when that is nothing, to clear what it
        // shows. Otherwise it would have to show something, for nothing.
        let unread = notification
            .counts
            .as_ref()
            .and_then(|counts| counts.unread);
        if notification.event_id.is_none() && unread != Some(0) {
            return Ok(true);
        }
        // What the browser shows: names only, never what was said.
        let told = json!({
            "room_id": notification.room_id,
            "event_id": notification.event_id,
            "room_name": notification.room_name,
            "sender": notification.sender_display_name.as_deref().or_else(|| {
                notification.sender.as_deref().map(|id| {
                    id.trim_start_matches('@').split(':').next().unwrap_or(id)
                })
            }),
            "kind": kind(notification),
            "unread": unread,
        });
        let body = webpush::encrypt(&key, &secret, told.to_string().as_bytes())
            .map_err(Failure::Sending)?;
        let authorization = web
            .vapid
            .authorization(endpoint)
            .map_err(Failure::Sending)?;
        let urgency = if notification.prio.as_deref() == Some("low") {
            "normal"
        } else {
            "high"
        };
        let answer = self
            .web_http
            .post(endpoint)
            .header("Authorization", authorization)
            .header("Content-Encoding", "aes128gcm")
            .header("Content-Type", "application/octet-stream")
            .header("TTL", "86400")
            .header("Urgency", urgency)
            .body(body)
            .send()
            .await
            // (Without the address, which is the browser's subscription: not for a log.)
            .map_err(|e| Failure::Sending(e.without_url().to_string()))?;
        let status = answer.status();
        if status.is_success() {
            return Ok(true);
        }
        // Gone: the browser unsubscribed, or the subscription ran out.
        if status == StatusCode::NOT_FOUND || status == StatusCode::GONE {
            return Ok(false);
        }
        let why = format!(
            "{status}: {}",
            brief(&answer.text().await.unwrap_or_default())
        );
        // Refused for what was sent, or for the key it was signed with (a subscription made
        // with another key): the same message would be refused again, so the homeserver is
        // not asked to try it again. The subscription is not given up either: the app makes
        // a new one when it sees the gateway's key changed.
        if status.is_client_error()
            && status != StatusCode::REQUEST_TIMEOUT
            && status != StatusCode::TOO_MANY_REQUESTS
        {
            tracing::warn!(key = %shown(&device.pushkey), "the push service refused it: {why}");
            return Ok(true);
        }
        Err(Failure::Sending(why))
    }

    /// Hands one notification to Apple's push service at `host` for one device.
    /// `Ok(false)`: that device's token is no longer good, and never will be again;
    /// `Ok(true)`: handed on, or refused in a way that trying again would not change.
    async fn send_apple(
        &self,
        apple: &apns::AppleSettings,
        host: &str,
        device: &Device,
        notification: &Notification,
    ) -> Result<bool, Failure> {
        // A token is written in hexadecimal, and goes into the address: nothing else is one.
        let pushkey = &device.pushkey;
        if pushkey.is_empty() || !pushkey.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Ok(false);
        }
        let unread = notification
            .counts
            .as_ref()
            .and_then(|counts| counts.unread);
        let mut aps = serde_json::Map::new();
        let mut told = serde_json::Map::new();
        let announced = notification.event_id.is_some();
        // How much is unread, on the app's icon: also when that is all there is to say, as
        // when the user read on another device. iOS itself puts it there, and at nothing takes
        // away every notification of the app, those of its other accounts too: with several,
        // the app is told the number and does both. (Where there is something new its extension
        // adds up the number before iOS sees it.)
        if let Some(unread) = unread {
            if announced || !device.among_several() {
                aps.insert("badge".into(), json!(unread));
            } else {
                told.insert("unread".into(), json!(unread));
            }
        }
        if let Some(event) = &notification.event_id {
            // That there is something new, in words the app brings along; which event in
            // which room, for the app to open, and to rewrite the notification with.
            aps.insert("alert".into(), json!({ "loc-key": "New message" }));
            aps.insert("mutable-content".into(), json!(1));
            if device.sounds() {
                aps.insert("sound".into(), json!("default"));
            }
            told.insert("event_id".into(), json!(event));
            if let Some(room) = &notification.room_id {
                // A room's notifications are kept together on the device.
                aps.insert("thread-id".into(), json!(room));
                told.insert("room_id".into(), json!(room));
            }
        } else if unread.is_some() {
            // Read on another device: iOS wakes the app for it, out of sight, to take away
            // what it said of messages read since. (An app from before December 2026 does
            // not ask to be woken: it gets the number alone.)
            aps.insert("content-available".into(), json!(1));
        } else {
            return Ok(true);
        }
        // And whose it is, where the app tagged the pusher with its account.
        if let Some(account) = device.account() {
            told.insert("account".into(), json!(account));
        }
        told.insert("aps".into(), Value::Object(aps));
        // At once, unless it is only a number, or "low" was said of it.
        let priority = if announced && notification.prio.as_deref() != Some("low") {
            "10"
        } else {
            "5"
        };
        // Kept by Apple for a day for a device that cannot be reached, then dropped.
        let expires = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
            + 86400;
        let url = format!("{host}/3/device/{pushkey}");
        let mut again = true;
        loop {
            let token = apple.key.token().await.map_err(Failure::Apple)?;
            let answer = self
                .http
                .post(&url)
                .header("authorization", format!("bearer {token}"))
                .header("apns-topic", &apple.topic)
                .header("apns-push-type", "alert")
                .header("apns-priority", priority)
                .header("apns-expiration", expires.to_string())
                .json(&told)
                .send()
                .await
                // (Without the address, which holds the device's whole token: see `shown`.)
                .map_err(|e| Failure::Apple(e.without_url().to_string()))?;
            let status = answer.status();
            if status.is_success() {
                return Ok(true);
            }
            let said = answer.text().await.unwrap_or_default();
            let reason = serde_json::from_str::<Value>(&said)
                .ok()
                .and_then(|said| said["reason"].as_str().map(str::to_owned))
                .unwrap_or_default();
            // Gone for good: the app was removed, or this was never a token for it (one of
            // the sandbox's, say, shown to the service proper).
            if status == StatusCode::GONE
                || (status == StatusCode::BAD_REQUEST
                    && matches!(reason.as_str(), "BadDeviceToken" | "DeviceTokenNotForTopic"))
            {
                return Ok(false);
            }
            // The gateway's own token ran out before its time: once more with a new one.
            if status == StatusCode::FORBIDDEN && reason == "ExpiredProviderToken" && again {
                again = false;
                apple.key.forget(&token).await;
                continue;
            }
            let why = format!("{status}: {}", brief(&said));
            // Refused for what was sent: the same message would be refused again, so the
            // homeserver is not asked to try it again.
            if status.is_client_error()
                && status != StatusCode::FORBIDDEN
                && status != StatusCode::REQUEST_TIMEOUT
                && status != StatusCode::TOO_MANY_REQUESTS
            {
                tracing::warn!(key = %shown(pushkey), "Apple refused it: {why}");
                return Ok(true);
            }
            return Err(Failure::Apple(why));
        }
    }

    /// A token to send messages with: the one at hand while it lasts, else a new one.
    async fn token(&self) -> Result<String, Failure> {
        let mut kept = self.token.lock().await;
        let now = SystemTime::now();
        if let Some((token, until)) = kept.as_ref()
            && *until > now
        {
            return Ok(token.clone());
        }
        let account = &self.settings.account;
        let issued = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let claims = json!({
            "iss": account.client_email,
            "scope": SCOPE,
            "aud": account.token_uri,
            "iat": issued,
            "exp": issued + 3600,
        });
        let unsigned = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#),
            URL_SAFE_NO_PAD.encode(claims.to_string()),
        );
        let mut signed = vec![0; self.key.public().modulus_len()];
        self.key
            .sign(
                &signature::RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                unsigned.as_bytes(),
                &mut signed,
            )
            .map_err(|e| Failure::Token(format!("signing failed: {e}")))?;
        let assertion = format!("{unsigned}.{}", URL_SAFE_NO_PAD.encode(signed));
        let answer = self
            .http
            .post(&account.token_uri)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await
            .map_err(|e| Failure::Token(e.to_string()))?;
        if !answer.status().is_success() {
            let status = answer.status();
            return Err(Failure::Token(format!(
                "{status}: {}",
                brief(&answer.text().await.unwrap_or_default())
            )));
        }
        let token: Token = answer
            .json()
            .await
            .map_err(|e| Failure::Token(e.to_string()))?;
        // Asked for anew a minute before it runs out, not at the moment it does.
        let until = now + Duration::from_secs(token.expires_in.saturating_sub(60));
        *kept = Some((token.access_token.clone(), until));
        Ok(token.access_token)
    }

    /// Hands one notification to Firebase for one phone. `Ok(false)`: that phone's token
    /// is no longer good, and never will be again.
    async fn send(&self, device: &Device, notification: &Notification) -> Result<bool, Failure> {
        let pushkey = device.pushkey.as_str();
        // Data only, so that the app is woken to fetch and show the message itself; all
        // values are strings, as Firebase wants them.
        let mut data = serde_json::Map::new();
        if let Some(event) = &notification.event_id {
            data.insert("event_id".into(), json!(event));
        }
        if let Some(room) = &notification.room_id {
            data.insert("room_id".into(), json!(room));
        }
        if let Some(account) = device.account() {
            data.insert("account".into(), json!(account));
        }
        if let Some(unread) = notification
            .counts
            .as_ref()
            .and_then(|counts| counts.unread)
        {
            data.insert("unread".into(), json!(unread.to_string()));
        }
        // "low" is said of what need not wake the phone at once.
        let priority = if notification.prio.as_deref() == Some("low") {
            "NORMAL"
        } else {
            "HIGH"
        };
        let message = json!({ "message": { "token": pushkey, "data": Value::Object(data), "android": { "priority": priority } } });
        let url = format!(
            "{}/v1/projects/{}/messages:send",
            self.settings.fcm, self.settings.account.project_id
        );
        let mut again = true;
        loop {
            let token = self.token().await?;
            let answer = self
                .http
                .post(&url)
                .bearer_auth(token)
                .json(&message)
                .send()
                .await
                .map_err(|e| Failure::Sending(e.to_string()))?;
            let status = answer.status();
            if status.is_success() {
                return Ok(true);
            }
            let said = answer.text().await.unwrap_or_default();
            // Gone for good: the app was removed, or the token was replaced by a newer one.
            // Nor is anything that is no token at all ever going to be one.
            if status == StatusCode::NOT_FOUND
                || said.contains("UNREGISTERED")
                || (status == StatusCode::BAD_REQUEST && said.contains("registration token"))
            {
                return Ok(false);
            }
            // The token was withdrawn before its time: once more with a new one.
            if status == StatusCode::UNAUTHORIZED && again {
                again = false;
                *self.token.lock().await = None;
                continue;
            }
            return Err(Failure::Sending(format!("{status}: {}", brief(&said))));
        }
    }
}

/// The beginning of what a server said, on one line, for a log.
fn brief(said: &str) -> String {
    said.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

/// What a notification is about, as a browser's says it: `invitation`, `call` or `message`.
fn kind(notification: &Notification) -> &'static str {
    match notification.event_type.as_deref() {
        Some("m.room.member")
            if notification.user_is_target == Some(true)
                && notification
                    .content
                    .as_ref()
                    .and_then(|content| content["membership"].as_str())
                    == Some("invite") =>
        {
            "invitation"
        }
        // A call of old (`m.call.invite`), or the word that a call has started (MSC4075): in
        // its first form, `org.matrix.msc4075.rtc.notification`, in the form the MSC has now,
        // `m.rtc.invite`, or as the older `m.call.notify`.
        Some(kind)
            if kind.starts_with("m.call.")
                || kind.ends_with("rtc.notification")
                || kind.ends_with("rtc.invite")
                || kind.ends_with("call.notify") =>
        {
            "call"
        }
        _ => "message",
    }
}

/// A push key as a log may show it: enough to tell two apart, not enough to use.
fn shown(pushkey: &str) -> String {
    format!("{}…", pushkey.chars().take(8).collect::<String>())
}

/// Whether a browser's push service at `endpoint` may be posted to: over HTTPS, at a name,
/// or at an address on the internet. (Where a name leads is checked as it is looked up, by
/// [`OnTheInternet`], each time: it may lead elsewhere the next.) Every browser's push
/// service is such a one (Google's, Mozilla's, Apple's, Microsoft's).
fn may_post_to(endpoint: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(endpoint) else {
        return false;
    };
    // (An address in brackets is IPv6. One written otherwise, `2130706433` or `0x7f.1`,
    // the parser has written as it should be.)
    let Some(host) = url.host_str() else {
        return false;
    };
    url.scheme() == "https"
        && host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .map_or(true, on_the_internet)
}

/// Whether an address is one on the internet: not this machine's, nor a private network's,
/// a link's, or one set aside for something else.
fn on_the_internet(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_unspecified()
                || ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_documentation()
                || ip.is_multicast()
                // "This network", and what is reserved for the future.
                || a == 0
                || a >= 240
                // Shared between a carrier's customers (RFC 6598).
                || (a == 100 && (64..128).contains(&b))
                // The IETF's own (RFC 6890), and for measuring networks (RFC 2544).
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (18..20).contains(&b)))
        }
        IpAddr::V6(ip) => {
            if let Some(ip) = ip.to_ipv4_mapped() {
                return on_the_internet(IpAddr::V4(ip));
            }
            let s = ip.segments();
            // What the internet's addresses are given out from, which leaves out this device's,
            // a private network's, a link's, and an IPv4 address written as one of these
            // (`::127.0.0.1`, `::ffff:0:10.0.0.1`, behind NAT64).
            (s[0] & 0xe000) == 0x2000
                // The IETF's own in it (with Teredo, which has an IPv4 address inside), 6to4
                // (which has one too), and what is for documentation.
                && !(s[0] == 0x2001 && s[1] < 0x0200)
                && s[0] != 0x2002
                && !(s[0] == 0x2001 && s[1] == 0x0db8)
                && !(s[0] == 0x3fff && s[1] < 0x1000)
        }
    }
}

/// Looks names up as the system does, and keeps their addresses on the internet only; a
/// name with none is not reached. For browsers' push services, which are all there: a name
/// that leads to this machine or to a network behind it is someone using the gateway to
/// reach what they cannot.
struct OnTheInternet;

impl reqwest::dns::Resolve for OnTheInternet {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let name = name.as_str().to_owned();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| on_the_internet(address.ip()))
                .collect();
            if found.is_empty() {
                return Err(format!("{name} has no address on the internet").into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

async fn notify(
    State(gateway): State<Arc<Gateway>>,
    Json(asked): Json<Notify>,
) -> Result<Json<Notified>, StatusCode> {
    if asked.notification.devices.len() > DEVICES_AT_MOST {
        tracing::info!(
            devices = asked.notification.devices.len(),
            "a notification for too many devices: refused"
        );
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut rejected = Vec::new();
    let mut failed = false;
    for device in &asked.notification.devices {
        if let Some(web) = gateway
            .settings
            .web
            .as_ref()
            .filter(|web| web.app_ids.contains(&device.app_id))
        {
            match gateway.send_web(web, device, &asked.notification).await {
                Ok(true) => tracing::debug!(key = %shown(&device.pushkey), "done with"),
                Ok(false) => {
                    tracing::info!(key = %shown(&device.pushkey), "the browser gave this up: rejected");
                    rejected.push(device.pushkey.clone());
                }
                Err(why) => {
                    tracing::warn!(key = %shown(&device.pushkey), "{why}");
                    failed = true;
                }
            }
            continue;
        }
        if let Some((apple, host)) = gateway.settings.apple.as_ref().and_then(|apple| {
            let (_, host) = apple.apps.iter().find(|(app, _)| *app == device.app_id)?;
            Some((apple, host))
        }) {
            match gateway
                .send_apple(apple, host, device, &asked.notification)
                .await
            {
                Ok(true) => tracing::debug!(key = %shown(&device.pushkey), "done with"),
                Ok(false) => {
                    tracing::info!(key = %shown(&device.pushkey), "Apple no longer knows this device: rejected");
                    rejected.push(device.pushkey.clone());
                }
                Err(why) => {
                    tracing::warn!(key = %shown(&device.pushkey), "{why}");
                    failed = true;
                }
            }
            continue;
        }
        if !gateway.settings.app_ids.contains(&device.app_id) {
            tracing::info!(app = %device.app_id, "not an app of this gateway: rejected");
            rejected.push(device.pushkey.clone());
            continue;
        }
        match gateway.send(device, &asked.notification).await {
            Ok(true) => tracing::debug!(key = %shown(&device.pushkey), "handed on"),
            Ok(false) => {
                tracing::info!(key = %shown(&device.pushkey), "Firebase no longer knows this phone: rejected");
                rejected.push(device.pushkey.clone());
            }
            Err(why) => {
                tracing::warn!(key = %shown(&device.pushkey), "{why}");
                failed = true;
            }
        }
    }
    // Something that may work later: the homeserver is told to try again, which it does
    // on an answer like this one. What was rejected it will be told again then.
    if failed {
        Err(StatusCode::BAD_GATEWAY)
    } else {
        Ok(Json(Notified { rejected }))
    }
}

/// Any site may read what the gateway answers a notification. smaltino in a browser posts
/// one itself, from its own site, to test push the whole way (the gateway, the browser's push
/// service, its service worker) as the apps on Android and iOS do; a browser lets a page read
/// the answer of another site only where that site says so. It opens nothing up: the
/// gateway takes a notification from anyone who can reach it, as a homeserver is, and knows
/// no cookies or other credentials a page could borrow.
async fn open_to_browsers(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    response
}

/// What a browser asks before it posts JSON to another site: whether it may.
async fn preflight() -> impl IntoResponse {
    (
        StatusCode::NO_CONTENT,
        [
            (header::ACCESS_CONTROL_ALLOW_METHODS, "POST"),
            (header::ACCESS_CONTROL_ALLOW_HEADERS, "content-type"),
            (header::ACCESS_CONTROL_MAX_AGE, "86400"),
        ],
    )
}

/// The gateway's public key for browsers, to subscribe with; asked from the web app's own
/// site, so open to every origin.
async fn vapid(State(gateway): State<Arc<Gateway>>) -> axum::response::Response {
    match &gateway.settings.web {
        Some(web) => (
            [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")],
            Json(json!({ "key": web.vapid.public() })),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use reqwest::dns::Resolve;

    use super::*;

    #[test]
    fn browsers_push_services_may_be_posted_to_and_nothing_behind_the_gateway() {
        for endpoint in [
            "https://fcm.googleapis.com/fcm/send/abc",
            "https://updates.push.services.mozilla.com/wpush/v2/abc",
            "https://web.push.apple.com/abc",
            "https://8.8.8.8/push",
            "https://[2001:4860:4860::8888]/push",
        ] {
            assert!(may_post_to(endpoint), "{endpoint}");
        }
        for endpoint in [
            "http://fcm.googleapis.com/fcm/send/abc",
            "https://127.0.0.1/push",
            "https://127.1/push",
            "https://0x7f000001/push",
            "https://0.0.0.0/push",
            "https://[::1]/push",
            "https://[::]/push",
            "https://[::127.0.0.1]/push",
            "https://[::ffff:10.0.0.1]/push",
            "https://10.0.0.1/push",
            "https://172.16.5.4/push",
            "https://192.168.0.1/push",
            "https://100.64.0.1/push",
            "https://169.254.169.254/latest/meta-data",
            "https://[fe80::1]/push",
            "https://[fd12:3456::1]/push",
            "https://[fec0::1]/push",
            "https://[64:ff9b::a00:1]/push",
            "https://[::ffff:0:10.0.0.1]/push",
            "https://[2002:7f00:1::]/push",
            "https://[2001:0:7f00:1::1]/push",
            "https://[2001:db8::1]/push",
            "https://224.0.0.1/push",
            "https://255.255.255.255/push",
            "file:///etc/passwd",
            "/push",
        ] {
            assert!(!may_post_to(endpoint), "{endpoint}");
        }
    }

    #[tokio::test]
    async fn a_name_of_this_machine_leads_nowhere() {
        let found = OnTheInternet.resolve("localhost".parse().unwrap()).await;
        assert!(found.is_err());
    }
}
