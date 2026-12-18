//! External tracks: subtitle and audio files next to the videos, paired with them by name.
//!
//! "Ep01.fr.srt" goes with "Ep01.mkv" (same start); otherwise the episode number decides
//! ("Show.S02E01.fr.srt" with "Show.S02E01.2160p.mkv"). Files are grouped by what follows the
//! name ("fr.srt", "en.forced.srt", "ac3"): each group becomes one track added to every video.

use crate::model::Kind;
use crate::probe::{list_mkvs, natural_cmp, normalize_lang};
use crate::rename::episode_number;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "sup", "vtt", "idx"];
const AUDIO: &[&str] = &["ac3", "eac3", "ec3", "dts", "thd", "truehd", "aac", "m4a", "flac", "mka", "mp3", "opus", "ogg", "wav"];

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    /// What follows the name, lowercase: "fr.srt", "en.forced.srt", "ac3"
    pub key: String,
    pub kind: Kind,
    /// Guessed from the file name ("und" when nothing says it)
    pub lang: String,
    pub forced: bool,
    /// Suggested track name, e.g. "FR Forced : SRT"
    pub name: String,
    /// Number of videos that have a file of this group
    pub count: usize,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VideoFiles {
    pub path: String,
    pub name: String,
    /// (group key, file path)
    pub files: Vec<(String, String)>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pairing {
    pub folder: String,
    pub videos: Vec<VideoFiles>,
    pub groups: Vec<Group>,
    /// Track files that match no video
    pub orphans: Vec<String>,
}

/// How the user set up one group.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExternalChoice {
    pub key: String,
    pub kind: Kind,
    pub keep: bool,
    pub name: String,
    pub lang: String,
    pub default: bool,
    pub forced: bool,
}

pub fn kind_of(ext: &str) -> Option<Kind> {
    let ext = ext.to_ascii_lowercase();
    if SUBTITLES.contains(&ext.as_str()) {
        Some(Kind::Subtitles)
    } else if AUDIO.contains(&ext.as_str()) {
        Some(Kind::Audio)
    } else {
        None
    }
}

fn is_lang_token(t: &str) -> bool {
    let n = normalize_lang(t);
    let base = n.split('-').next().unwrap_or("");
    t.len() <= 3 && base.len() == 2 && base.chars().all(|c| c.is_ascii_alphabetic())
        || (t.len() == 5 || t.len() == 6) && t.contains('-') && t.split('-').next().is_some_and(|b| b.len() == 2)
}

fn is_flag_token(t: &str) -> bool {
    matches!(t.to_ascii_lowercase().as_str(), "forced" | "sdh" | "cc" | "hi" | "default" | "full")
}

/// Group key of a file name: the trailing language and flag tokens plus the extension.
/// With a video stem the key is everything after it.
pub fn group_key(file_name: &str, video_stem: Option<&str>) -> String {
    if let Some(stem) = video_stem {
        if file_name.len() > stem.len() + 1 && file_name[..stem.len()].eq_ignore_ascii_case(stem) {
            return file_name[stem.len() + 1..].to_lowercase();
        }
    }
    let parts: Vec<&str> = file_name.split('.').collect();
    let mut start = parts.len() - 1;
    while start > 1 && (is_lang_token(parts[start - 1]) || is_flag_token(parts[start - 1])) {
        start -= 1;
    }
    parts[start..].join(".").to_lowercase()
}

/// Language, forced flag and suggested name read from a group key.
fn describe(key: &str, kind: Kind) -> (String, bool, String) {
    let tokens: Vec<&str> = key.split('.').collect();
    let ext = tokens.last().copied().unwrap_or("").to_ascii_uppercase();
    let mut lang = "und".to_string();
    let mut forced = false;
    let mut sdh = false;
    for t in &tokens[..tokens.len().saturating_sub(1)] {
        match t.to_ascii_lowercase().as_str() {
            "forced" => forced = true,
            "sdh" | "cc" | "hi" => sdh = true,
            t if is_lang_token(t) => lang = normalize_lang(t),
            _ => {}
        }
    }
    let label = if lang == "und" { String::new() } else { short_label(&lang) };
    let mut name = label;
    if forced {
        name.push_str(" Forced");
    } else if sdh {
        name.push_str(" SDH");
    } else if kind == Kind::Subtitles && !name.is_empty() {
        name.push_str(" Full");
    }
    let name = format!("{} : {ext}", name.trim()).trim_start_matches(" : ").trim().to_string();
    (lang, forced, if name.starts_with(':') { ext } else { name })
}

/// "fr" → "FR", "en" → "ENG" (the usual names in release groups)
fn short_label(lang: &str) -> String {
    match lang {
        "en" | "en-US" | "en-GB" => "ENG".into(),
        "fr-CA" => "VFQ".into(),
        other => other.to_ascii_uppercase(),
    }
}

