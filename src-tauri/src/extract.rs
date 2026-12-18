//! Extraction with mkvextract: tracks, chapters and attachments of each file, written next to it in an "extract"
//! subfolder (or the chosen output folder). Tracks are named "<file>.<language>.<ext>", so External tracks can pair
//! them with the videos again.

use crate::model::{BatchOptions, Kind, MediaFile, TrackChoice};
use crate::plan::{self, CheckRow, Job, Plan};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What to take out of one file; track ids are that file's own.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExtractItem {
    pub path: String,
    pub tracks: Vec<u32>,
    pub chapters: bool,
    pub attachments: Vec<u32>,
}

/// mkvextract next to mkvmerge (they come together with MKVToolNix).
pub fn mkvextract(mkvmerge: &Path) -> PathBuf {
    mkvmerge.with_file_name(if cfg!(windows) { "mkvextract.exe" } else { "mkvextract" })
}

/// File extension mkvextract writes for a codec.
pub fn extension(codec_id: &str) -> &'static str {
    let id = codec_id.to_ascii_uppercase();
    let table: &[(&str, &str)] = &[
        ("V_MPEG4/ISO/AVC", "h264"), ("V_MPEGH/ISO/HEVC", "h265"), ("V_MPEGI/ISO/VVC", "h266"), ("V_AV1", "ivf"), ("V_VP8", "ivf"),
        ("V_VP9", "ivf"), ("V_MPEG1", "mpg"), ("V_MPEG2", "mpg"), ("V_MS/VFW/FOURCC", "avi"), ("V_THEORA", "ogv"), ("V_REAL", "rm"),
        ("A_AAC", "aac"), ("A_AC3", "ac3"), ("A_EAC3", "eac3"), ("A_DTS", "dts"), ("A_TRUEHD", "thd"), ("A_MLP", "mlp"),
        ("A_FLAC", "flac"), ("A_OPUS", "opus"), ("A_VORBIS", "ogg"), ("A_MPEG/L3", "mp3"), ("A_MPEG/L2", "mp2"), ("A_PCM", "wav"),
        ("A_TTA1", "tta"), ("A_WAVPACK4", "wv"), ("A_ALAC", "caf"), ("A_REAL", "ra"),
        ("S_TEXT/UTF8", "srt"), ("S_TEXT/ASCII", "srt"), ("S_TEXT/ASS", "ass"), ("S_ASS", "ass"), ("S_TEXT/SSA", "ssa"), ("S_SSA", "ssa"),
        ("S_HDMV/PGS", "sup"), ("S_VOBSUB", "sub"), ("S_TEXT/WEBVTT", "vtt"), ("S_TEXT/USF", "usf"), ("S_KATE", "ogg"),
        ("S_HDMV/TEXTST", "textst"),
    ];
    table.iter().find(|(prefix, _)| id.starts_with(prefix)).map(|(_, ext)| *ext).unwrap_or("bin")
}

fn out_dir(input: &Path, opts: &BatchOptions) -> PathBuf {
    if opts.output_dir.is_empty() {
        input.parent().unwrap_or(Path::new(".")).join("extract")
    } else {
        PathBuf::from(&opts.output_dir)
    }
}

/// Characters Windows refuses in file names.
fn safe(name: &str) -> String {
    name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect()
}

/// Batch: the choices are made on one file and found in the others as in Batch (`keep` = extract).
pub fn build(files: &[MediaFile], choices: &[TrackChoice], chapters: bool, attachments: bool, opts: &BatchOptions, free_space: impl Fn(&Path) -> Option<u64>) -> Plan {
    let (audio_by, subs_by) = (plan::strategy(choices, Kind::Audio), plan::strategy(choices, Kind::Subtitles));
    let wanted: Vec<&TrackChoice> = choices.iter().filter(|c| c.keep).collect();
    let mut items = Vec::new();
    let mut missing: HashMap<String, Vec<String>> = HashMap::new();
    for file in files {
        let mut ids = Vec::new();
        for c in &wanted {
            match plan::find(file, c, if c.kind == Kind::Audio { audio_by } else { subs_by }) {
                Some(t) => ids.push(t.id),
                None => missing.entry(file.path.clone()).or_default().push(plan::column_label(c)),
            }
        }
        let attachment_ids = if attachments { file.attachment_list.iter().map(|a| a.id).collect() } else { Vec::new() };
        items.push((file.clone(), ExtractItem { path: file.path.clone(), tracks: ids, chapters, attachments: attachment_ids }));
    }
    let mut p = build_each(&items, opts, free_space);
    for row in p.rows.iter_mut() {
        if let Some(m) = files.iter().find(|f| f.name == row.name).and_then(|f| missing.get(&f.path)) {
            row.problem = Some(format!("missing: {}", m.join(", ")));
        }
    }
    let skipped: HashSet<&String> = missing.keys().collect();
    p.jobs.retain(|j| !skipped.contains(&j.input));
    if wanted.is_empty() && !chapters && !attachments {
        p.errors.insert(0, "nothing to extract".to_string());
    }
    p
}

