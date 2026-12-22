//! JSON files kept by the app (settings, queue), written so that an interrupted write never loses the last version.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Another program (antivirus, backup) may hold a file for a moment
const TRIES: u32 = 5;
const WAIT: Duration = Duration::from_millis(40);

fn retry<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 1..TRIES {
        match f() {
            Err(e) if e.kind() != io::ErrorKind::NotFound => std::thread::sleep(WAIT),
            r => return r,
        }
    }
    f()
}

/// Writes a temporary file in the same folder, then puts it in place of `path` in one step.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // The process id keeps two copies of the app from writing the same temporary file
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(name);
    let written = std::fs::File::create(&temp)
        // On the disk before the old version goes, or a power cut could leave an empty file
        .and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()))
        .and_then(|_| retry(|| std::fs::rename(&temp, path)));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// `name.unreadable.json` in `dir`, numbered when there is already one
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let stem = name.split('.').next().unwrap_or(name);
    let mut path = dir.join(format!("{stem}.unreadable.json"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem}.unreadable-{n}.json"));
        n += 1;
    }
    path
}

#[derive(Default)]
struct Guard {
    /// The file could be neither read nor renamed: it must be set aside before anything is written over it
    must_set_aside: bool,
    /// The data has moved or the app is quitting: later saves are ignored
    closed: bool,
}

/// One file; its lock makes saves follow one another, wherever they come from.
pub struct JsonFile {
    path: PathBuf,
    guard: Mutex<Guard>,
}

#[derive(Debug, PartialEq)]
pub enum Loaded<T> {
    Missing,
    Read(T),
    /// Kept under another name when that was possible
    Unreadable(Option<PathBuf>),
}

impl JsonFile {
    pub fn new(path: PathBuf) -> Self {
        JsonFile { path, guard: Mutex::default() }
    }

    fn aside_name(&self) -> PathBuf {
        free_name(self.path.parent().unwrap_or(Path::new(".")), &self.path.file_name().unwrap_or_default().to_string_lossy())
    }

    fn set_aside(&self) -> io::Result<PathBuf> {
        let to = self.aside_name();
        retry(|| std::fs::rename(&self.path, &to))?;
        Ok(to)
    }

    /// Keeps a copy under the name an unreadable file gets.
    pub fn copy_aside(&self) -> io::Result<PathBuf> {
        let to = self.aside_name();
        write(&to, &std::fs::read(&self.path)?)?;
        Ok(to)
    }

    /// Reads the file. One that makes no sense is renamed, so that the next save does not erase it.
    pub fn load<T: DeserializeOwned>(&self) -> Loaded<T> {
        self.load_if(|_| true)
    }

    /// Same, `valid` having the last word on what was read.
    pub fn load_if<T: DeserializeOwned>(&self, valid: impl Fn(&T) -> bool) -> Loaded<T> {
        let mut guard = self.guard.lock().unwrap();
        self.remove_leftovers();
        match retry(|| std::fs::read(&self.path)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Loaded::Missing,
            Ok(bytes) => {
                if let Some(value) = serde_json::from_slice(&bytes).ok().filter(|v| valid(v)) {
                    return Loaded::Read(value);
                }
            }
            Err(_) => {}
        }
        let aside = self.set_aside();
        guard.must_set_aside = aside.is_err();
        Loaded::Unreadable(aside.ok())
    }

    pub fn save(&self, value: &impl Serialize) -> Result<(), String> {
        let mut guard = self.guard.lock().unwrap();
        if guard.closed {
            return Ok(());
        }
        if guard.must_set_aside {
            match self.set_aside() {
                Ok(_) => guard.must_set_aside = false,
                Err(e) if e.kind() == io::ErrorKind::NotFound => guard.must_set_aside = false,
                Err(e) => return Err(e.to_string()),
            }
        }
        let json = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
        write(&self.path, &json).map_err(|e| e.to_string())
    }