/// `scan` of a folder, or of each of its folders that holds videos (a whole series), put together.
pub fn scan_in(folder: &Path, deep: bool) -> Pairing {
    if !deep {
        return scan(folder);
    }
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    for v in crate::probe::list_mkvs_in(folder, true) {
        let d = v.parent().unwrap_or(folder).to_path_buf();
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    let mut all = Pairing { folder: folder.to_string_lossy().into_owned(), videos: Vec::new(), groups: Vec::new(), orphans: Vec::new() };
    for d in dirs {
        let p = scan(&d);
        let prefix = d.strip_prefix(folder).map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
        all.videos.extend(p.videos);
        all.orphans.extend(p.orphans.into_iter().map(|o| if prefix.is_empty() { o } else { format!("{prefix}{}{o}", std::path::MAIN_SEPARATOR) }));
        for g in p.groups {
            match all.groups.iter_mut().find(|x| x.key == g.key) {
                Some(x) => x.count += g.count,
                None => all.groups.push(g),
            }
        }
    }
    all.groups.sort_by(|a, b| (a.kind != Kind::Audio).cmp(&(b.kind != Kind::Audio)).then(b.count.cmp(&a.count)).then(a.key.cmp(&b.key)));
    all
}

pub fn scan(folder: &Path) -> Pairing {
    let videos: Vec<_> = list_mkvs(folder);
    let stems: Vec<String> = videos.iter().map(|v| v.file_stem().unwrap_or_default().to_string_lossy().into_owned()).collect();
    let mut tracks: Vec<String> = std::fs::read_dir(folder)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|e| kind_of(&e.to_string_lossy()).is_some()))
                .map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    tracks.sort_by(|a, b| natural_cmp(a, b));

    let mut pairs: Vec<Vec<(String, String)>> = vec![Vec::new(); videos.len()];
    let mut orphans = Vec::new();
    for name in tracks {
        // Same start as a video name (the longest one wins: "Ep1" must not take "Ep10.srt")
        let by_prefix = stems
            .iter()
            .enumerate()
            .filter(|(_, s)| name.len() > s.len() + 1 && name[..s.len()].eq_ignore_ascii_case(s) && name.as_bytes()[s.len()] == b'.')
            .max_by_key(|(_, s)| s.len())
            .map(|(i, _)| i);
        let index = by_prefix.or_else(|| {
            let ep = episode_number(&name)?;
            let found: Vec<usize> = stems.iter().enumerate().filter(|(_, s)| episode_number(s) == Some(ep)).map(|(i, _)| i).collect();
            (found.len() == 1).then(|| found[0])
        });
        match index {
            Some(i) => {
                let key = group_key(&name, by_prefix.map(|i| stems[i].as_str()));
                // One file per group and video: the first one in name order
                if !pairs[i].iter().any(|(k, _)| *k == key) {
                    pairs[i].push((key, folder.join(&name).to_string_lossy().into_owned()));
                }
            }
            None => orphans.push(name),
        }
    }

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for files in &pairs {
        for (k, _) in files {
            *counts.entry(k.clone()).or_default() += 1;
        }
    }
    let mut groups: Vec<Group> = counts
        .into_iter()
        .map(|(key, count)| {
            let ext = key.rsplit('.').next().unwrap_or("");
            let kind = kind_of(ext).unwrap_or(Kind::Subtitles);
            let (lang, forced, name) = describe(&key, kind);
            Group { key, kind, lang, forced, name, count }
        })
        .collect();
    // Audio first, then subtitles; most common first
    groups.sort_by(|a, b| (a.kind != Kind::Audio).cmp(&(b.kind != Kind::Audio)).then(b.count.cmp(&a.count)).then(a.key.cmp(&b.key)));

    Pairing {
        folder: folder.to_string_lossy().into_owned(),
        videos: videos
            .iter()
            .zip(pairs)
            .map(|(v, files)| VideoFiles {
                path: v.to_string_lossy().into_owned(),
                name: v.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                files,
            })
            .collect(),
        groups,
        orphans,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_descriptions() {
        assert_eq!(group_key("Ep01.fr.srt", Some("Ep01")), "fr.srt");
        assert_eq!(group_key("Show.S02E01.en.forced.srt", None), "en.forced.srt");
        assert_eq!(group_key("Show.S02E01.ac3", None), "ac3");
        assert_eq!(group_key("Show.S02E01.pt-BR.srt", None), "pt-br.srt");
        assert_eq!(describe("fr.srt", Kind::Subtitles), ("fr".into(), false, "FR Full : SRT".into()));
        assert_eq!(describe("en.forced.srt", Kind::Subtitles), ("en".into(), true, "ENG Forced : SRT".into()));
        assert_eq!(describe("fre.ac3", Kind::Audio), ("fr".into(), false, "FR : AC3".into()));
        assert_eq!(describe("srt", Kind::Subtitles), ("und".into(), false, "SRT".into()));
    }

    #[test]
    fn pairs_files_with_videos() {
        let dir = std::env::temp_dir().join(format!("mkvbatch-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in [
            "Ep1.mkv", "Ep10.mkv", "Ep1.fr.srt", "Ep10.fr.srt", "Ep10.en.srt", "Ep1.ac3",
            "Show.S02E03.2160p.mkv", "Show.S02E03.fr.srt", "Ep99.fr.srt", "notes.txt",
        ] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let p = scan(&dir);
        let names: Vec<&str> = p.videos.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["Ep1.mkv", "Ep10.mkv", "Show.S02E03.2160p.mkv"]);
        let keys = |i: usize| p.videos[i].files.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>();
        assert_eq!(keys(0), ["ac3", "fr.srt"]);
        assert_eq!(keys(1), ["en.srt", "fr.srt"]);
        assert_eq!(keys(2), ["fr.srt"]);
        assert_eq!(p.orphans, ["Ep99.fr.srt"]);
        let g: Vec<(&str, usize)> = p.groups.iter().map(|g| (g.key.as_str(), g.count)).collect();
        assert_eq!(g, [("ac3", 1), ("fr.srt", 3), ("en.srt", 1)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
