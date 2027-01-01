//! The optional Nuzky account (`crates/account`): what Settings › Account does. The window gets the status only, never
//! a token.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::Result;
use nuzky_account::{Account, Provider, Status};

/// The sign-in waiting for the browser, so Cancel and a new attempt can end it.
static WAITING: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// The phone's name, once `on_phone` said that Nuzky runs on one.
static PHONE: OnceLock<String> = OnceLock::new();

/// Nuzky runs on the phone called `name`, which the account's history shows beside what the phone changed.
pub fn on_phone(name: &str) {
    PHONE.set(name.to_owned()).ok();
}

pub(crate) fn phone() -> Option<&'static str> {
    PHONE.get().map(String::as_str)
}

/// Debug builds can sign in to a test server on 127.0.0.1 (`NUZKY_ACCOUNT_ISSUER`) and keep the
/// tokens in a file (`NUZKY_TEST_ACCOUNT_KEYCHAIN`), as the end-to-end flow does; release builds
/// always use account.nuzky.app and the system keychain.
pub fn account() -> Account {
    let account = server_account();
    if phone().is_some() { account.on_phone() } else { account }
}

fn server_account() -> Account {
    let dir = nuzky_session::store::data_dir();
    #[cfg(debug_assertions)]
    if let Ok(issuer) = std::env::var("NUZKY_ACCOUNT_ISSUER")
        && issuer.starts_with("http://127.0.0.1:")
    {
        let vault = match std::env::var_os("NUZKY_TEST_ACCOUNT_KEYCHAIN") {
            Some(path) => nuzky_account::Vault::File(path.into()),
            None => nuzky_account::Vault::Keychain,
        };
        return Account::with(issuer, dir, vault);
    }
    Account::new(dir)
}

/// The account; with `renew`, its tokens renewed when they are about to expire, and then synced.
pub fn status(renew: bool) -> Result<Status> {
    let status = account().status(renew)?;
    if renew && matches!(status, Status::SignedIn { .. }) {
        crate::sync::nudge();
    }
    Ok(status)
}

/// A new sign-in, which ends the one waiting before it; Cancel ends it from now on, also before `sign_in` runs.
pub fn begin_sign_in() -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(earlier) = WAITING.lock().unwrap().replace(cancel.clone()) {
        earlier.store(true, Ordering::Relaxed);
    }
    cancel
}

/// Opens the browser with `open` to sign in the attempt `begin_sign_in` started, and answers once it came back, was
/// cancelled or timed out.
pub fn sign_in(
    provider: Provider,
    another_account: bool,
    cancel: Arc<AtomicBool>,
    open: impl FnOnce(&str) -> Result<()>,
) -> Result<Status> {
    let result = account().sign_in(provider, another_account, &cancel, open);
    let mut waiting = WAITING.lock().unwrap();
    if waiting.as_ref().is_some_and(|current| Arc::ptr_eq(current, &cancel)) {
        *waiting = None;
    }
    if matches!(result, Ok(Status::SignedIn { .. })) {
        signed_in();
    }
    result
}

/// Somebody signed in: their style, their teams, and their projects on other devices, come along.
pub fn signed_in() {
    crate::sync::nudge();
    crate::team_sync::account_changed(&account());
    if let Some(nearby) = crate::nearby::nearby() {
        nearby.signed_in();
    }
}

/// Signs this phone in with the code a computer shows.
pub fn sign_in_with_code(code: &str) -> Result<Status> {
    if matches!(account().status(false)?, Status::SignedIn { .. }) {
        leave();
    }
    let status = account().sign_in_with_code(code, crate::sync::computer());
    signed_in();
    status
}

/// A code for a phone to sign in to this computer's account with; none when signed out.
pub fn phone_code() -> Result<Option<nuzky_account::Code>> {
    account().new_code(crate::sync::computer())
}

/// Ends the sign-in here and on the server.
pub fn sign_out() -> Result<Status> {
    leave();
    let status = account().sign_out().inspect_err(|_| signed_in())?;
    crate::team_sync::account_changed(&account());
    Ok(status)
}

/// Takes this device off the account's list and ends its connections.
fn leave() {
    if let Some(nearby) = crate::nearby::nearby() {
        nearby.sign_out();
    }
}

pub fn cancel_sign_in() {
    if let Some(waiting) = WAITING.lock().unwrap().take() {
        waiting.store(true, Ordering::Relaxed);
    }
}
