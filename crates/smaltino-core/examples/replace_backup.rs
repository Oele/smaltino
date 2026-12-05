//! Replaces an account's message backup with a new one, as another client does that finds
//! fault with a backup or is told to start it anew, and puts the new backup's key under the
//! account's recovery key. For trying what the account's other devices make of that (an
//! app in an emulator, say). The device it signs in as is never verified, so it hands the
//! new key to no other device.
//!
//!     cargo run -p smaltino-core --example replace_backup -- http://localhost:38008 grace grace-secret "EsUJ PV7o ..."
//!
//! Prints the backup version before and after.

use matrix_sdk::Client;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [server, user, password, recovery_key] = args.as_slice() else {
        eprintln!("usage: replace_backup SERVER USER PASSWORD RECOVERY_KEY");
        std::process::exit(2);
    };
    let other = Client::builder().homeserver_url(server).build().await?;
    other
        .matrix_auth()
        .login_username(user, password)
        .initial_device_display_name("another client")
        .send()
        .await?;
    let backups = other.encryption().backups();
    println!(
        "backup on the server before: {:?}",
        backups.fetch_exists_on_server().await
    );
    backups.create().await?;
    other
        .encryption()
        .secret_storage()
        .open_secret_store(recovery_key)
        .await?
        .export_secrets()
        .await?;
    let version = other
        .send(matrix_sdk::ruma::api::client::backup::get_latest_backup_info::v3::Request::new())
        .await?;
    println!("backup version now: {}", version.version);
    Ok(())
}
