//! User settings, saved as JSON in the app's config folder.

use crate::window_state::WindowState;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Empty = found automatically
    pub mkvmerge_path: String,
    pub last_folder: String,
    pub output_dir: String,
    pub replace_originals: bool,
    pub use_recycle_bin: bool,
    pub notify: bool,
    pub theme: String,
    pub rename_pattern: String,
    /// auto (follows the system), en or fr
    pub language: String,
    pub check_updates: bool,
    /// The Batch tour was seen (finished or skipped)
    pub tour_done: bool,
    /// Unix seconds
    pub last_update_check: u64,
    /// Folders are opened with their subfolders (a whole series)
    pub subfolders: bool,
    /// Written by Rust only
    pub window: WindowState,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mkvmerge_path: String::new(),
            last_folder: String::new(),
            output_dir: String::new(),
            replace_originals: false,
            use_recycle_bin: true,
            notify: true,
            theme: "dark".into(),
            rename_pattern: "Show - S01EXX".into(),
            language: "auto".into(),
            check_updates: true,
            tour_done: false,
            last_update_check: 0,
            subfolders: false,
            window: WindowState::default(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self).unwrap()).map_err(|e| e.to_string())
    }
}
