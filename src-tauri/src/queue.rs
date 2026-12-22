//! The queue, kept beside the settings from one start to the next. The window owns its entries; this side only stores
//! them, and never starts one.

use crate::store::{JsonFile, Loaded};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// To raise when an older version could misread the file: it then sets it aside
const VERSION: u32 = 1;

pub const QUIT: &str = "stopped when the app was closed";
pub const CUT: &str = "the app closed unexpectedly during this entry: its last file may be incomplete";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub source: String,
    pub title: String,
    pub detail: String,
    /// Checked when the queue is loaded, otherwise passed as they are
    pub request: Value,
    pub options: Value,
    /// waiting, running, done, failed or cancelled
    pub state: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub succeeded: usize,
    #[serde(default)]
    pub failed: usize,
    #[serde(default)]
    pub skipped: usize,
}

#[derive(Serialize, Deserialize)]
struct Content {
    version: u32,
    items: Vec<Value>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Restored {
    pub items: Vec<Item>,
    /// Something could not be read; the path of the file kept then, if any
    pub unreadable: Option<Option<PathBuf>>,
}

pub struct QueueFile {
    file: JsonFile,
    lock: PathBuf,
    /// Held by one copy of the app at a time: two would erase each other's entries, or run them twice
    owner: Mutex<Option<std::fs::File>>,
}

impl QueueFile {
    pub fn new(path: PathBuf) -> Self {
        QueueFile { lock: path.with_extension("lock"), file: JsonFile::new(path), owner: Mutex::default() }
    }

