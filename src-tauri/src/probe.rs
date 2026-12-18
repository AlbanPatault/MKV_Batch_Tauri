//! Locating mkvmerge and reading files with `mkvmerge -J`.

use crate::model::{Attachment, Kind, MediaFile, Track};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const EXE: &str = if cfg!(windows) { "mkvmerge.exe" } else { "mkvmerge" };

/// A Command that does not flash a console window on Windows.
pub fn command(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Finds mkvmerge: the configured path, next to the app (portable bundle), the usual install folders, then PATH.
pub fn locate(configured: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if !configured.is_empty() {
        candidates.push(PathBuf::from(configured));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(EXE));
            candidates.push(dir.join("mkvtoolnix").join(EXE));
        }
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(dir) = std::env::var(var) {
            candidates.push(Path::new(&dir).join("MKVToolNix").join(EXE));
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|d| d.join(EXE)));
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub fn version(exe: &Path) -> Option<String> {
    let out = command(exe).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().next().map(|l| l.trim().to_string())
}

pub fn probe(exe: &Path, file: &Path) -> Result<MediaFile, String> {
    let out = command(exe)
        .args(["-J".as_ref(), file.as_os_str()])
        .output()
        .map_err(|e| format!("cannot run mkvmerge: {e}"))?;
    let json = String::from_utf8_lossy(&out.stdout);
    let size = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    parse(&json, &file.to_string_lossy(), size)
}

#[derive(Deserialize)]
struct Identify {
    #[serde(default)]
    container: Container,
    #[serde(default)]
    tracks: Vec<RawTrack>,
    #[serde(default)]
    chapters: Vec<serde_json::Value>,
    #[serde(default)]
    attachments: Vec<RawAttachment>,
    #[serde(default)]
    errors: Vec<String>,
}

#[derive(Deserialize, Default)]
struct Container {
    #[serde(default)]
    recognized: bool,
    #[serde(default)]
    properties: ContainerProps,
}

#[derive(Deserialize, Default)]
struct ContainerProps {
    duration: Option<u64>,
    title: Option<String>,
}

#[derive(Deserialize)]
struct RawTrack {
    id: u32,
    #[serde(rename = "type")]
    kind: String,
    codec: String,
    #[serde(default)]
    properties: RawProps,
}

#[derive(Deserialize)]
struct RawAttachment {
    id: u32,
    #[serde(default)]
    file_name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    content_type: String,
}

#[derive(Deserialize, Default)]
struct RawProps {
    codec_id: Option<String>,
    track_name: Option<String>,
    language: Option<String>,
    language_ietf: Option<String>,
    default_track: Option<bool>,
    forced_track: Option<bool>,
    pixel_dimensions: Option<String>,
    audio_channels: Option<u32>,
    audio_sampling_frequency: Option<u32>,
    tag_number_of_bytes: Option<String>,
    tag_bps: Option<String>,
}

pub fn parse(json: &str, path: &str, size: u64) -> Result<MediaFile, String> {
    let id: Identify = serde_json::from_str(json).map_err(|e| format!("unreadable mkvmerge output: {e}"))?;
    if !id.errors.is_empty() {
        return Err(id.errors.join("; "));
    }
    if !id.container.recognized {
        return Err("not a recognized media file".into());
    }
    let tracks = id
        .tracks
        .into_iter()
        .map(|t| {
            let kind = Kind::parse(&t.kind);
            let p = t.properties;
            let detail = match kind {
                Kind::Video => p.pixel_dimensions.clone().unwrap_or_default(),
                Kind::Audio => {
                    let ch = p.audio_channels.map(channels).unwrap_or_default();
                    let kbps = p.tag_bps.as_deref().and_then(|b| b.parse::<u64>().ok()).map(|b| format!("{} kb/s", b / 1000));
                    [Some(ch), kbps].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
                }
                Kind::Subtitles => String::new(),
            };
            let _ = p.audio_sampling_frequency;
            Track {
                id: t.id,
                kind,
                codec: t.codec,
                name: p.track_name.unwrap_or_default(),
                lang: normalize_lang(&p.language_ietf.or(p.language).unwrap_or_default()),
                default: p.default_track.unwrap_or(false),
                forced: p.forced_track.unwrap_or(false),
                detail,
                bytes: p.tag_number_of_bytes.and_then(|b| b.parse().ok()),
                codec_id: p.codec_id.unwrap_or_default(),
            }
        })
        .collect();
    Ok(MediaFile {
        path: path.to_string(),
        name: Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        size,
        duration_ms: id.container.properties.duration.unwrap_or(0) / 1_000_000,
        title: id.container.properties.title.unwrap_or_default(),
        tracks,
        chapters: id.chapters.iter().map(|e| e.get("num_entries").and_then(|n| n.as_u64()).unwrap_or(0) as u32).sum(),
        attachments: id.attachments.len() as u32,
        attachment_list: id
            .attachments
            .into_iter()
            .map(|a| Attachment { id: a.id, name: a.file_name, size: a.size, mime: a.content_type })
            .collect(),
    })
}

