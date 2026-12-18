//! Looks for a newer release on GitHub.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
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
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    /// "sha256:<hex>", given by GitHub for recent uploads
    #[serde(default)]
    digest: Option<String>,
}

fn agent(secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(secs))).http_status_as_error(false).build().into()
}

/// The latest published release; None when there is none (or the repository is private).
fn latest() -> Result<Option<Release>, String> {
    let mut resp = agent(10)
        .get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "MKV-Batch-update-check")
        .call()
        .map_err(|e| format!("cannot reach GitHub: {e}"))?;
    if resp.status() == 404 {
        return Ok(None);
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
    Ok((!release.draft && !release.prerelease).then_some(release))
}

pub fn check() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let Some(release) = latest()? else {
        return Ok(UpdateInfo { current, latest: None, newer: false, notes: String::new() });
    };
    let newer = is_newer(&release.tag_name, &current);
    let notes: String = release.body.unwrap_or_default().chars().take(2000).collect();
    Ok(UpdateInfo { current, latest: Some(release.tag_name.trim_start_matches('v').to_string()), newer, notes })
}

/// Downloads the latest release's exe, checks its size and SHA-256, and puts it in place of the running exe
/// (Windows lets a running exe be renamed: it becomes "<name>.old.exe", removed at the next start).
pub fn install(current_exe: &Path, current_version: &str) -> Result<(), String> {
    let release = latest()?.ok_or("no release published")?;
    if !is_newer(&release.tag_name, current_version) {
        return Err("already up to date".into());
    }
    let asset = release.assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with(".exe")).ok_or("the latest release has no exe")?;
    // Only this repository's own downloads
    if !asset.browser_download_url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
        return Err("unexpected download address".into());
    }
    let mut resp = agent(600).get(&asset.browser_download_url).header("User-Agent", "MKV-Batch-update").call().map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("download failed: GitHub answered {}", resp.status()));
    }
    let bytes = resp.body_mut().with_config().limit(asset.size + 1).read_to_vec().map_err(|e| format!("download failed: {e}"))?;
    if bytes.len() as u64 != asset.size {
        return Err("download incomplete".into());
    }
    if let Some(expected) = asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")) {
        let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        if !got.eq_ignore_ascii_case(expected) {
            return Err("the downloaded file does not match the release (SHA-256)".into());
        }
    }

    let new = sibling(current_exe, "new");
    let old = sibling(current_exe, "old");
    std::fs::write(&new, &bytes).map_err(|e| format!("cannot write next to the app ({}): {e}", new.display()))?;
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(current_exe, &old) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("cannot replace the app: {e}"));
    }
    if let Err(e) = std::fs::rename(&new, current_exe) {
        let _ = std::fs::rename(&old, current_exe);
        let _ = std::fs::remove_file(&new);
        return Err(format!("cannot replace the app: {e}"));
    }
    Ok(())
}

/// Removes the exe left by the last update.
pub fn clean_up(current_exe: &Path) {
    let _ = std::fs::remove_file(sibling(current_exe, "old"));
}

/// "mkv-batch.exe" → "mkv-batch.old.exe"
fn sibling(exe: &Path, tag: &str) -> PathBuf {
    let stem = exe.file_stem().unwrap_or_default().to_string_lossy();
    exe.with_file_name(format!("{stem}.{tag}.exe"))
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

    /// Downloads the real latest exe in place of a dummy one: run with `cargo test --lib -- --ignored`
    #[test]
    #[ignore]
    fn installs_the_latest_exe() {
        let dir = std::env::temp_dir().join(format!("mkvbatch-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("MKV Batch.exe");
        std::fs::write(&exe, "old version").unwrap();
        assert_eq!(install(&exe, "1.0.0").unwrap_err(), "already up to date");
        install(&exe, "0.9.0").unwrap();
        assert!(std::fs::metadata(&exe).unwrap().len() > 1_000_000);
        assert_eq!(std::fs::read_to_string(dir.join("MKV Batch.old.exe")).unwrap(), "old version");
        clean_up(&exe);
        assert!(!dir.join("MKV Batch.old.exe").exists() && !dir.join("MKV Batch.new.exe").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