    /// Later saves are ignored, until `reopen`. A save in progress ends first.
    pub fn close(&self) {
        self.guard.lock().unwrap().closed = true;
    }

    pub fn reopen(&self) {
        self.guard.lock().unwrap().closed = false;
    }

    /// Temporary files of a write that was cut. Recent ones may belong to another copy of the app.
    fn remove_leftovers(&self) {
        let (Some(dir), Some(name)) = (self.path.parent(), self.path.file_name()) else { return };
        let start = format!("{}.", name.to_string_lossy());
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let old = || e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > Duration::from_secs(60)));
            if n.starts_with(&start) && n.ends_with(".tmp") && old() {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mkvbatch-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn saves_over_the_old_version_and_leaves_no_temporary_file() {
        let dir = temp("save");
        let f = JsonFile::new(dir.join("sub").join("settings.json"));
        assert_eq!(f.load::<Vec<u32>>(), Loaded::Missing);
        f.save(&vec![1, 2, 3]).unwrap();
        f.save(&vec![4]).unwrap();
        assert_eq!(f.load(), Loaded::Read(vec![4]));
        assert_eq!(names(&dir.join("sub")), ["settings.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_keeps_the_last_version() {
        let dir = temp("fails");
        let f = JsonFile::new(dir.join("settings.json"));
        f.save(&1).unwrap();
        // A folder where the temporary file should be: as if the disk refused it
        std::fs::create_dir(dir.join(format!("settings.json.{}.tmp", std::process::id()))).unwrap();
        assert!(f.save(&2).is_err());
        assert_eq!(f.load(), Loaded::Read(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_file_is_kept_under_another_name() {
        let dir = temp("unreadable");
        let path = dir.join("settings.json");
        let f = JsonFile::new(path.clone());
        for (content, kept) in [("{\"theme\": \"li", "settings.unreadable.json"), ("", "settings.unreadable-2.json")] {
            std::fs::write(&path, content).unwrap();
            assert_eq!(f.load::<Vec<u32>>(), Loaded::Unreadable(Some(dir.join(kept))));
            f.save(&vec![1]).unwrap();
            assert_eq!(std::fs::read_to_string(dir.join(kept)).unwrap(), content);
        }
        assert_eq!(f.load(), Loaded::Read(vec![1]));
        assert!(matches!(f.load_if(|v: &Vec<u32>| v.len() > 1), Loaded::Unreadable(Some(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Held by another program without sharing: neither read nor renamed, and not erased later
    #[cfg(windows)]
    #[test]
    fn a_locked_file_is_not_erased_by_the_next_save() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp("locked");
        let path = dir.join("settings.json");
        std::fs::write(&path, "[7]").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let f = JsonFile::new(path.clone());
        assert_eq!(f.load::<Vec<u32>>(), Loaded::Unreadable(None));
        assert!(f.save(&vec![1]).is_err());
        drop(held);
        f.save(&vec![1]).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("settings.unreadable.json")).unwrap(), "[7]");
        assert_eq!(f.load(), Loaded::Read(vec![1]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_from_several_threads_never_mix() {
        let dir = temp("threads");
        let f = JsonFile::new(dir.join("settings.json"));
        std::thread::scope(|s| {
            for n in 0..4usize {
                let f = &f;
                s.spawn(move || (0..10).for_each(|_| f.save(&vec![n; 500 * (n + 1)]).unwrap()));
            }
        });
        let Loaded::Read(v) = f.load::<Vec<usize>>() else { panic!() };
        assert!(v.len() == 500 * (v[0] + 1) && v.iter().all(|x| *x == v[0]));
        assert_eq!(names(&dir), ["settings.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_closed_file_ignores_saves() {
        let dir = temp("closed");
        let f = JsonFile::new(dir.join("settings.json"));
        f.close();
        f.save(&1).unwrap();
        assert!(names(&dir).is_empty());
        f.reopen();
        f.save(&1).unwrap();
        assert_eq!(f.load(), Loaded::Read(1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
