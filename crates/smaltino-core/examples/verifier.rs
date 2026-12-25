//! A headless new device that asks to be verified, for trying the verification against
//! another client's app (Element X in an emulator, say): signs in, asks the account's
//! verified devices to verify it, prints every stage and the emoji to compare, and then
//! does what it is told through a file.
//!
//!     cargo run -p smaltino-core --example verifier -- http://localhost:38008 grace grace-secret /tmp/answer
//!
//! When the emoji are printed, write `yes` or `no` into the file named last: `yes` says
//! that they match. It ends when the verification is done or has ended otherwise, and
//! after ten minutes at the latest.
//!
//! With the account's recovery key as a fifth argument, the device is let in with that
//! first: it then holds the account's secrets as they are in secret storage, the current
//! backup's key among them, and asks to be verified all the same.
#![recursion_limit = "256"]

use std::time::Duration;

use smaltino_core::{App, StoreConfig, Verification};
use tokio::sync::mpsc;

/// How long a request waits to be taken up before it is made again: a device hears of a
/// new sign-in only a moment later, and drops a request from one it has not heard of. (An
/// app in an emulator can take twenty seconds to show a request.)
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(60);

#[tokio::main]
#[allow(clippy::too_many_lines)] // one run, told in order
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // With RUST_LOG set to a filter (`matrix_sdk_crypto::verification=info`, ...), the SDK's
    // log goes to stderr.
    if let Ok(filter) = std::env::var("RUST_LOG") {
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new(filter))
            .with_writer(std::io::stderr)
            .with_ansi(false)
            .init();
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (server, user, password, answer, recovery_key) = match args.as_slice() {
        [server, user, password, answer] => (server, user, password, answer, None),
        [server, user, password, answer, key] => (server, user, password, answer, Some(key)),
        _ => {
            eprintln!("usage: verifier SERVER USER PASSWORD ANSWER_FILE [RECOVERY_KEY]");
            std::process::exit(2);
        }
    };
    let _ = std::fs::remove_file(answer);
    let dir = tempfile::tempdir()?;
    let store = StoreConfig {
        base: dir.path().to_string_lossy().into_owned(),
        key: None,
    };
    let app = App::login(&store, server, user, password, "smaltino verifier").await?;
    println!("signed in as {} device {}", app.user_id(), app.device_id());

    let (to_stages, mut stages) = mpsc::unbounded_channel::<Verification>();
    let _stages = app.subscribe_verification(Box::new(move |now| drop(to_stages.send(now))));
    let (to_security, mut security) = mpsc::unbounded_channel();
    let _security = app.subscribe_security(Box::new(move |state| {
        let _ = to_security.send(state);
    }));
    app.start_sync().await;
    if let Some(key) = recovery_key {
        app.recover(key).await?;
        println!("let in with the recovery key");
    }

    app.request_verification().await?;
    println!("asked to be verified");
    let deadline = tokio::time::sleep(Duration::from_secs(600));
    tokio::pin!(deadline);
    let mut again = tokio::time::interval(ASK_AGAIN_AFTER);
    again.tick().await;
    let mut look = tokio::time::interval(Duration::from_millis(200));
    let mut at = Verification::Idle;
    let mut answered = false;
    loop {
        tokio::select! {
            () = &mut deadline => {
                println!("gave up after ten minutes, at {at:?}");
                break;
            }
            Some(now) = stages.recv() => {
                at = now;
                match &at {
                    Verification::Comparing { emoji, numbers } => {
                        let shown: Vec<String> =
                            emoji.iter().map(|e| format!("{} {}", e.symbol, e.description)).collect();
                        println!("to compare: {} {numbers:?}", shown.join(" | "));
                    }
                    Verification::Done => {
                        println!("stage: Done");
                        break;
                    }
                    Verification::Cancelled { reason, by_us } => {
                        println!("stage: Cancelled (by us: {by_us}): {reason}");
                        break;
                    }
                    Verification::Choosing { .. } => {
                        // The other side has a camera; this one has no screen to scan.
                        println!("stage: a code is possible; taking the emoji");
                        app.compare_emoji_instead().await?;
                    }
                    other => println!("stage: {other:?}"),
                }
            }
            Some(state) = security.recv() => println!("security: {state:?}"),
            _ = again.tick() => {
                if matches!(at, Verification::Waiting { .. }) {
                    println!("not taken up yet: asking again");
                    app.request_verification().await?;
                }
            }
            _ = look.tick() => {
                if answered || !matches!(at, Verification::Comparing { .. }) {
                    continue;
                }
                let Ok(said) = std::fs::read_to_string(answer) else { continue };
                match said.trim() {
                    "yes" => {
                        answered = true;
                        println!("told that they match");
                        app.confirm_verification().await?;
                    }
                    "no" => {
                        answered = true;
                        println!("told that they do not match");
                        app.reject_verification().await?;
                    }
                    _ => {}
                }
            }
        }
    }
    // What the device is taken for at the end, once that has settled.
    tokio::time::sleep(Duration::from_secs(3)).await;
    while let Ok(state) = security.try_recv() {
        println!("security: {state:?}");
    }
    app.end_verification().await;
    Ok(())
}
