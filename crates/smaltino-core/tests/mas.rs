//! Signing in at a server that leaves sign-ins to an authentication service (OAuth 2.0),
//! against the lab server of scripts/lab-mas.sh, whose address is in `SMALTINO_MAS_URL`.
//! Without it the tests pass without doing anything. What a browser does in between (the
//! server's own page) is the browser tests' part (web/e2e), except where a test here signs
//! in to see what comes after: then it posts the page's forms itself, as `qr.rs` does.

mod common;
mod renewing;

use renewing::Renewing;
use smaltino_core::{App, SignInWays, StoreConfig, sign_in_ways};

fn mas_url() -> Option<String> {
    std::env::var("SMALTINO_MAS_URL")
        .ok()
        .filter(|url| !url.is_empty())
}

/// The servers say how one signs in: the one with an authentication service in the
/// browser, the others with a password.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_says_how_one_signs_in() {
    if let Some(mas) = mas_url() {
        let ways = sign_in_ways(&mas).await.unwrap();
        assert_eq!(
            ways,
            SignInWays {
                password: false,
                browser: true,
                sso: false,
                create: true,
            }
        );
    }
    if let Ok(sso) = std::env::var("SMALTINO_SSO_URL") {
        let ways = sign_in_ways(&sso).await.unwrap();
        assert_eq!(
            ways,
            SignInWays {
                password: false,
                browser: false,
                sso: true,
                create: false,
            }
        );
    }
    if let Ok(lab) = std::env::var("SMALTINO_LAB_URL") {
        let ways = sign_in_ways(&lab).await.unwrap();
        assert_eq!(
            ways,
            SignInWays {
                password: true,
                browser: false,
                sso: false,
                create: false,
            }
        );
    }
}

/// Beginning a sign-in makes the app known to the server and gives the address of the
/// server's page, which asks for what a device of this app needs and comes back where
/// the app said.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_begins_at_the_servers_own_page() {
    let Some(mas) = mas_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let begun = App::begin_oauth(
        &store,
        &mas,
        "http://localhost:5173/oauth.html",
        "http://localhost:5173/",
        false,
    )
    .await
    .unwrap();
    let url = url::Url::parse(begun.url()).unwrap();
    let asked: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
    assert!(!asked.contains_key("prompt"));
    assert_eq!(asked["response_type"], "code");
    assert_eq!(asked["redirect_uri"], "http://localhost:5173/oauth.html");
    assert_eq!(asked["code_challenge_method"], "S256");
    assert!(
        asked["scope"].contains("urn:matrix:org.matrix.msc2967.client:api:*")
            || asked["scope"].contains("urn:matrix:client:api:*"),
        "{}",
        asked["scope"]
    );
    assert_ne!(asked["client_id"], "");
    // Only the address that carries this sign-in's state answers it. Any other, made up
    // by a link or another app, is passed over: it neither finishes the sign-in nor ends it.
    let forged = "http://localhost:5173/oauth.html?state=other&code=none";
    assert!(!begun.answers(forged));
    assert!(begun.answers(&format!(
        "http://localhost:5173/oauth.html?code=x&state={}",
        asked["state"]
    )));
    let refused = begun.finish(forged).await;
    assert!(
        matches!(refused, Err(smaltino_core::Error::NotTheAnswer)),
        "{:?}",
        refused.err()
    );
}

/// Ask the authentication service for its registration page. No browser form is
/// submitted. Both new-device flows use the regular callback, with separate states.
#[tokio::test(flavor = "multi_thread")]
async fn account_creation_asks_for_the_servers_own_registration_page() {
    let Some(mas) = mas_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let back = "http://localhost:5173/oauth.html";
    let home = "http://localhost:5173/";
    let signup = App::begin_signup(&store, &mas, back, home, false)
        .await
        .unwrap();
    let login = App::begin_oauth(&store, &mas, back, home, false)
        .await
        .unwrap();
    let page = url::Url::parse(signup.url()).unwrap();
    let usual = url::Url::parse(login.url()).unwrap();
    assert_eq!(page.origin(), usual.origin());
    assert_eq!(page.path(), usual.path());
    assert!(!usual.query_pairs().any(|(key, _)| key == "prompt"));
    let mut params = page
        .query_pairs()
        .into_owned()
        .filter(|(key, _)| key == "prompt");
    assert_eq!(params.next().unwrap().1, "create");
    assert_eq!(params.next(), None);
    let asked: std::collections::HashMap<_, _> = page.query_pairs().into_owned().collect();
    assert_eq!(asked["redirect_uri"], back);
    assert_eq!(asked["response_type"], "code");
    assert_eq!(asked["code_challenge_method"], "S256");
    assert_ne!(asked["code_challenge"], "");
    assert_ne!(asked["state"], "");
    let reply = format!("{back}?code=x&state={}", asked["state"]);
    assert!(signup.answers(&reply));
    assert!(!login.answers(&reply));
}

