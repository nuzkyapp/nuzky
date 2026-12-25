//! The port of the Vite dev server that serves the UI in debug builds: 1420, or `NUZKY_DEV_PORT`, which
//! scripts/repro.py sets so the UI flows of several checkouts run at once.
use std::sync::LazyLock;
use tauri::utils::config::{Config, Csp};

const DEFAULT: &str = "localhost:1420";
static HOST: LazyLock<String> = LazyLock::new(|| {
    std::env::var("NUZKY_DEV_PORT")
        .ok()
        .and_then(|port| port.parse::<u16>().ok())
        .map_or_else(|| DEFAULT.to_owned(), |port| format!("localhost:{port}"))
});

pub fn origin() -> String {
    format!("http://{}", *HOST)
}

/// Points the page and its content security policy at that port instead of the one in tauri.conf.json.
pub fn apply(config: &mut Config) {
    config.build.dev_url = origin().parse().ok();
    if let Some(Csp::Policy(policy)) = &mut config.app.security.dev_csp {
        *policy = policy.replace(DEFAULT, &HOST);
    }
}
