//! Runs the push gateway. Its settings come from the environment:
//!
//! - `SMALTINO_PUSH_SERVICE_ACCOUNT`: the file with the key of the Firebase service account.
//! - `SMALTINO_PUSH_LISTEN`: where to listen; `127.0.0.1:8468` unless said. The gateway
//!   speaks plain HTTP and belongs behind a web server that speaks HTTPS.
//! - `SMALTINO_PUSH_APP_IDS`: the apps it serves, with commas between; `net.oele.smaltino`
//!   unless said.
//! - `SMALTINO_PUSH_LOG`: what to log; `info` unless said.
//! - `SMALTINO_PUSH_VAPID_KEY`: the file with the gateway's key for Web Push (PKCS#8); made
//!   there if it is not, and kept. Without it, no Web Push.
//! - `SMALTINO_PUSH_WEB_APP_IDS`: the web apps it serves through Web Push; `net.oele.smaltino.web`
//!   unless said.
//! - `SMALTINO_PUSH_VAPID_SUBJECT`: who sends, as the push services are told: an address of the
//!   app; `https://chat.cluephone.org` unless said.
//! - `SMALTINO_PUSH_APNS_KEY`: the file with the key for Apple's push service, as Apple gives
//!   it to download (a `.p8`). Without it, nothing for Apple's devices. With it, also:
//!   - `SMALTINO_PUSH_APNS_KEY_ID` and `SMALTINO_PUSH_APNS_TEAM_ID`: what Apple knows the key
//!     by, and the developer team it belongs to;
//!   - `SMALTINO_PUSH_APNS_TOPIC`: the app's bundle identifier; `net.oele.smaltino` unless said;
//!   - `SMALTINO_PUSH_APNS_APP_IDS`: the apps it serves through Apple's service proper (builds
//!     that Apple gave out, to testers or in its store); `net.oele.smaltino.ios` unless said;
//!   - `SMALTINO_PUSH_APNS_SANDBOX_APP_IDS`: those it serves through Apple's sandbox (builds
//!     that Xcode installed, and simulators); `net.oele.smaltino.ios.dev` unless said.

use std::{env, process::ExitCode};

use smaltino_push::{
    FCM, Gateway, ServiceAccount, Settings, WebSettings,
    apns::{APNS, AppleSettings, Key, SANDBOX},
    webpush::Vapid,
};

#[tokio::main]
async fn main() -> ExitCode {
    // What it is, for the tool that installs it (deploy/push/smaltino-push-deploy.sh), which
    // asks this of an upload before it lets it take the running gateway's place.
    if env::args().nth(1).as_deref() == Some("--version") {
        println!("smaltino-push {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let filter = env::var("SMALTINO_PUSH_LOG").unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            tracing::error!("{why}");
            ExitCode::FAILURE
        }
    }
}

/// Web Push, where the gateway has a key for it: the one kept, or a new one, kept from now on.
fn web() -> Result<Option<WebSettings>, String> {
    let Ok(path) = env::var("SMALTINO_PUSH_VAPID_KEY") else {
        return Ok(None);
    };
    let der = match std::fs::read(&path) {
        Ok(der) => der,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let der = Vapid::generate()?;
            write_private(&path, &der)?;
            tracing::info!(%path, "a new key for Web Push, kept");
            der
        }
        Err(e) => return Err(format!("{path}: {e}")),
    };
    let subject = env::var("SMALTINO_PUSH_VAPID_SUBJECT")
        .unwrap_or_else(|_| "https://chat.cluephone.org".into());
    let app_ids =
        env::var("SMALTINO_PUSH_WEB_APP_IDS").unwrap_or_else(|_| "net.oele.smaltino.web".into());
    Ok(Some(WebSettings {
        vapid: Vapid::from_pkcs8(&der, &subject).map_err(|e| format!("{path}: {e}"))?,
        app_ids: app_ids
            .split(',')
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty())
            .collect(),
        anywhere: false,
    }))
}

/// The names in a setting, with commas between; `unless` where it is not set.
fn listed(setting: &str, unless: &str) -> Vec<String> {
    env::var(setting)
        .unwrap_or_else(|_| unless.into())
        .split(',')
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty())
        .collect()
}

/// Apple's push service, where the gateway has a key for it.
fn apple() -> Result<Option<AppleSettings>, String> {
    let Ok(path) = env::var("SMALTINO_PUSH_APNS_KEY") else {
        return Ok(None);
    };
    let pem = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let needed = |setting: &str| env::var(setting).map_err(|_| format!("{setting} is not set"));
    let key = Key::from_pem(
        &pem,
        &needed("SMALTINO_PUSH_APNS_KEY_ID")?,
        &needed("SMALTINO_PUSH_APNS_TEAM_ID")?,
    )
    .map_err(|e| format!("{path}: {e}"))?;
    let proper = listed("SMALTINO_PUSH_APNS_APP_IDS", "net.oele.smaltino.ios");
    let sandbox = listed(
        "SMALTINO_PUSH_APNS_SANDBOX_APP_IDS",
        "net.oele.smaltino.ios.dev",
    );
    Ok(Some(AppleSettings {
        key,
        topic: env::var("SMALTINO_PUSH_APNS_TOPIC").unwrap_or_else(|_| "net.oele.smaltino".into()),
        apps: proper
            .into_iter()
            .map(|app| (app, APNS.to_owned()))
            .chain(sandbox.into_iter().map(|app| (app, SANDBOX.to_owned())))
            .collect(),
    }))
}

/// Writes a file only its owner may read.
fn write_private(path: &str, contents: &[u8]) -> Result<(), String> {
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path).map_err(|e| format!("{path}: {e}"))?;
    file.write_all(contents).map_err(|e| format!("{path}: {e}"))
}

async fn run() -> Result<(), String> {
    let path = env::var("SMALTINO_PUSH_SERVICE_ACCOUNT")
        .map_err(|_| "SMALTINO_PUSH_SERVICE_ACCOUNT is not set")?;
    let read = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let account: ServiceAccount =
        serde_json::from_str(&read).map_err(|e| format!("{path}: {e}"))?;
    let listen = env::var("SMALTINO_PUSH_LISTEN").unwrap_or_else(|_| "127.0.0.1:8468".into());
    let app_ids = env::var("SMALTINO_PUSH_APP_IDS").unwrap_or_else(|_| "net.oele.smaltino".into());
    let settings = Settings {
        account,
        app_ids: app_ids
            .split(',')
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty())
            .collect(),
        fcm: env::var("SMALTINO_PUSH_FCM").unwrap_or_else(|_| FCM.into()),
        web: web()?,
        apple: apple()?,
    };
    let project = settings.account.project_id.clone();
    let gateway = Gateway::new(settings)?;
    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .map_err(|e| format!("{listen}: {e}"))?;
    tracing::info!(%listen, %project, "the push gateway is listening");
    axum::serve(listener, gateway.router())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| e.to_string())
}
