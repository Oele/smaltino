//! The account itself: its password changed, the account deleted, or, for an account that
//! signs in at its server's own page, the address where those are done.

use matrix_sdk::ruma::api::client::uiaa::{
    AuthData, MatrixUserIdentifier, Password, UiaaInfo, UserIdentifier,
};

use crate::{App, Error, Result};

/// The proof a server asks for, with `password`, for the session it gave in `asked`.
pub(crate) fn proof(user: &str, password: &str, asked: &UiaaInfo) -> AuthData {
    let mut proof = Password::new(
        UserIdentifier::Matrix(MatrixUserIdentifier::new(user.to_owned())),
        password.to_owned(),
    );
    proof.session.clone_from(&asked.session);
    AuthData::Password(proof)
}

/// Whether what the server answered says the password was not the right one: asked again,
/// or refused.
pub(crate) fn wrong_password(e: &matrix_sdk::Error) -> bool {
    e.as_uiaa_response().is_some()
        || e.as_client_api_error()
            .is_some_and(|api| api.status_code.as_u16() == 403)
}

impl App {
    /// Where the account is managed, for one that signed in at its server's own page
    /// (OAuth 2.0, as matrix.org has it): its password, its sessions and deleting it are done
    /// there, not here. Nothing for an account with a password of its own here.
    pub async fn account_page(&self) -> Option<String> {
        let oauth = self.client.oauth();
        oauth.user_session()?;
        oauth
            .server_metadata()
            .await
            .ok()?
            .account_management_uri
            .map(|url| url.to_string())
    }

    /// Gives the account a new password, after the one it has now. The account's other
    /// sessions stay signed in.
    pub async fn change_password(&self, old: &str, new: &str) -> Result<()> {
        self.parental.check()?;
        let user = self.client.user_id().ok_or(Error::NotSignedIn)?.to_string();
        let account = self.client.account();
        // The first attempt is answered with what the server wants to see; the second
        // brings it.
        let Err(asked) = account.change_password(new, None).await else {
            return Ok(());
        };
        let Some(wanted) = asked.as_uiaa_response() else {
            return Err(asked.into());
        };
        match account
            .change_password(new, Some(proof(&user, old, wanted)))
            .await
        {
            Ok(_) => Ok(()),
            Err(e) if wrong_password(&e) => Err(Error::WrongPassword),
            Err(e) => Err(e.into()),
        }
    }

    /// Deletes the account for good, after its password: nobody can sign in to it again,
    /// and its name cannot be taken by anyone. With `erase`, the server is asked to forget
    /// what it sent as well, as far as it can (others keep what they received).
    pub async fn delete_account(&self, password: &str, erase: bool) -> Result<()> {
        self.parental.check()?;
        let user = self.client.user_id().ok_or(Error::NotSignedIn)?.to_string();
        let account = self.client.account();
        let Err(asked) = account.deactivate(None, None, erase).await else {
            return Ok(());
        };
        let Some(wanted) = asked.as_uiaa_response() else {
            return Err(asked.into());
        };
        match account
            .deactivate(None, Some(proof(&user, password, wanted)), erase)
            .await
        {
            Ok(_) => Ok(()),
            Err(e) if wrong_password(&e) => Err(Error::WrongPassword),
            Err(e) => Err(e.into()),
        }
    }
}
