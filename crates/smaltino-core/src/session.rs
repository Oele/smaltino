use matrix_sdk::authentication::matrix::MatrixSession;
use serde::{Deserialize, Serialize};

/// What must be kept between runs to resume as the same device: where the server is, who we
/// are, the access token, and which local store holds this device's keys and cache.
///
/// The platform decides where this lives (the browser's storage, the Android keystore, ...).
/// It contains the access token, so it deserves the same care as a password.
#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    pub homeserver: String,
    /// Name (browser) or directory (native) of the store created for this device at sign-in.
    pub store: String,
    #[serde(flatten)]
    pub matrix: MatrixSession,
    /// For a sign-in at the server's own page (OAuth 2.0): what the server knows this app
    /// by. The tokens of such a session are renewed as they are used, and each renewal
    /// has to be kept: see `App::subscribe_session`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_client: Option<String>,
    /// How often these tokens were renewed where renewals are shared between processes
    /// (`renewals.rs`): of two sessions kept for one device, the one renewed more often is
    /// the newer. Always 0 elsewhere, and then not written.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub renewals: u64,
}

// (serde hands it a reference.)
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(count: &u64) -> bool {
    *count == 0
}

impl Session {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_json(json: &str) -> crate::Result<Self> {
        Ok(serde_json::from_str(json)?)
    }

    /// This session with its store below `base`, under the name it was given at sign-in,
    /// whatever directory it was made in then. An app's files can be moved as a whole (iOS
    /// gives an app another folder at every update): the store is then where the app's
    /// files are now, and no longer where this session says.
    #[cfg(not(target_family = "wasm"))]
    #[must_use]
    pub fn below(mut self, base: &str) -> Self {
        if let Some(name) = std::path::Path::new(&self.store).file_name() {
            // Put together as `new_store_name` does: below the same base, the same directory.
            self.store = format!("{base}/{}", name.to_string_lossy());
        }
        self
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("homeserver", &self.homeserver)
            .field("store", &self.store)
            .field("user_id", &self.matrix.meta.user_id)
            .field("device_id", &self.matrix.meta.device_id)
            .finish_non_exhaustive()
    }
}