/// One file at a time, each with its own choices.
pub fn build_each(items: &[(MediaFile, ExtractItem)], opts: &BatchOptions, free_space: impl Fn(&Path) -> Option<u64>) -> Plan {
    let mut jobs = Vec::new();
    let mut rows = Vec::new();
    let mut errors = Vec::new();
    let mut preview_args: Option<Vec<String>> = None;
    let mut taken: HashSet<String> = HashSet::new();

    for (file, item) in items {
        let input = Path::new(&file.path);
        let dir = out_dir(input, opts);
        let stem = input.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut args: Vec<String> = vec![file.path.clone()];
        let mut outputs: Vec<String> = Vec::new();
        let mut problem = None;
        let mut bytes = 0u64;

        let tracks: Vec<_> = item.tracks.iter().filter_map(|id| file.tracks.iter().find(|t| t.id == *id)).collect();
        if tracks.len() != item.tracks.len() {
            problem = Some("a track is no longer in the file".to_string());
        }
        if !tracks.is_empty() {
            args.push("tracks".into());
            for t in &tracks {
                let ext = extension(&t.codec_id);
                let lang = if t.lang.is_empty() || t.lang == "und" { String::new() } else { format!(".{}", t.lang) };
                let forced = if t.forced && t.kind == Kind::Subtitles { ".forced" } else { "" };
                let mut path = dir.join(format!("{stem}{lang}{forced}.{ext}"));
                // Two tracks of the same language and codec: the second one gets its number
                if !taken.insert(path.to_string_lossy().to_lowercase()) {
                    path = dir.join(format!("{stem}{lang}{forced}.{}.{ext}", t.id));
                    taken.insert(path.to_string_lossy().to_lowercase());
                }
                let p = path.to_string_lossy().into_owned();
                args.push(format!("{}:{p}", t.id));
                outputs.push(p);
                bytes += t.bytes.unwrap_or(file.size / file.tracks.len().max(1) as u64);
            }
        }
        if item.chapters && file.chapters > 0 {
            let p = dir.join(format!("{stem}.chapters.xml")).to_string_lossy().into_owned();
            args.extend(["chapters".into(), p.clone()]);
            outputs.push(p);
        }
        let attachments: Vec<_> = item.attachments.iter().filter_map(|id| file.attachment_list.iter().find(|a| a.id == *id)).collect();
        if !attachments.is_empty() {
            args.push("attachments".into());
            let folder = dir.join(format!("{stem} - attachments"));
            for a in &attachments {
                let p = folder.join(safe(&a.name)).to_string_lossy().into_owned();
                args.push(format!("{}:{p}", a.id));
                outputs.push(p);
                bytes += a.size;
            }
        }

        if outputs.is_empty() && problem.is_none() {
            problem = Some("nothing to extract".to_string());
        }
        if problem.is_none() && outputs.iter().any(|o| Path::new(o).exists()) {
            problem = Some("already in the output folder, not overwritten".to_string());
        }
        rows.push(CheckRow { name: file.name.clone(), found: Vec::new(), output_name: dir.to_string_lossy().into_owned(), problem: problem.clone() });
        if outputs.is_empty() {
            continue;
        }
        if problem.is_some() {
            preview_args.get_or_insert(args);
            continue;
        }
        jobs.push(Job {
            input: file.path.clone(),
            output: dir.to_string_lossy().into_owned(),
            work_output: outputs[0].clone(),
            args,
            expected_tracks: 0,
            duration_ms: file.duration_ms,
            input_size: file.size,
            estimated_bytes: bytes,
            extract: outputs,
            edit: false,
        });
    }
    if items.is_empty() {
        errors.push("nothing to extract".to_string());
    }
    let disk = plan::disk_needs(&jobs, opts, free_space);
    Plan { jobs, columns: Vec::new(), rows, disk, errors, preview_args }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Attachment, Track};

    fn track(id: u32, kind: Kind, lang: &str, codec_id: &str) -> Track {
        Track { id, kind, codec: "c".into(), name: String::new(), lang: lang.into(), default: false, forced: false, detail: String::new(), bytes: Some(10), codec_id: codec_id.into() }
    }

    fn file(path: &str, tracks: Vec<Track>) -> MediaFile {
        MediaFile {
            name: Path::new(path).file_name().unwrap().to_string_lossy().into(), path: path.into(), size: 100, duration_ms: 1000, title: String::new(),
            tracks, chapters: 3, attachments: 1,
            attachment_list: vec![Attachment { id: 1, name: "Font: A.ttf".into(), size: 5, mime: "font/ttf".into() }],
        }
    }

    #[test]
    fn names_files_by_language_and_finds_tracks_as_in_batch() {
        let first = vec![track(0, Kind::Video, "und", "V_AV1"), track(1, Kind::Audio, "fr", "A_OPUS"), track(2, Kind::Audio, "ja", "A_OPUS"), track(3, Kind::Subtitles, "fr", "S_TEXT/ASS")];
        let second = vec![track(0, Kind::Video, "und", "V_AV1"), track(1, Kind::Audio, "ja", "A_OPUS"), track(2, Kind::Subtitles, "fr", "S_TEXT/ASS")];
        let choice = |t: &Track, keep| TrackChoice { id: t.id, kind: t.kind, keep, orig_name: t.name.clone(), orig_lang: t.lang.clone(), name: t.name.clone(), lang: t.lang.clone(), default: false, forced: false };
        // Japanese audio and the subtitles
        let choices: Vec<TrackChoice> = first.iter().map(|t| choice(t, t.lang == "ja" || t.kind == Kind::Subtitles)).collect();
        let files = vec![file("D:/S/E01.mkv", first), file("D:/S/E02.mkv", second)];
        let p = build(&files, &choices, true, true, &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert_eq!(p.jobs.len(), 2);
        let dir = Path::new("D:/S").join("extract");
        let at = |n: &str| dir.join(n).to_string_lossy().into_owned();
        assert_eq!(p.jobs[1].args, vec![
            "D:/S/E02.mkv".to_string(), "tracks".into(), format!("1:{}", at("E02.ja.opus")), format!("2:{}", at("E02.fr.ass")),
            "chapters".into(), at("E02.chapters.xml"),
            "attachments".into(), format!("1:{}", dir.join("E02 - attachments").join("Font_ A.ttf").to_string_lossy()),
        ]);
        assert_eq!(p.jobs[1].extract.len(), 4);
    }

    #[test]
    fn a_missing_track_skips_the_file_and_same_language_tracks_get_their_number() {
        let first = vec![track(0, Kind::Video, "und", "V_AV1"), track(1, Kind::Audio, "fr", "A_AC3"), track(2, Kind::Audio, "fr", "A_AC3")];
        let item = ExtractItem { path: "D:/S/E01.mkv".into(), tracks: vec![1, 2], chapters: false, attachments: vec![] };
        let p = build_each(&[(file("D:/S/E01.mkv", first), item)], &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(p.jobs[0].args[3].ends_with("E01.fr.2.ac3"), "{:?}", p.jobs[0].args);

        let choices = vec![TrackChoice { id: 1, kind: Kind::Audio, keep: true, orig_name: String::new(), orig_lang: "de".into(), name: String::new(), lang: "de".into(), default: false, forced: false }];
        let p = build(&[file("D:/S/E01.mkv", vec![track(1, Kind::Audio, "fr", "A_AC3")])], &choices, false, false, &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(p.jobs.is_empty());
        assert_eq!(p.rows[0].problem.as_deref(), Some("missing: de"));
    }

    #[test]
    fn knows_extensions() {
        assert_eq!(extension("V_MPEGH/ISO/HEVC"), "h265");
        assert_eq!(extension("A_AAC/MPEG4/LC"), "aac");
        assert_eq!(extension("S_HDMV/PGS"), "sup");
        assert_eq!(extension("X_UNKNOWN"), "bin");
    }
}
