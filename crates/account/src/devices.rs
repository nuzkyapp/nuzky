//! The devices signed in to the account, which tell a phone where on the same network the person's computer is and
//! which key it proves itself with. Projects and videos never pass the server: they go straight between the devices.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{Account, Registration, WHO};

const DEVICES: &str = "/api/auth/devices";

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "DeviceKind"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Computer,
    Phone,
}

/// A device as it says where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Presence {
    pub name: String,
    pub kind: Kind,
    /// The SHA-256 of the key the device proves itself with, in hex.
    pub key: String,
    /// Its addresses in private networks; none for a phone, which nobody connects to.
    pub addresses: Vec<String>,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub key: String,
    #[serde(default)]
    pub addresses: Vec<String>,
    #[serde(default)]
    pub port: u16,
}

#[derive(Debug)]
pub struct Devices {
    /// The account's id.
    pub subject: String,
    /// When the account was made, in milliseconds since 1970.
    pub created_ms: u64,
    pub devices: Vec<Device>,
}

impl Account {
    /// What the account calls this device; none before the first sign-in.
    pub fn device_id(&self) -> Option<String> {
        let reg = Registration::load(&self.dir)?;
        Some(reg.host_id.trim_start_matches("urn:uuid:").to_owned())
    }

    /// The account's devices, this one among them; none when signed out.
    pub fn devices(&self) -> Result<Option<Devices>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Made {
            created_at: String,
        }
        #[derive(Deserialize)]
        struct Answer {
            account: Made,
            devices: Vec<Device>,
        }
        let url = self.url(DEVICES);
        let Some((subject, status, body)) = self.authorized(None, |http, token| {
            http.get(&url)
                .header("Authorization", format!("Bearer {token}"))
                .header("Accept", "application/json")
                .call()
        })?
        else {
            return Ok(None);
        };
        ensure!(status == 200, "SYNC_FAILED: {WHO} answered {status}");
        let answer: Answer = serde_json::from_str(&body).context("SYNC_FAILED: Reading the account's devices")?;
        let created =
            answer.account.created_at.parse::<jiff::Timestamp>().context("SYNC_FAILED: Reading the account")?;
        let created_ms = u64::try_from(created.as_millisecond()).unwrap_or(0);
        Ok(Some(Devices { subject, created_ms, devices: answer.devices }))
    }

    /// Tells the account where this device is; false when signed out.
    pub fn announce(&self, presence: &Presence) -> Result<bool> {
        let Some(id) = self.device_id() else { return Ok(false) };
        let url = format!("{}/{}", self.url(DEVICES), nuzky_oauth::encode(&id));
        let body = serde_json::to_vec(presence)?;
        let sent = self.authorized(None, |http, token| {
            http.put(&url)
                .header("Authorization", format!("Bearer {token}"))
                .header("Accept", "application/json")
                .header("Content-Type", "application/json")
                .send(&body[..])
        })?;
        let Some((_, status, _)) = sent else { return Ok(false) };
        ensure!(status == 200, "SYNC_FAILED: {WHO} answered {status}");
        Ok(true)
    }

    /// Takes this device off the account's list, before it signs out.
    pub fn leave(&self) -> Result<()> {
        let Some(id) = self.device_id() else { return Ok(()) };
        let url = format!("{}/{}", self.url(DEVICES), nuzky_oauth::encode(&id));
        self.authorized(None, |http, token| {
            http.delete(&url).header("Authorization", format!("Bearer {token}")).call()
        })?;
        Ok(())
    }
}
