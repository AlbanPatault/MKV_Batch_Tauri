//! Run journal: one JSON file per run in the app's `logs` folder, newest kept, oldest pruned.

use crate::runner::{FileDone, Finished};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Runs kept on disk
pub const KEEP: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunLog {
    /// Also the file name: start time in milliseconds
    pub id: u64,
    /// Batch, Folder, External, or Queue · Batch…
    pub source: String,
    pub folder: String,
    /// Replace or output folder, rename pattern…
    pub options: String,
    pub mkvmerge: String,
    /// Why nothing ran (plan error, no space…)
    pub error: Option<String>,
    pub files: Vec<FileLog>,
    pub finished: Option<Finished>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileLog {
    #[serde(flatten)]
    pub done: FileDone,
    pub command: String,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A new run id: the time in ms, moved on when two runs start in the same millisecond
pub fn new_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = now_ms();
    let mut last = LAST.load(Ordering::SeqCst);
    loop {
        let id = now.max(last + 1);
        match LAST.compare_exchange(last, id, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return id,
            Err(current) => last = current,
        }
    }
}

pub fn save(dir: &Path, log: &RunLog) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(log).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{}.json", log.id)), json).map_err(|e| e.to_string())?;
    let files = log_files(dir);
    for old in files.iter().skip(KEEP) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// Newest first; unreadable files are skipped.
pub fn list(dir: &Path) -> Vec<RunLog> {
    log_files(dir).iter().filter_map(|p| serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()).collect()
}

pub fn clear(dir: &Path) {
    for f in log_files(dir) {
        let _ = std::fs::remove_file(f);
    }
}

/// `<id>.json` files, newest first
fn log_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<(u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let p = e.ok()?.path();
            let id = p.file_name()?.to_str()?.strip_suffix(".json")?.parse().ok()?;
            Some((id, p))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_lists_and_prunes() {
        let dir = std::env::temp_dir().join(format!("mkvbatch-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for id in 1..=(KEEP as u64 + 3) {
            save(&dir, &RunLog { id, source: "Batch".into(), ..Default::default() }).unwrap();
        }
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let logs = list(&dir);
        assert_eq!(logs.len(), KEEP);
        assert_eq!(logs[0].id, KEEP as u64 + 3);
        assert_eq!(logs.last().unwrap().id, 4);
        clear(&dir);
        assert!(list(&dir).is_empty());
        let (a, b) = (new_id(), new_id());
        assert!(b > a);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
