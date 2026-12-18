//! Looks for a newer release on GitHub.

use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const REPO: &str = "AlbanPatault/MKV_Batch_Tauri";
pub const RELEASES_PAGE: &str = "https://github.com/AlbanPatault/MKV_Batch_Tauri/releases/latest";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    /// None when no release is published (or the repository is still private)
    pub latest: Option<String>,
    pub newer: bool,
    pub notes: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

pub fn check() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut resp = agent
        .get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "MKV-Batch-update-check")
        .call()
        .map_err(|e| format!("cannot reach GitHub: {e}"))?;
    if resp.status() == 404 {
        return Ok(UpdateInfo { current, latest: None, newer: false, notes: String::new() });
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub answered {}", resp.status()));
    }
    // A release body can be long; cap what is read
    let release: Release = resp
        .body_mut()
        .with_config()
        .limit(1 << 20)
        .read_json()
        .map_err(|e| format!("unreadable answer from GitHub: {e}"))?;
    if release.draft || release.prerelease {
        return Ok(UpdateInfo { current, latest: None, newer: false, notes: String::new() });
    }
    let newer = is_newer(&release.tag_name, &current);
    let notes: String = release.body.unwrap_or_default().chars().take(2000).collect();
    Ok(UpdateInfo { current, latest: Some(release.tag_name.trim_start_matches('v').to_string()), newer, notes })
}

/// "v1.10.0" > "1.9.3"; anything unparsable is not newer.
pub fn is_newer(tag: &str, current: &str) -> bool {
    match (parse(tag), parse(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn parse(v: &str) -> Option<Vec<u64>> {
    let core = v.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let parts: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty() && p.len() <= 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("1.10.0", "1.9.3"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert!(is_newer("v1.0.0-rc1", "0.9.0"));
    }

    /// Calls GitHub: run with `cargo test --lib -- --ignored`
    #[test]
    #[ignore]
    fn asks_github() {
        let info = check().unwrap();
        println!("{info:?}");
        assert_eq!(info.current, env!("CARGO_PKG_VERSION"));
    }
}