/// The QR fixture offers OAuth for existing accounts without advertising creation.
/// A stale selection must not silently open an ordinary sign-in.
#[tokio::test(flavor = "multi_thread")]
async fn oauth_alone_does_not_offer_account_creation() {
    let Ok(server) = std::env::var("SMALTINO_OAUTH_LAB_URL") else {
        return;
    };
    let ways = sign_in_ways(&server).await.unwrap();
    assert!(ways.browser);
    assert!(!ways.create);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let result = App::begin_signup(
        &store,
        &server,
        "net.oele.smaltino:/oauth",
        "https://smaltino.org/",
        true,
    )
    .await;
    assert!(matches!(result, Err(smaltino_core::Error::NoSignUp)));
}

/// The older way through a browser (single sign-on) comes back with a token that signs in
/// whoever hands it over, and with nothing of the server's that says which sign-in it
/// answers. So the address it comes back to carries a word only this sign-in knows, and an
/// address without it (a forged one, with someone else's token) is not taken.
#[tokio::test(flavor = "multi_thread")]
async fn a_single_sign_on_answer_carries_the_word_its_sign_in_gave() {
    let Ok(sso) = std::env::var("SMALTINO_SSO_URL") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let begun = App::begin_sso(&store, &sso, "net.oele.smaltino:/sso", "a test")
        .await
        .unwrap();
    let url = url::Url::parse(begun.url()).unwrap();
    let back = url
        .query_pairs()
        .find(|(name, _)| name == "redirectUrl")
        .map(|(_, back)| back.into_owned())
        .expect("where the browser comes back to");
    let back = url::Url::parse(&back).unwrap();
    let word = back
        .query_pairs()
        .find(|(name, _)| name == "smaltino_sso")
        .map(|(_, word)| word.into_owned())
        .expect("the word only this sign-in knows");
    assert!(word.len() >= 16, "{word}");
    let forged = "net.oele.smaltino:/sso?loginToken=someone-elses";
    assert!(!begun.answers(forged));
    assert!(begun.answers(&format!(
        "net.oele.smaltino:/sso?smaltino_sso={word}&loginToken=x"
    )));
    let refused = begun.finish(forged).await;
    assert!(
        matches!(refused, Err(smaltino_core::Error::NotTheAnswer)),
        "{:?}",
        refused.err()
    );
}

/// Signed in at MAS's page, through a proxy in front of the lab Synapse: a request that set
/// out with the token before a renewal and is refused after it goes again with the new
/// token, with no second renewal; requests refused at the same moment make one renewal
/// between them; and the app is never signed out (`tests/renewing`). Only requests through
/// the SDK: Synapse has no search with the extension's filters, which the core sends past it.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_refused_around_a_renewal_goes_again_and_renews_once() {
    let Some(mas) = mas_url() else { return };
    common::init_logging();
    let name = format!("renewm{}", common::run());
    let made = std::process::Command::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/lab-mas.sh"
    ))
    .args(["user", &name, "renew-secret-1"])
    .output()
    .expect("scripts/lab-mas.sh to run");
    assert!(
        made.status.success(),
        "making the account: {}",
        String::from_utf8_lossy(&made.stderr)
    );
    let proxy = common::Proxy::start(&mas);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let app = renewing::signed_in_at_the_page(&store, proxy.url(), &name, "renew-secret-1").await;
    Renewing::new(&app, &proxy).await.all_of_it(false).await;
}
