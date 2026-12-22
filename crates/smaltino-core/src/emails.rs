//! Email addresses on the account, as Element has them: listed, added and taken off. An
//! address is added in two steps. The server mails a code to it (`send_email_code`), and the
//! address goes on the account once that code is given back, or once the link in the mail
//! was opened, and the user's password says it is them (`add_email`). A server that verifies
//! addresses itself (asaroton) mails both a code and a link; Synapse a link alone.
//!
//! What an address is for is the server's business: finding the account by it, or getting a
//! new password through it where the server offers that. Nothing here tells an identity
//! server of it.

use std::collections::HashMap;

use matrix_sdk::ruma::{
    ClientSecret, OwnedClientSecret, OwnedSessionId, UInt,
    api::{
        client::{
            account::request_3pid_management_token_via_email, discovery::get_capabilities,
            uiaa::AuthData,
        },
        error::ErrorKind,
    },
    thirdparty::Medium,
};
use serde::Serialize;

use matrix_sdk::config::RequestConfig;

use crate::{App, Error, Result};

/// The email addresses on the account, and whether the server lets them be changed here.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct EmailAddresses {
    /// In the order the server lists them.
    pub addresses: Vec<String>,
    /// Whether the server lets addresses be added and taken off (`m.3pid_changes`).
    pub can_change: bool,
}

/// An address on its way onto the account: what the server knows the mailing by.
#[derive(Clone, Debug)]
pub(crate) struct Mailing {
    secret: OwnedClientSecret,
    sid: OwnedSessionId,
    /// Where the code from the mail is handed back; none where the server only takes the link.
    submit_url: Option<String>,
    /// The how-manieth mail this is: a mail asked for again is the next.
    attempt: u32,
    /// Whether the code was taken: tried again (after a wrong password), it is not given again.
    confirmed: bool,
}

/// The addresses being added, by address.
pub(crate) type Mailings = std::sync::Mutex<HashMap<String, Mailing>>;

/// What a failed request about an address means for the user, where it is about the address.
fn about_address(e: &matrix_sdk::Error) -> Option<Error> {
    match e.client_api_error_kind()? {
        ErrorKind::ThreepidInUse => Some(Error::EmailInUse),
        ErrorKind::ThreepidDenied => Some(Error::EmailDenied),
        ErrorKind::ThreepidAuthFailed => Some(Error::EmailNotConfirmed),
        ErrorKind::LimitExceeded { .. } => Some(Error::EmailTooSoon),
        _ => None,
    }
}

fn address_error(e: matrix_sdk::Error) -> Error {
    about_address(&e).unwrap_or_else(|| e.into())
}

impl App {
    /// The account's email addresses, and whether they can be changed here.
    pub async fn email_addresses(&self) -> Result<EmailAddresses> {
        let listed = self.client.account().get_3pids().await?;
        let capabilities = self
            .client
            .send(get_capabilities::v3::Request::new())
            .await?
            .capabilities;
        Ok(EmailAddresses {
            addresses: listed
                .threepids
                .into_iter()
                .filter(|id| id.medium == Medium::Email)
                .map(|id| id.address)
                .collect(),
            can_change: capabilities.thirdparty_id_changes.enabled,
        })
    }

    /// Has the server mail a code to `address`, to add it to the account; asked again for
    /// the same address, it mails again (no more than one a minute, the server may say).
    pub async fn send_email_code(&self, address: &str) -> Result<()> {
        self.parental.check()?;
        let address = address.trim().to_owned();
        if !address.contains('@') {
            return Err(Error::NotAnEmail);
        }
        let (secret, attempt) = match self.mailings.lock().unwrap().get(&address) {
            Some(before) => (before.secret.clone(), before.attempt + 1),
            None => (ClientSecret::new(), 1),
        };
        // Not tried again by itself: a server that says "not yet" means a minute, and the
        // user is to hear that now.
        let mailed = self
            .client
            .send(request_3pid_management_token_via_email::v3::Request::new(
                secret.clone(),
                address.clone(),
                UInt::from(attempt),
            ))
            .with_request_config(RequestConfig::new().disable_retry())
            .await
            .map_err(|e| address_error(e.into()))?;
        self.mailings.lock().unwrap().insert(
            address,
            Mailing {
                secret,
                sid: mailed.sid,
                submit_url: mailed.submit_url,
                attempt,
                confirmed: false,
            },
        );
        Ok(())
    }

    /// Puts `address` on the account, after its mail: with the `code` from it, or, without
    /// one, once the link in it was opened; and the user's `password`.
    pub async fn add_email(
        &self,
        address: &str,
        code: Option<String>,
        password: &str,
    ) -> Result<()> {
        self.parental.check()?;
        let address = address.trim();
        let mailing = self
            .mailings
            .lock()
            .unwrap()
            .get(address)
            .cloned()
            .ok_or(Error::NoEmailCode)?;
        if let Some(code) = code
            .map(|code| code.trim().to_owned())
            .filter(|code| !code.is_empty() && !mailing.confirmed)
        {
            let submit_url = mailing.submit_url.as_deref().ok_or(Error::EmailLinkOnly)?;
            let answer = self
                .client
                .http_client()
                .raw()
                .post(submit_url)
                .header("content-type", "application/json")
                .body(
                    serde_json::json!({
                        "sid": mailing.sid,
                        "client_secret": mailing.secret,
                        "token": code,
                    })
                    .to_string(),
                )
                .send()
                .await
                // (Not reached: the apps say so in their own words, `Error::failure`.)
                .map_err(|e| Error::Http(e.into()))?;
            if !answer.status().is_success() {
                return Err(if answer.status().is_client_error() {
                    Error::WrongEmailCode
                } else {
                    Error::Email(crate::words::t_with(
                        "the server answered {status}",
                        &[("status", &answer.status())],
                    ))
                });
            }
            if let Some(kept) = self.mailings.lock().unwrap().get_mut(address) {
                kept.confirmed = true;
            }
        }
        let user = self.client.user_id().ok_or(Error::NotSignedIn)?.to_string();
        let account = self.client.account();
        // The first attempt is answered with what the server wants to see; the second
        // brings it.
        let asked = match account.add_3pid(&mailing.secret, &mailing.sid, None).await {
            Ok(_) => None,
            Err(e) => match e.as_uiaa_response() {
                Some(wanted) => Some(wanted.clone()),
                None => return Err(address_error(e)),
            },
        };
        if let Some(wanted) = asked {
            let proof: AuthData = crate::account::proof(&user, password, &wanted);
            if let Err(e) = account
                .add_3pid(&mailing.secret, &mailing.sid, Some(proof))
                .await
            {
                return Err(match about_address(&e) {
                    Some(said) => said,
                    None if crate::account::wrong_password(&e) => Error::WrongPassword,
                    None => e.into(),
                });
            }
        }
        self.mailings.lock().unwrap().remove(address);
        Ok(())
    }

    /// Takes `address` off the account.
    pub async fn remove_email(&self, address: &str) -> Result<()> {
        self.parental.check()?;
        self.client
            .account()
            .delete_3pid(address, Medium::Email, None)
            .await?;
        Ok(())
    }
}
