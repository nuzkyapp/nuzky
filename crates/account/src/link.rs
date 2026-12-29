//! Signing in a phone with a code a signed-in computer shows. The code stands for the account for a few minutes and
//! works once; the phone trades it for a sign-in of its own, with PKCE as in the browser, so no token is ever shown.

use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, anyhow, bail, ensure};
use nuzky_oauth::{Attempt, Callback};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{Account, Registration, Status, WHO};

const LINK: &str = "/api/auth/link";
const PAGE: &str = "/link";
/// Nothing listens there: the server answers the code to the phone itself.
const CALLBACK: &str = "http://127.0.0.1:1/auth/callback";
const SECRET_CHARS: usize = 43;

/// The code a computer shows.
#[derive(Clone, Debug)]
pub struct Code {
    pub id: String,
    /// What the QR code holds.
    pub url: String,
    pub expires_in: u64,
}

/// What became of a code.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "LinkState"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum State {
    Waiting,
    /// The phone called `device` signed in with it.
    Used {
        device: Option<String>,
    },
    Expired,
}

/// Whose account a code signs in to, and the computer that shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub email: String,
    #[serde(default)]
    pub name: Option<String>,
    pub computer: String,
}

/// How the account can be signed in to besides email.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SignInOptions"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Options {
    pub apple: bool,
    pub google: bool,
}

/// The secret in what was scanned: the address of the account's page, or the one that page opens the app with.
fn secret_in(text: &str) -> Option<&str> {
    let secret = match text.trim().split_once("/link#") {
        Some((_, secret)) => secret,
        None => text.trim().strip_prefix("nuzky://link?secret=")?,
    };
    let valid =
        secret.len() == SECRET_CHARS && secret.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid.then_some(secret)
}

fn answered<T: DeserializeOwned>(response: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<T> {
    let mut response = response.map_err(|error| anyhow!("SIGN_IN_FAILED: Could not reach {WHO}: {error}"))?;
    match response.status().as_u16() {
        200 => {}
        404 => bail!("CODE_ENDED: the code was used or is too old"),
        429 => bail!("TOO_MANY: {WHO} asks to wait"),
        status => bail!("SIGN_IN_FAILED: {WHO} answered {status}"),
    }
    let body = response.body_mut().with_config().limit(nuzky_oauth::MAX_BYTES).read_to_string()?;
    serde_json::from_str(&body).with_context(|| format!("SIGN_IN_FAILED: Reading the answer of {WHO}"))
}

impl Account {
    /// How the sign-in page can sign in besides email.
    pub fn options(&self) -> Result<Options> {
        let mut url = self.url("/api/auth/sign-in/options");
        if self.phone {
            url = nuzky_oauth::with_query(&url, &[crate::ON_PHONE]);
        }
        answered(nuzky_oauth::http().get(&url).header("Accept", "application/json").call())
    }

    /// A new code for a phone to sign in with, shown on `computer`; none when signed out.
    pub fn new_code(&self, computer: &str) -> Result<Option<Code>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Answer {
            id: String,
            secret: String,
            expires_in: u64,
        }
        let url = self.url(LINK);
        let body = serde_json::to_vec(&json!({ "computer": computer.chars().take(80).collect::<String>() }))?;
        let sent = self.authorized(None, |http, token| {
            http.post(&url)
                .header("Authorization", format!("Bearer {token}"))
                .header("Accept", "application/json")
                .header("Content-Type", "application/json")
                .send(&body[..])
        })?;
        let Some((_, status, answer)) = sent else { return Ok(None) };
        ensure!(status == 200, "SYNC_FAILED: {WHO} answered {status}");
        let answer: Answer = serde_json::from_str(&answer).context("SYNC_FAILED: Reading the code")?;
        let url = format!("{}#{}", self.url(PAGE), answer.secret);
        Ok(Some(Code { id: answer.id, url, expires_in: answer.expires_in }))
    }

    /// What became of the code `id`.
    pub fn code_state(&self, id: &str) -> Result<State> {
        let url = format!("{}/{}", self.url(LINK), nuzky_oauth::encode(id));
        match self.read(&url)? {
            Some(answer) => serde_json::from_str(&answer).context("SYNC_FAILED: Reading the code"),
            None => Ok(State::Expired),
        }
    }

    /// Whose account the scanned code signs in to, without using it up.
    pub fn read_code(&self, scanned: &str) -> Result<Offer> {
        let secret = secret_in(scanned).context("NO_CODE: this is no code of Nuzky's")?;
        let body = serde_json::to_vec(&json!({ "secret": secret }))?;
        let url = self.url(&format!("{LINK}/peek"));
        answered(nuzky_oauth::http().post(&url).header("Content-Type", "application/json").send(&body[..]))
    }

    /// Signs this phone, called `device`, in with the scanned code.
    pub fn sign_in_with_code(&self, scanned: &str, device: &str) -> Result<Status> {
        #[derive(Deserialize)]
        struct Answer {
            url: String,
        }
        let secret = secret_in(scanned).context("NO_CODE: this is no code of Nuzky's")?;
        self.vault.check(crate::NAME)?;
        {
            let _lock = crate::lock(&self.dir)?;
            Registration::load_or_create(&self.dir)?;
        }
        let attempt = Attempt::new(CALLBACK.into());
        let challenge = attempt.challenge();
        let http = nuzky_oauth::http();
        let asked = http
            .get(self.authorize_url(&attempt, &challenge, &[]))
            .header("Accept", "text/html")
            .call()
            .map_err(|error| anyhow!("SIGN_IN_FAILED: Could not reach {WHO}: {error}"))?;
        let page = asked.headers().get("location").and_then(|to| to.to_str().ok()).unwrap_or_default();
        let query = page.split_once('?').map(|(_, query)| query).unwrap_or_default();
        ensure!(page.contains("/sign-in?"), "SIGN_IN_FAILED: {WHO} did not ask to sign in");
        let device: String = device.chars().take(80).collect();
        let body = serde_json::to_vec(&json!({ "secret": secret, "device": device, "oauth_query": query }))?;
        let url = self.url(&format!("{LINK}/redeem"));
        let answer: Answer = answered(http.post(&url).header("Content-Type", "application/json").send(&body[..]))?;
        let back = answer.url.strip_prefix(CALLBACK).and_then(|rest| rest.strip_prefix('?'));
        let back = back.context("SIGN_IN_FAILED: the answer goes elsewhere")?;
        match nuzky_oauth::parse_callback(back, &attempt.state, WHO) {
            Ok(Callback::Code(code)) => self.finish(&attempt, &code, &AtomicBool::new(false)),
            _ => bail!("SIGN_IN_FAILED: {WHO} gave no code"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::secret_in;

    #[test]
    fn only_a_code_of_nuzkys_is_read() {
        let secret = "a".repeat(43);
        assert_eq!(secret_in(&format!("https://account.nuzky.app/link#{secret}")), Some(&secret[..]));
        assert_eq!(secret_in(&format!(" nuzky://link?secret={secret}\n")), Some(&secret[..]));
        for other in ["https://example.com", "https://account.nuzky.app/link#short", "WIFI:S:home;;"] {
            assert_eq!(secret_in(other), None);
        }
    }
}