    /// False when another copy of the app has the queue. It may be one that is quitting: waits a little.
    pub fn acquire(&self) -> bool {
        let mut owner = self.owner.lock().unwrap();
        for _ in 0..10 {
            if owner.is_some() {
                return true;
            }
            match take(&self.lock) {
                Ok(f) => *owner = Some(f),
                Err(e) if !in_use(&e) => return true, // Folder that cannot be written: saving will say so
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        owner.is_some()
    }

    /// The entries of last time. Those done are left out; the one that was running is marked as stopped and is not put
    /// back in line: its files already replaced would be processed twice.
    pub fn load(&self, valid: impl Fn(&Item) -> bool) -> Restored {
        let content = match self.file.load_if(|c: &Content| c.version <= VERSION) {
            Loaded::Missing => return Restored::default(),
            Loaded::Unreadable(kept) => return Restored { items: Vec::new(), unreadable: Some(kept) },
            Loaded::Read(c) => c,
        };
        let count = content.items.len();
        let mut items: Vec<Item> = content.items.into_iter().filter_map(|v| serde_json::from_value(v).ok()).filter(|i| valid(i)).collect();
        let unreadable = (items.len() < count).then(|| self.file.copy_aside().ok());
        stop_running(&mut items, CUT);
        items.retain(|i| i.state != "done");
        Restored { items, unreadable }
    }

    pub fn save(&self, items: &[Item]) -> Result<(), String> {
        let items = items.iter().map(|i| serde_json::to_value(i).map_err(|e| e.to_string())).collect::<Result<_, _>>()?;
        self.file.save(&Content { version: VERSION, items })
    }

    /// The app is about to quit or restart: nothing more is written, and another copy may take the queue.
    pub fn close(&self) {
        self.file.close();
        *self.owner.lock().unwrap() = None;
    }

    pub fn reopen(&self) {
        self.file.reopen();
        self.acquire();
    }

    /// Ignores what the window saves while the run is being stopped to quit.
    pub fn freeze(&self) {
        self.file.close();
    }

    /// After `freeze`, once the run has ended cleanly: says so on the entry that was running.
    pub fn stopped_to_quit(&self) {
        // Another copy of the app may be running the queue
        if self.owner.lock().unwrap().is_none() {
            return;
        }
        self.file.reopen();
        if let Loaded::Read(c) = self.file.load::<Content>() {
            let mut items: Vec<Item> = c.items.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
            stop_running(&mut items, QUIT);
            let _ = self.save(&items);
        }
        self.file.close();
    }
}

fn stop_running(items: &mut [Item], why: &str) {
    for i in items.iter_mut().filter(|i| i.state == "running") {
        i.state = "cancelled".into();
        i.message = why.into();
    }
}

/// A file nobody else can open, which Windows removes when the app ends, even badly.
#[cfg(windows)]
fn take(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE).open(path)
}

#[cfg(windows)]
fn in_use(e: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    e.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
}

#[cfg(not(windows))]
fn take(path: &Path) -> io::Result<std::fs::File> {
    let f = std::fs::File::create(path)?;
    f.try_lock().map_err(io::Error::from)?;
    Ok(f)
}

#[cfg(not(windows))]
fn in_use(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::WouldBlock
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mkvbatch-queue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn item(title: &str, state: &str) -> Item {
        Item {
            source: "Batch".into(), title: title.into(), detail: String::new(), request: json!({ "kind": "same" }), options: json!({}),
            state: state.into(), message: String::new(), succeeded: 0, failed: 0, skipped: 0,
        }
    }

    fn seen(items: &[Item]) -> Vec<(&str, &str, &str)> {
        items.iter().map(|i| (i.title.as_str(), i.state.as_str(), i.message.as_str())).collect()
    }

    #[test]
    fn restores_what_is_left_and_never_puts_the_running_entry_back() {
        let dir = temp("restore");
        let q = QueueFile::new(dir.join("queue.json"));
        assert_eq!(q.load(|_| true), Restored::default());
        q.save(&[item("a", "done"), item("b", "failed"), item("c", "running"), item("d", "waiting")]).unwrap();
        let r = q.load(|_| true);
        assert_eq!(r.unreadable, None);
        assert_eq!(seen(&r.items), [("b", "failed", ""), ("c", "cancelled", CUT), ("d", "waiting", "")]);
        assert_eq!(r.items[2], item("d", "waiting"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quitting_during_a_run_is_not_taken_for_a_crash() {
        let dir = temp("quit");
        let q = QueueFile::new(dir.join("queue.json"));
        assert!(q.acquire());
        q.save(&[item("a", "running"), item("b", "waiting")]).unwrap();
        q.freeze();
        q.save(&[]).unwrap();
        q.stopped_to_quit();
        q.save(&[]).unwrap();
        assert_eq!(seen(&q.load(|_| true).items), [("a", "cancelled", QUIT), ("b", "waiting", "")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_what_it_cannot_read() {
        let dir = temp("unreadable");
        let path = dir.join("queue.json");
        let q = QueueFile::new(path.clone());
        let good = serde_json::to_value(item("a", "waiting")).unwrap();
        // One entry of an unknown shape, one refused by the app: the others are restored
        let refused = serde_json::to_value(item("b", "waiting")).unwrap();
        let text = json!({ "version": 1, "items": [good, { "x": 1 }, refused] }).to_string();
        std::fs::write(&path, &text).unwrap();
        let r = q.load(|i| i.title != "b");
        assert_eq!(seen(&r.items), [("a", "waiting", "")]);
        let kept = r.unreadable.unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), text);

        // Written by a later version, or cut
        for text in [json!({ "version": VERSION + 1, "items": [good] }).to_string(), "{\"version\": 1, \"it".into()] {
            std::fs::write(&path, &text).unwrap();
            let r = q.load(|_| true);
            assert!(r.items.is_empty());
            assert_eq!(std::fs::read_to_string(r.unreadable.unwrap().unwrap()).unwrap(), text);
            assert!(!path.exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_one_copy_of_the_app_has_the_queue() {
        let dir = temp("owner");
        let (a, b) = (QueueFile::new(dir.join("queue.json")), QueueFile::new(dir.join("queue.json")));
        assert!(a.acquire() && a.acquire());
        assert!(!b.acquire());
        a.close();
        assert!(b.acquire());
        drop(b);
        #[cfg(windows)]
        assert!(!dir.join("queue.lock").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
