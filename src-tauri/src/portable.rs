//! Where the app keeps its data: in the user's profile, or, in portable mode, in a "MKV Batch data" folder
//! next to the exe, so that the program can be carried on a USB drive with its settings.
//! Portable mode is on when that folder exists: Settings creates it, and so can the user before the first start.

use crate::store;
use std::io;
use std::path::{Path, PathBuf};

const FOLDER: &str = "MKV Batch data";
/// Left in the folder when portable mode is turned off: WebView2 still uses it then, the next start removes it
const LEAVING: &str = "remove-at-next-start";

/// The queue, beside the settings
pub const QUEUE: &str = "queue.json";

/// Name of the profile folders up to version 1.1.1
const OLD_ID: &str = "com.albanpatault.mkvbatch";

/// Moves the settings and logs of versions up to 1.1.1 to `profile`, once.
/// Gives the profile folder to use: the old one when the move is not possible, so that nothing is lost.
pub fn adopt_old_profile(profile: &Path) -> PathBuf {
    let old = profile.with_file_name(OLD_ID);
    if profile.join("settings.json").exists() || !old.join("settings.json").is_file() {
        return profile.to_path_buf();
    }
    let copied = std::fs::create_dir_all(profile).and_then(|_| copy_data(&old, profile));
    if copied.is_err() {
        // A half copy would hide the old settings at the next start
        let _ = std::fs::remove_file(profile.join("settings.json"));
        return old;
    }
    let _ = std::fs::remove_file(old.join("settings.json"));
    let _ = std::fs::remove_dir_all(old.join("logs"));
    let _ = std::fs::remove_dir(&old);
    profile.to_path_buf()
}

/// Removes the WebView2 cache of versions up to 1.1.1. False = still in use, try again later.
/// Kept while the old settings are there: an old version is then still used.
pub fn remove_old_cache(profile: &Path, local: &Path) -> bool {
    let old = local.with_file_name(OLD_ID);
    let cache = old.join("EBWebView");
    if profile.with_file_name(OLD_ID).join("settings.json").exists() || !old.exists() {
        return true;
    }
    if cache.exists() && std::fs::remove_dir_all(&cache).is_err() {
        return false;
    }
    let _ = std::fs::remove_dir(&old);
    true
}

#[derive(Clone, Debug, PartialEq)]
pub struct Storage {
    /// Settings, queue and logs
    pub data: PathBuf,
    /// WebView2's own files; None = its default place, in the user's profile
    pub webview: Option<PathBuf>,
    pub portable: bool,
}

/// The portable folder when there is one that can be written, else `profile`.
pub fn locate(exe_dir: &Path, profile: &Path) -> Storage {
    let data = exe_dir.join(FOLDER);
    if !data.is_dir() || data.join(LEAVING).exists() || !writable(&data) {
        return Storage { data: profile.to_path_buf(), webview: None, portable: false };
    }
    // Folder made by hand: start with the settings already used on this PC
    if !data.join("settings.json").exists() {
        let _ = copy_data(profile, &data);
        if !data.join(QUEUE).exists() {
            let _ = copy_queue(profile, &data);
        }
    }
    // WebView2 does not support a profile on a network drive
    let webview = (!on_network(&data)).then(|| data.join("webview"));
    Storage { data, webview, portable: true }
}

/// Moves settings, queue and logs to the other place; takes effect at the next start.
pub fn switch(on: bool, exe_dir: &Path, profile: &Path) -> Result<(), String> {
    let folder = exe_dir.join(FOLDER);
    let (from, to) = if on { (profile, folder.as_path()) } else { (folder.as_path(), profile) };
    if !writable(to) {
        return Err(format!("cannot write in {}", to.display()));
    }
    let failed = |e: io::Error| format!("cannot move the settings: {e}");
    if on {
        let _ = std::fs::remove_file(folder.join(LEAVING));
    }
    if let Err(e) = copy_queue(from, to).and_then(|_| copy_data(from, to)) {
        // Portable mode must not start with half of the data
        if on {
            let _ = std::fs::write(folder.join(LEAVING), "");
        }
        return Err(failed(e));
    }
    if !on {
        std::fs::write(folder.join(LEAVING), "").map_err(failed)?;
    }
    // Everything was copied
    for name in own_files(from) {
        let _ = std::fs::remove_file(from.join(name));
    }
    let _ = std::fs::remove_dir_all(from.join("logs"));
    Ok(())
}

