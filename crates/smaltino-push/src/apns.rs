//! Apple's push service (APNs), for smaltino on an iPhone or an iPad.
//!
//! The pusher's key is the token Apple gave the app on that device, in hexadecimal. What
//! goes to Apple is as little as what goes to Google: which event in which room, and how
//! much is unread. An Apple device does not wake an app for that as Android does: it shows
//! a notification itself. So the notification says only that there is something new, in
//! words the app brings along in the device's language (`loc-key`), and is marked as one
//! the app may rewrite before it is shown (`mutable-content`): that is where the app can
//! fetch the message and decrypt it, once it has the part that does so.
//!
//! The gateway is known to Apple by a token it signs itself (ES256) with a key from the
//! developer account. Apple takes such a token for an hour and refuses one made anew more
//! often than every twenty minutes: one is used for fifty.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    rand::SystemRandom,
    signature::{self, EcdsaKeyPair},
};
use serde_json::json;
use tokio::sync::Mutex;

/// Apple's push service, for an app that Apple gave out: to testers, or in its store.
pub const APNS: &str = "https://api.push.apple.com";
/// And its sandbox, for an app that Xcode installed, and for a simulator.
pub const SANDBOX: &str = "https://api.sandbox.push.apple.com";

/// How long one token is used.
const TOKEN_LASTS: Duration = Duration::from_mins(50);

/// Apple's push service, for smaltino on Apple's devices.
pub struct AppleSettings {
    pub key: Key,
    /// The app's bundle identifier, which Apple calls the topic of a notification.
    pub topic: String,
    /// The apps whose notifications go to Apple, each with the service for it ([`APNS`] or
    /// [`SANDBOX`]): a device's token is good at the one it was given for and not the other.
    pub apps: Vec<(String, String)>,
}

/// The key the gateway signs its tokens for Apple with.
pub struct Key {
    pair: EcdsaKeyPair,
    /// What Apple knows the key by, and the developer team it belongs to.
    id: String,
    team: String,
    token: Mutex<Option<(String, SystemTime)>>,
}

impl Key {
    /// The key as Apple gives it to download (a `.p8` file: PKCS#8, in PEM), with its ID
    /// and the team's.
    pub fn from_pem(pem: &str, key_id: &str, team_id: &str) -> Result<Self, String> {
        let base64: String = pem
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .map(str::trim)
            .collect();
        let der = STANDARD
            .decode(base64)
            .map_err(|e| format!("the key is not PEM: {e}"))?;
        let pair = EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &der,
            &SystemRandom::new(),
        )
        .map_err(|e| format!("not an ECDSA P-256 key in PKCS#8: {e}"))?;
        if key_id.is_empty() || team_id.is_empty() {
            return Err("the key's ID and the team's ID are both needed".into());
        }
        Ok(Self {
            pair,
            id: key_id.to_owned(),
            team: team_id.to_owned(),
            token: Mutex::new(None),
        })
    }

    /// A token to send with: the one at hand while it lasts, else a new one.
    pub(crate) async fn token(&self) -> Result<String, String> {
        let mut kept = self.token.lock().await;
        let now = SystemTime::now();
        if let Some((token, until)) = kept.as_ref()
            && *until > now
        {
            return Ok(token.clone());
        }
        let issued = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let unsigned = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(json!({ "alg": "ES256", "kid": self.id }).to_string()),
            URL_SAFE_NO_PAD.encode(json!({ "iss": self.team, "iat": issued }).to_string()),
        );
        let signed = self
            .pair
            .sign(&SystemRandom::new(), unsigned.as_bytes())
            .map_err(|e| format!("signing failed: {e}"))?;
        let token = format!("{unsigned}.{}", URL_SAFE_NO_PAD.encode(signed.as_ref()));
        *kept = Some((token.clone(), now + TOKEN_LASTS));
        Ok(token)
    }

    /// Lets go of `token` if it is still the one at hand: Apple said it ran out.
    pub(crate) async fn forget(&self, token: &str) {
        let mut kept = self.token.lock().await;
        if kept.as_ref().is_some_and(|(at_hand, _)| at_hand == token) {
            *kept = None;
        }
    }
}