/// Same code for the same language whatever wrote the file: older muxers store ISO 639-2 ("fre", "eng").
pub fn normalize_lang(code: &str) -> String {
    let code = code.trim();
    let short = match code.to_ascii_lowercase().as_str() {
        "" => "und",
        "fre" | "fra" => "fr",
        "eng" => "en",
        "ger" | "deu" => "de",
        "spa" => "es",
        "ita" => "it",
        "jpn" => "ja",
        "por" => "pt",
        "rus" => "ru",
        "chi" | "zho" => "zh",
        "kor" => "ko",
        "dut" | "nld" => "nl",
        "ara" => "ar",
        "pol" => "pl",
        "swe" => "sv",
        "nor" => "no",
        "dan" => "da",
        "fin" => "fi",
        "tur" => "tr",
        "hin" => "hi",
        _ => return code.to_string(),
    };
    short.to_string()
}

fn channels(n: u32) -> String {
    match n {
        1 => "mono".into(),
        2 => "stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} ch"),
    }
}

/// MKV files of a folder (not recursive), in natural order (E2 before E10).
pub fn list_mkvs(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mkv")))
                // Left by an interrupted run that replaced originals: never an episode
                .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(crate::plan::TEMP_PREFIX)))
                .collect()
        })
        .unwrap_or_default();
    files.sort_by(|a, b| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    files
}

/// Folders never searched for episodes: what this app writes, and system folders.
fn skipped_folder(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "output" || n == "extract" || n.starts_with('.') || n.starts_with('$') || n == "system volume information" || n.ends_with(" - attachments")
}

/// MKV files of a folder and, with `deep`, of its subfolders (a whole series: Season 1, Season 2…), 4 levels at most.
/// Natural order of the full path, so seasons come in order.
pub fn list_mkvs_in(folder: &Path, deep: bool) -> Vec<PathBuf> {
    if !deep {
        return list_mkvs(folder);
    }
    let mut dirs = vec![(folder.to_path_buf(), 0)];
    let mut files = Vec::new();
    while let Some((dir, depth)) = dirs.pop() {
        files.extend(list_mkvs(&dir));
        if depth == 4 {
            continue;
        }
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && !skipped_folder(&e.file_name().to_string_lossy()) {
                dirs.push((p, depth + 1));
            }
        }
    }
    files.sort_by(|a, b| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    files
}

/// Compares strings with digit runs taken as numbers, case ignored.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then(ta.cmp(tb));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mkvmerge_identification() {
        let json = include_str!("../tests/data/probe.json");
        let f = parse(json, "D:/Show/Show.S01E01.720p.mkv", 1000).unwrap();
        assert_eq!(f.name, "Show.S01E01.720p.mkv");
        assert_eq!(f.duration_ms, 6037);
        assert_eq!(f.title, "Show.S01E01.GROUP");
        assert_eq!(f.tracks.len(), 5);
        let a = &f.tracks[1];
        assert_eq!((a.kind, a.lang.as_str(), a.name.as_str(), a.default), (Kind::Audio, "fr", "VFF AAC", true));
        assert_eq!(a.detail, "mono · 69 kb/s");
        assert_eq!(f.tracks[0].detail, "320x180");
        assert_eq!(f.tracks[4].kind, Kind::Subtitles);
        assert_eq!(f.tracks[4].bytes, Some(5));
    }

    #[test]
    fn rejects_errors() {
        let json = r#"{"container":{"recognized":false},"errors":["The file could not be opened"],"tracks":[]}"#;
        assert!(parse(json, "x.mkv", 0).unwrap_err().contains("could not be opened"));
    }

    #[test]
    fn normalizes_languages() {
        assert_eq!(normalize_lang("fre"), "fr");
        assert_eq!(normalize_lang("eng"), "en");
        assert_eq!(normalize_lang("fr-CA"), "fr-CA");
        assert_eq!(normalize_lang(""), "und");
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["Ep10.mkv", "ep2.mkv", "Ep1.mkv", "Ep02.mkv"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["Ep1.mkv", "ep2.mkv", "Ep02.mkv", "Ep10.mkv"]);
    }

    #[test]
    fn lists_mkvs_without_temporary_files() {
        let dir = std::env::temp_dir().join(format!("mkvbatch-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["Ep10.mkv", "Ep2.MKV", "~mkvbatch-Ep3.tmp.mkv", "notes.txt"] {
            std::fs::write(dir.join(n), "").unwrap();
        }
        let names: Vec<String> = list_mkvs(&dir).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Ep2.MKV", "Ep10.mkv"]);

        // A whole series: seasons in order, what the app writes left out
        for d in ["Season 10", "Season 2", "Season 2/output", "Season 2/extract"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for n in ["Season 10/E01.mkv", "Season 2/E01.mkv", "Season 2/output/E01.mkv", "Season 2/extract/x.mkv"] {
            std::fs::write(dir.join(n), "").unwrap();
        }
        let rel: Vec<String> = list_mkvs_in(&dir, true).iter().map(|p| p.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/")).collect();
        assert_eq!(rel, ["Ep2.MKV", "Ep10.mkv", "Season 2/E01.mkv", "Season 10/E01.mkv"]);
        assert_eq!(list_mkvs_in(&dir, false).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

}