/// Settings, queue, their unreadable versions set aside and what an interrupted write left
fn own_files(dir: &Path) -> Vec<String> {
    let ours = |n: &String| {
        ["settings.", "queue."].iter().any(|s| n.starts_with(s))
            && (n == "settings.json" || n == QUEUE || is_set_aside(n) || (n.contains(".json.") && n.ends_with(".tmp")))
    };
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(ours).collect()
}

fn is_set_aside(name: &str) -> bool {
    name.contains(".unreadable") && name.ends_with(".json")
}

/// Removes the folder of a portable mode that was turned off. False = still in use, try again later.
/// Only what the app wrote goes: a file the user put there stays, and the folder with it.
pub fn clean_up(exe_dir: &Path) -> bool {
    let folder = exe_dir.join(FOLDER);
    if !folder.join(LEAVING).exists() {
        return true;
    }
    let webview = folder.join("webview");
    if webview.exists() && std::fs::remove_dir_all(&webview).is_err() {
        return false;
    }
    // The mark stays when the folder does, else portable mode would come back
    let only_mark = std::fs::read_dir(&folder).is_ok_and(|d| d.count() == 1);
    if only_mark {
        let _ = std::fs::remove_file(folder.join(LEAVING));
        let _ = std::fs::remove_dir(&folder);
    }
    true
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!("~write-test-{}", std::process::id()));
    let ok = std::fs::create_dir_all(dir).is_ok() && std::fs::write(&probe, "").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// The queue, and the files set aside because they could not be read
fn copy_queue(from: &Path, to: &Path) -> io::Result<()> {
    for name in own_files(from).iter().filter(|n| is_set_aside(n)) {
        store::write(&store::free_name(to, name), &std::fs::read(from.join(name))?)?;
    }
    if from.join(QUEUE).is_file() {
        store::write(&to.join(QUEUE), &std::fs::read(from.join(QUEUE))?)?;
    } else if to.join(QUEUE).exists() {
        // An older queue left there must not come back
        std::fs::remove_file(to.join(QUEUE))?;
    }
    Ok(())
}

fn copy_data(from: &Path, to: &Path) -> io::Result<()> {
    if from.join("logs").is_dir() {
        std::fs::create_dir_all(to.join("logs"))?;
        for e in std::fs::read_dir(from.join("logs"))? {
            let e = e?;
            if e.path().is_file() {
                std::fs::copy(e.path(), to.join("logs").join(e.file_name()))?;
            }
        }
    }
    // Last: its presence says that the data is there
    if from.join("settings.json").is_file() {
        store::write(&to.join("settings.json"), &std::fs::read(from.join("settings.json"))?)?;
    }
    Ok(())
}

#[cfg(windows)]
fn on_network(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    const DRIVE_REMOTE: u32 = 4;
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    match prefix.kind() {
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
            // SAFETY: `root` is a null-terminated UTF-16 string that outlives the call
            unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE }
        }
        _ => false,
    }
}

#[cfg(not(windows))]
fn on_network(_: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mkvbatch-portable-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn read(p: PathBuf) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    /// (exe folder, profile with settings and a log)
    fn setup(name: &str) -> (PathBuf, PathBuf) {
        let dir = temp(name);
        let (exe, profile) = (dir.join("app"), dir.join("profile"));
        std::fs::create_dir_all(&exe).unwrap();
        std::fs::create_dir_all(profile.join("logs")).unwrap();
        std::fs::write(profile.join("settings.json"), "mine").unwrap();
        std::fs::write(profile.join("logs/1.json"), "log").unwrap();
        (exe, profile)
    }

    #[test]
    fn uses_the_profile_and_adds_no_folder_by_default() {
        let (exe, profile) = setup("default");
        assert_eq!(locate(&exe, &profile), Storage { data: profile.clone(), webview: None, portable: false });
        assert!(!exe.join(FOLDER).exists());
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn moves_the_profile_of_old_versions_once() {
        let dir = temp("rename");
        let (old, new) = (dir.join("roaming").join(OLD_ID), dir.join("roaming/app.mkvbatch"));
        let (old_local, local) = (dir.join("local").join(OLD_ID), dir.join("local/app.mkvbatch"));
        std::fs::create_dir_all(old.join("logs")).unwrap();
        std::fs::create_dir_all(old_local.join("EBWebView/Default")).unwrap();
        std::fs::write(old.join("settings.json"), "mine").unwrap();
        std::fs::write(old.join("logs/1.json"), "log").unwrap();

        // Old settings still there: the cache is not touched
        assert!(remove_old_cache(&new, &local) && old_local.exists());
        assert_eq!(adopt_old_profile(&new), new);
        assert_eq!((read(new.join("settings.json")), read(new.join("logs/1.json"))), ("mine".into(), "log".into()));
        assert!(!old.exists());
        assert!(remove_old_cache(&new, &local) && !old_local.exists());

        // An old version used again later does not replace the current settings, and keeps its own
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.json"), "other").unwrap();
        assert_eq!(adopt_old_profile(&new), new);
        assert_eq!((read(new.join("settings.json")), read(old.join("settings.json"))), ("mine".into(), "other".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_using_the_old_profile_when_it_cannot_be_moved() {
        let dir = temp("rename-fails");
        let old = dir.join(OLD_ID);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.json"), "mine").unwrap();
        // A file where the new folder should be
        std::fs::write(dir.join("app.mkvbatch"), "").unwrap();
        assert_eq!(adopt_old_profile(&dir.join("app.mkvbatch")), old);
        assert_eq!(read(old.join("settings.json")), "mine");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switches_to_portable_and_back() {
        let (exe, profile) = setup("switch");
        let folder = exe.join(FOLDER);
        switch(true, &exe, &profile).unwrap();
        assert_eq!(locate(&exe, &profile), Storage { data: folder.clone(), webview: Some(folder.join("webview")), portable: true });
        assert_eq!((read(folder.join("settings.json")), read(folder.join("logs/1.json"))), ("mine".into(), "log".into()));
        assert!(!profile.join("settings.json").exists() && !profile.join("logs").exists());

        std::fs::write(folder.join("settings.json"), "changed").unwrap();
        std::fs::write(folder.join(QUEUE), "waiting").unwrap();
        std::fs::write(folder.join("settings.unreadable.json"), "broken").unwrap();
        std::fs::write(folder.join("queue.json.12.tmp"), "").unwrap();
        std::fs::create_dir_all(folder.join("webview/x")).unwrap();
        switch(false, &exe, &profile).unwrap();
        assert!(!locate(&exe, &profile).portable);
        assert_eq!((read(profile.join("settings.json")), read(profile.join("logs/1.json"))), ("changed".into(), "log".into()));
        assert_eq!((read(profile.join(QUEUE)), read(profile.join("settings.unreadable.json"))), ("waiting".into(), "broken".into()));
        assert!(clean_up(&exe) && !folder.exists());

        // Portable again, the queue emptied meanwhile: the one of before does not come back
        std::fs::remove_file(profile.join(QUEUE)).unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join(QUEUE), "old").unwrap();
        switch(true, &exe, &profile).unwrap();
        assert!(!folder.join(QUEUE).exists() && folder.join("settings.unreadable.json").exists());
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn a_folder_made_by_hand_turns_portable_mode_on() {
        let (exe, profile) = setup("hand");
        std::fs::create_dir(exe.join(FOLDER)).unwrap();
        let s = locate(&exe, &profile);
        assert!(s.portable && clean_up(&exe) && s.data.exists());
        assert_eq!(read(s.data.join("settings.json")), "mine");
        assert!(profile.join("settings.json").exists());

        // Settings gone from the folder: they come from the profile again, its own queue stays
        std::fs::remove_file(s.data.join("settings.json")).unwrap();
        std::fs::write(s.data.join(QUEUE), "waiting").unwrap();
        locate(&exe, &profile);
        assert_eq!((read(s.data.join("settings.json")), read(s.data.join(QUEUE))), ("mine".into(), "waiting".into()));
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn keeps_a_file_of_the_user_and_refuses_a_folder_it_cannot_write() {
        let (exe, profile) = setup("keep");
        switch(true, &exe, &profile).unwrap();
        std::fs::write(exe.join(FOLDER).join("notes.txt"), "").unwrap();
        switch(false, &exe, &profile).unwrap();
        assert!(clean_up(&exe) && exe.join(FOLDER).join("notes.txt").exists());
        assert!(!locate(&exe, &profile).portable);

        // A file where the folder should be
        std::fs::remove_dir_all(exe.join(FOLDER)).unwrap();
        std::fs::write(exe.join(FOLDER), "").unwrap();
        assert!(switch(true, &exe, &profile).is_err());
        assert_eq!(read(profile.join("settings.json")), "mine");
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn recognizes_network_paths() {
        assert!(on_network(Path::new(r"\\nas\share\app")));
        assert!(!on_network(&std::env::temp_dir()));
    }
}
