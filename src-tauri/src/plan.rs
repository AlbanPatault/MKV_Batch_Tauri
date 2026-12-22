//! Turns the user's choices on a reference file into one mkvmerge job per file, plus the pre-flight check.

use crate::external::ExternalChoice;
use crate::model::{BatchOptions, Kind, MediaFile, Track, TrackChoice};
use crate::rename;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Start of the temporary file written next to an original that is being replaced
pub const TEMP_PREFIX: &str = "~mkvbatch-";

/// How a track chosen on the reference file is found again in the other files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchBy {
    Id,
    Name,
    Language,
}

/// Language when every track of that kind has its own language, else name when names are unique, else position (id).
pub fn strategy(choices: &[TrackChoice], kind: Kind) -> MatchBy {
    let of_kind: Vec<&TrackChoice> = choices.iter().filter(|c| c.kind == kind).collect();
    let unique = |values: Vec<&str>| {
        let mut sorted = values.clone();
        sorted.sort();
        sorted.dedup();
        sorted.len() == values.len()
    };
    if of_kind.is_empty() {
        return MatchBy::Id;
    }
    let langs: Vec<&str> = of_kind.iter().map(|c| c.orig_lang.as_str()).collect();
    if langs.iter().all(|l| !l.is_empty() && *l != "und") && unique(langs) {
        return MatchBy::Language;
    }
    let names: Vec<&str> = of_kind.iter().map(|c| c.orig_name.as_str()).collect();
    if of_kind.len() >= 2 && names.iter().all(|n| !n.is_empty()) && unique(names) {
        return MatchBy::Name;
    }
    MatchBy::Id
}

pub fn find<'a>(file: &'a MediaFile, choice: &TrackChoice, by: MatchBy) -> Option<&'a Track> {
    if choice.kind == Kind::Video {
        return file.tracks.iter().find(|t| t.kind == Kind::Video);
    }
    file.tracks.iter().filter(|t| t.kind == choice.kind).find(|t| match by {
        MatchBy::Language => t.lang == choice.orig_lang,
        MatchBy::Name => t.name == choice.orig_name,
        MatchBy::Id => t.id == choice.id,
    })
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub input: String,
    /// Where the file ends up
    pub output: String,
    /// Where mkvmerge writes; a temporary file next to the original when originals are replaced
    pub work_output: String,
    pub args: Vec<String>,
    pub expected_tracks: usize,
    pub duration_ms: u64,
    pub input_size: u64,
    pub estimated_bytes: u64,
    /// Extraction: the files mkvextract writes (`args` are then mkvextract's); empty for a merge
    pub extract: Vec<String>,
    /// Only names, languages or flags change and originals are replaced: mkvpropedit edits the file in place
    /// (`args` are then mkvpropedit's, `work_output` is the input itself and must never be removed)
    pub edit: bool,
}

/// What starting the tools and reading the result cost, as the bytes copied meanwhile. An edit in place is only that.
const FIXED_WORK: u64 = 100_000_000;

impl Job {
    /// How long the job takes compared with the others: the bytes read and written.
    /// mkvmerge and "mkvextract tracks" read the whole file, whatever is kept; chapters and attachments are found directly.
    pub fn work(&self) -> u64 {
        let reads_all = !self.edit && (self.extract.is_empty() || self.args.get(1).is_some_and(|a| a == "tracks"));
        FIXED_WORK + self.estimated_bytes + if reads_all { self.input_size } else { 0 }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CheckRow {
    pub name: String,
    /// One per kept track, in the same order as `Plan::columns`
    pub found: Vec<bool>,
    pub output_name: String,
    /// Why this file will be skipped or needs attention
    pub problem: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DiskNeed {
    pub folder: String,
    pub needed: u64,
    pub free: u64,
    pub ok: bool,
    /// False when the free space could not be read
    pub known: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub jobs: Vec<Job>,
    pub columns: Vec<String>,
    pub rows: Vec<CheckRow>,
    pub disk: Vec<DiskNeed>,
    /// Problems that block the whole batch (bad pattern, duplicate names, nothing kept…)
    pub errors: Vec<String>,
    /// Arguments for the command preview when no file is ready (for example all already in the output folder)
    #[serde(skip)]
    pub preview_args: Option<Vec<String>>,
}

pub fn build(files: &[MediaFile], choices: &[TrackChoice], opts: &BatchOptions, free_space: impl Fn(&Path) -> Option<u64>) -> Plan {
    let audio_by = strategy(choices, Kind::Audio);
    let subs_by = strategy(choices, Kind::Subtitles);
    let items: Vec<(&MediaFile, &[TrackChoice])> = files.iter().map(|f| (f, choices)).collect();
    let mut plan = build_items(&items, audio_by, subs_by, opts, free_space);
    plan.columns = choices.iter().filter(|c| c.keep).map(column_label).collect();
    if !choices.iter().any(|c| c.keep) {
        plan.errors.insert(0, "no track is kept".to_string());
    }
    plan
}

/// Folder mode: every file comes with its own choices, made on that very file, so tracks are taken by id.
pub fn build_each(items: &[(MediaFile, Vec<TrackChoice>)], opts: &BatchOptions, free_space: impl Fn(&Path) -> Option<u64>) -> Plan {
    let items: Vec<(&MediaFile, &[TrackChoice])> = items.iter().map(|(f, c)| (f, c.as_slice())).collect();
    build_items(&items, MatchBy::Id, MatchBy::Id, opts, free_space)
}

fn build_items(items: &[(&MediaFile, &[TrackChoice])], audio_by: MatchBy, subs_by: MatchBy, opts: &BatchOptions, free_space: impl Fn(&Path) -> Option<u64>) -> Plan {
    let by = |k: Kind| if k == Kind::Audio { audio_by } else { subs_by };
    let pattern = opts.rename_pattern.as_deref().filter(|p| !p.trim().is_empty());

    let mut errors = Vec::new();
    if let Some(p) = pattern {
        if let Err(e) = rename::validate_pattern(p) {
            errors.push(format!("Rename: {e}"));
        }
    }

    let mut jobs = Vec::new();
    let mut rows = Vec::new();
    let mut outputs: HashMap<String, String> = HashMap::new();
    let mut preview_args: Option<Vec<String>> = None;

    for (file, choices) in items {
        let kept: Vec<&TrackChoice> = choices.iter().filter(|c| c.keep).collect();
        let input = Path::new(&file.path);
        let matches: Vec<Option<&Track>> = kept.iter().map(|c| find(file, c, by(c.kind))).collect();
        let found: Vec<bool> = matches.iter().map(Option::is_some).collect();

        let (out_name, name_problem) = output_name(file, pattern);
        let mut problem = name_problem;

        let missing: Vec<String> = kept
            .iter()
            .zip(&matches)
            .filter(|(_, m)| m.is_none())
            .map(|(c, _)| column_label(c))
            .collect();
        if !missing.is_empty() {
            problem = Some(format!("missing: {}", missing.join(", ")));
        }
        if kept.is_empty() {
            problem = Some("no track kept".to_string());
        }

        let (output, work_output) = output_paths(input, &out_name, opts);
        if problem.is_none() {
            problem = overwrite_problem(&output, opts);
        }

        let key = output.to_string_lossy().to_lowercase();
        if let Some(other) = outputs.insert(key, file.name.clone()) {
            errors.push(format!("{} and {} would both be written as {}", other, file.name, out_name));
        }

        rows.push(CheckRow { name: file.name.clone(), found, output_name: out_name.clone(), problem: problem.clone() });
        if kept.is_empty() || matches.iter().any(Option::is_none) {
            continue;
        }

        let pairs: Vec<(&TrackChoice, &Track)> = kept.iter().zip(&matches).map(|(c, m)| (*c, m.unwrap())).collect();
        let args = arguments(&work_output, input, &pairs);
        if problem.is_none() && unchanged(file, &pairs, &out_name) {
            problem = Some("nothing to change".to_string());
            rows.last_mut().unwrap().problem = problem.clone();
        }
        let edit = problem.is_none() && opts.replace_originals && in_place(file, &pairs);
        let args = if edit { edit_arguments(input, &pairs) } else { args };
        if problem.is_some() {
            preview_args.get_or_insert(args);
            continue;
        }
        let known: Option<u64> = pairs.iter().map(|(_, t)| t.bytes).sum();
        let estimated_bytes = known.map(|b| b + b / 100).unwrap_or(file.size).min(file.size.max(1));

        jobs.push(Job {
            input: file.path.clone(),
            output: output.to_string_lossy().into_owned(),
            work_output: if edit { file.path.clone() } else { work_output.to_string_lossy().into_owned() },
            args,
            expected_tracks: pairs.len(),
            duration_ms: file.duration_ms,
            input_size: file.size,
            estimated_bytes: if edit { 0 } else { estimated_bytes },
            extract: Vec::new(),
            edit,
        });
    }

    let disk = disk_needs(&jobs, opts, free_space);
    Plan { jobs, columns: Vec::new(), rows, disk, errors, preview_args }
}

/// Output file name, renamed with the pattern when there is one; the second value says why renaming failed.
fn output_name(file: &MediaFile, pattern: Option<&str>) -> (String, Option<String>) {
    match pattern {
        Some(p) => match rename::episode_number(&file.name) {
            Some(ep) => match rename::apply_with_season(p, ep, rename::season_number(&file.name)) {
                Ok(name) => (name, None),
                Err(e) => (file.name.clone(), Some(e)),
            },
            None => (file.name.clone(), Some("no episode number in the name".to_string())),
        },
        None => (file.name.clone(), None),
    }
}

/// Final path, and where mkvmerge writes (a temporary file next to the original when originals are replaced).
fn output_paths(input: &Path, out_name: &str, opts: &BatchOptions) -> (PathBuf, PathBuf) {
    let dir = input.parent().unwrap_or(Path::new("."));
    if opts.replace_originals {
        let stem = input.file_stem().unwrap_or_default().to_string_lossy();
        (dir.join(out_name), dir.join(format!("{TEMP_PREFIX}{stem}.tmp.mkv")))
    } else {
        let out_dir = if opts.output_dir.is_empty() { dir.join("output") } else { PathBuf::from(&opts.output_dir) };
        let mut out = out_dir.join(out_name);
        if same_path(&out, input) {
            let stem = out.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            out = out_dir.join(format!("{stem} (1).mkv"));
        }
        (out.clone(), out)
    }
}

/// External tracks: every video gets one file per kept group.
/// `videos` pairs each video with its (group key, file path) list. `own` says which of the videos' own tracks to keep,
/// chosen on the first video and found in the others as in Batch; empty keeps them all as they are.
pub fn build_external(
    videos: &[(MediaFile, Vec<(String, String)>)],
    choices: &[ExternalChoice],
    own: &[TrackChoice],
    order: &[String],
    opts: &BatchOptions,
    free_space: impl Fn(&Path) -> Option<u64>,
) -> Plan {
    let kept: Vec<&ExternalChoice> = choices.iter().filter(|c| c.keep).collect();
    let own_kept: Vec<&TrackChoice> = own.iter().filter(|c| c.keep).collect();
    let (audio_by, subs_by) = (strategy(own, Kind::Audio), strategy(own, Kind::Subtitles));
    let pattern = opts.rename_pattern.as_deref().filter(|p| !p.trim().is_empty());
    let mut errors = Vec::new();
    if kept.is_empty() && own_kept.len() == own.len() {
        errors.push("no external track is kept".to_string());
    }
    if !own.is_empty() && own_kept.is_empty() && kept.is_empty() {
        errors.insert(0, "no track is kept".to_string());
    }
    if let Some(p) = pattern {
        if let Err(e) = rename::validate_pattern(p) {
            errors.push(format!("Rename: {e}"));
        }
    }

    let mut jobs = Vec::new();
    let mut rows = Vec::new();
    let mut outputs: HashMap<String, String> = HashMap::new();
    let mut preview_args: Option<Vec<String>> = None;
    for (file, files) in videos {
        let input = Path::new(&file.path);
        let paths: Vec<Option<&String>> = kept.iter().map(|c| files.iter().find(|(k, _)| *k == c.key).map(|(_, p)| p)).collect();
        let found: Vec<bool> = paths.iter().map(Option::is_some).collect();
        let (out_name, mut problem) = output_name(file, pattern);
        // The video's own tracks: all of them, or those chosen on the first video
        let own_tracks: Vec<(Option<&TrackChoice>, Option<&Track>)> = if own.is_empty() {
            file.tracks.iter().map(|t| (None, Some(t))).collect()
        } else {
            own_kept.iter().map(|c| (Some(*c), find(file, c, if c.kind == Kind::Audio { audio_by } else { subs_by }))).collect()
        };
        let mut missing: Vec<String> = own_tracks.iter().filter(|(_, t)| t.is_none()).map(|(c, _)| column_label(c.unwrap())).collect();
        missing.extend(kept.iter().zip(&paths).filter(|(_, p)| p.is_none()).map(|(c, _)| c.name.clone()));
        if !missing.is_empty() {
            problem = Some(format!("missing: {}", missing.join(", ")));
        }
        let (output, work_output) = output_paths(input, &out_name, opts);
        if problem.is_none() {
            problem = overwrite_problem(&output, opts);
        }
        if let Some(other) = outputs.insert(output.to_string_lossy().to_lowercase(), file.name.clone()) {
            errors.push(format!("{} and {} would both be written as {}", other, file.name, out_name));
        }
        rows.push(CheckRow { name: file.name.clone(), found, output_name: out_name, problem: problem.clone() });
        if !missing.is_empty() || (kept.is_empty() && own.is_empty()) {
            continue;
        }
        let own_tracks: Vec<(Option<&TrackChoice>, &Track)> = own_tracks.into_iter().map(|(c, t)| (c, t.unwrap())).collect();

        let mut args: Vec<String> = vec!["--output".into(), work_output.to_string_lossy().into_owned()];
        for (c, t) in &own_tracks {
            // A new default track takes over from the video's own ones of the same type
            let new_default = kept.iter().any(|k| k.default && k.kind == t.kind);
            if let Some(c) = c {
                args.extend(["--language".into(), format!("{}:{}", t.id, c.lang), "--track-name".into(), format!("{}:{}", t.id, c.name)]);
                args.extend(["--default-track-flag".into(), format!("{}:{}", t.id, yes_no(c.default && !new_default))]);
                if t.kind == Kind::Subtitles {
                    args.extend(["--forced-display-flag".into(), format!("{}:{}", t.id, yes_no(c.forced))]);
                }
            } else if new_default {
                args.extend(["--default-track-flag".into(), format!("{}:no", t.id)]);
            }
        }
        if !own.is_empty() {
            for (kind, opt, none) in [
                (Kind::Video, "--video-tracks", "--no-video"),
                (Kind::Audio, "--audio-tracks", "--no-audio"),
                (Kind::Subtitles, "--subtitle-tracks", "--no-subtitles"),
            ] {
                let ids: Vec<String> = own_tracks.iter().filter(|(_, t)| t.kind == kind).map(|(_, t)| t.id.to_string()).collect();
                if ids.is_empty() {
                    args.push(none.into());
                } else {
                    args.extend([opt.into(), ids.join(",")]);
                }
            }
        }
        args.push(file.path.clone());
        for (c, path) in kept.iter().zip(&paths) {
            args.extend([
                "--language".into(),
                format!("0:{}", c.lang),
                "--track-name".into(),
                format!("0:{}", c.name),
                "--default-track-flag".into(),
                format!("0:{}", yes_no(c.default)),
            ]);
            if c.kind == Kind::Subtitles {
                args.extend(["--forced-display-flag".into(), format!("0:{}", yes_no(c.forced))]);
            }
            args.push(path.unwrap().clone());
        }
        // Each new track goes right after the video's own tracks of its type, unless the table says otherwise
        let mut track_order: Vec<String> = Vec::new();
        for kind in [Kind::Video, Kind::Audio, Kind::Subtitles] {
            track_order.extend(own_tracks.iter().filter(|(_, t)| t.kind == kind).map(|(_, t)| format!("0:{}", t.id)));
            track_order.extend(kept.iter().enumerate().filter(|(_, c)| c.kind == kind).map(|(i, _)| format!("{}:0", i + 1)));
        }
        if !order.is_empty() {
            let mut wanted: Vec<String> = order
                .iter()
                .filter_map(|token| match token.split_once(':') {
                    Some(("own", id)) => own_tracks.iter().find(|(c, _)| c.is_some_and(|c| c.id.to_string() == id)).map(|(_, t)| format!("0:{}", t.id)),
                    Some(("ext", key)) => kept.iter().position(|c| c.key == key).map(|i| format!("{}:0", i + 1)),
                    _ => None,
                })
                .collect();
            wanted.extend(track_order.iter().filter(|x| !wanted.contains(x)).cloned().collect::<Vec<_>>());
            track_order = wanted;
        }
        args.extend(["--track-order".into(), track_order.join(",")]);
        if problem.is_some() {
            preview_args.get_or_insert(args);
            continue;
        }

        let extra: u64 = paths.iter().flatten().map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum();
        jobs.push(Job {
            input: file.path.clone(),
            output: output.to_string_lossy().into_owned(),
            work_output: work_output.to_string_lossy().into_owned(),
            args,
            expected_tracks: own_tracks.len() + kept.len(),
            duration_ms: file.duration_ms,
            input_size: file.size,
            estimated_bytes: file.size + extra,
            extract: Vec::new(),
            edit: false,
        });
    }
    let disk = disk_needs(&jobs, opts, free_space);
    Plan { jobs, columns: kept.iter().map(|c| c.name.clone()).collect(), rows, disk, errors, preview_args }
}

/// A new file never overwrites one already in the output folder (an earlier result, or another file of the same name).
/// When originals are replaced, the runner checks renamed outputs itself.
/// Every track kept, in its place: only names, languages or flags can differ, which mkvpropedit changes in place.
fn in_place(file: &MediaFile, pairs: &[(&TrackChoice, &Track)]) -> bool {
    pairs.len() == file.tracks.len() && pairs.iter().map(|(_, t)| t.id).eq(file.tracks.iter().map(|t| t.id))
}

/// mkvpropedit arguments: "track:N" is the N-th track, mkvmerge's id + 1.
fn edit_arguments(input: &Path, pairs: &[(&TrackChoice, &Track)]) -> Vec<String> {
    let mut args = vec![input.to_string_lossy().into_owned()];
    for (c, t) in pairs {
        args.extend(["--edit".into(), format!("track:{}", t.id + 1)]);
        if !c.lang.is_empty() {
            args.extend(["--set".into(), format!("language={}", c.lang)]);
        }
        if c.name.is_empty() {
            args.extend(["--delete".into(), "name".into()]);
        } else {
            args.extend(["--set".into(), format!("name={}", c.name)]);
        }
        args.extend(["--set".into(), format!("flag-default={}", u8::from(c.default))]);
        if c.kind == Kind::Subtitles {
            args.extend(["--set".into(), format!("flag-forced={}", u8::from(c.forced))]);
        }
    }
    args
}

/// Same name, every track kept in its place with the same name, language and flags: the merge would rewrite the file as it is.
fn unchanged(file: &MediaFile, pairs: &[(&TrackChoice, &Track)], out_name: &str) -> bool {
    out_name == file.name
        && pairs.len() == file.tracks.len()
        && pairs.iter().map(|(_, t)| t.id).eq(file.tracks.iter().map(|t| t.id))
        && pairs.iter().all(|(c, t)| c.name == t.name && c.lang == t.lang && c.default == t.default && c.forced == t.forced)
}

fn overwrite_problem(output: &Path, opts: &BatchOptions) -> Option<String> {
    (!opts.replace_originals && output.exists()).then(|| "already in the output folder, not overwritten".to_string())
}

pub fn column_label(c: &TrackChoice) -> String {
    let base = if !c.name.is_empty() { c.name.clone() } else { c.lang.clone() };
    match c.kind {
        Kind::Video => "Video".into(),
        _ => base,
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

fn yes_no(v: bool) -> &'static str {
    if v { "yes" } else { "no" }
}

fn arguments(output: &Path, input: &Path, pairs: &[(&TrackChoice, &Track)]) -> Vec<String> {
    let mut args: Vec<String> = vec!["--output".into(), output.to_string_lossy().into_owned()];
    for (c, t) in pairs {
        let id = t.id;
        args.extend([
            "--language".into(),
            format!("{id}:{}", c.lang),
            "--track-name".into(),
            format!("{id}:{}", c.name),
            "--default-track-flag".into(),
            format!("{id}:{}", yes_no(c.default)),
        ]);
        if c.kind == Kind::Subtitles {
            args.extend(["--forced-display-flag".into(), format!("{id}:{}", yes_no(c.forced))]);
        }
    }
    for (kind, opt, none) in [
        (Kind::Video, "--video-tracks", "--no-video"),
        (Kind::Audio, "--audio-tracks", "--no-audio"),
        (Kind::Subtitles, "--subtitle-tracks", "--no-subtitles"),
    ] {
        let ids: Vec<String> = pairs.iter().filter(|(c, _)| c.kind == kind).map(|(_, t)| t.id.to_string()).collect();
        if ids.is_empty() {
            args.push(none.into());
        } else {
            args.extend([opt.into(), ids.join(",")]);
        }
    }
    let order: Vec<String> = pairs.iter().map(|(_, t)| format!("0:{}", t.id)).collect();
    args.extend(["--track-order".into(), order.join(",")]);
    args.push(input.to_string_lossy().into_owned());
    args
}

/// Space needed per destination folder. When originals are replaced and deleted for good, files are done one at a
/// time, so only the biggest one matters; the Recycle Bin keeps originals on the same drive, so then all of them count.
pub fn disk_needs(jobs: &[Job], opts: &BatchOptions, free_space: impl Fn(&Path) -> Option<u64>) -> Vec<DiskNeed> {
    let mut by_folder: Vec<(PathBuf, Vec<u64>)> = Vec::new();
    for job in jobs {
        let folder = Path::new(&job.work_output).parent().unwrap_or(Path::new(".")).to_path_buf();
        match by_folder.iter_mut().find(|(f, _)| f == &folder) {
            Some((_, sizes)) => sizes.push(job.estimated_bytes),
            None => by_folder.push((folder, vec![job.estimated_bytes])),
        }
    }
    let one_at_a_time = opts.replace_originals && !opts.use_recycle_bin;
    by_folder
        .into_iter()
        .map(|(folder, sizes)| {
            let needed = if one_at_a_time { sizes.into_iter().max().unwrap_or(0) } else { sizes.into_iter().sum() };
            // None when the drive does not say (some network drives): not counted as missing space
            let free = free_space(&existing_ancestor(&folder));
            DiskNeed { folder: folder.to_string_lossy().into_owned(), needed, free: free.unwrap_or(0), ok: free.is_none_or(|f| f >= needed), known: free.is_some() }
        })
        .collect()
}

/// The output folder may not exist yet: measure the closest folder that does.
pub fn existing_ancestor(path: &Path) -> PathBuf {
    let mut p = path.to_path_buf();
    while !p.exists() {
        match p.parent() {
            Some(parent) => p = parent.to_path_buf(),
            None => break,
        }
    }
    p
}

/// The command line as the user would type it, for the preview.
pub fn display_command(exe: &str, args: &[String]) -> String {
    let quote = |a: &str| {
        if a.is_empty() || a.contains([' ', '"', '\'', '&', '(', ')']) {
            format!("\"{}\"", a.replace('"', "\\\""))
        } else {
            a.to_string()
        }
    };
    std::iter::once(quote(exe)).chain(args.iter().map(|a| quote(a))).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: u32, kind: Kind, name: &str, lang: &str) -> Track {
        Track { id, kind, codec: "c".into(), name: name.into(), lang: lang.into(), default: false, forced: false, detail: String::new(), bytes: Some(100), codec_id: String::new() }
    }

    fn file(path: &str, tracks: Vec<Track>) -> MediaFile {
        MediaFile { name: Path::new(path).file_name().unwrap().to_string_lossy().into(), path: path.into(), size: 1000, duration_ms: 6000, title: String::new(), tracks, chapters: 0, attachments: 0, attachment_list: Vec::new() }
    }

    fn choice(t: &Track, keep: bool) -> TrackChoice {
        TrackChoice { id: t.id, kind: t.kind, keep, orig_name: t.name.clone(), orig_lang: t.lang.clone(), name: t.name.clone(), lang: t.lang.clone(), default: false, forced: false }
    }

    /// Its video is flagged default and the choices are not: merging it changes something
    fn reference() -> Vec<Track> {
        vec![
            Track { default: true, ..track(0, Kind::Video, "", "und") },
            track(1, Kind::Audio, "VFF", "fr"),
            track(2, Kind::Audio, "VO", "en"),
            track(3, Kind::Subtitles, "FR Forced", "fr"),
            track(4, Kind::Subtitles, "FR Full", "fr"),
        ]
    }

    #[test]
    fn picks_match_strategy() {
        let choices: Vec<TrackChoice> = reference().iter().map(|t| choice(t, true)).collect();
        assert_eq!(strategy(&choices, Kind::Audio), MatchBy::Language);
        assert_eq!(strategy(&choices, Kind::Subtitles), MatchBy::Name);
    }

    #[test]
    fn matches_tracks_in_other_files_and_keeps_order() {
        let r = reference();
        // Keep VO before VFF, and FR Full only
        let mut choices: Vec<TrackChoice> = r.iter().map(|t| choice(t, t.id != 3)).collect();
        choices.swap(1, 2);
        choices[4].name = "Français".into();
        // The second file has its tracks in another order
        let other = vec![
            track(0, Kind::Video, "", "und"),
            track(1, Kind::Audio, "VO", "en"),
            track(2, Kind::Subtitles, "FR Full", "fr"),
            track(3, Kind::Audio, "VFF", "fr"),
            track(4, Kind::Subtitles, "FR Forced", "fr"),
        ];
        let files = [file("D:/S/Show.S01E01.mkv", r.clone()), file("D:/S/Show.S01E02.mkv", other)];
        let plan = build(&files, &choices, &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        assert_eq!(plan.jobs.len(), 2);
        let a = &plan.jobs[1].args;
        let at = |opt: &str| a[a.iter().position(|x| x == opt).unwrap() + 1].clone();
        assert_eq!(at("--audio-tracks"), "1,3");
        assert_eq!(at("--subtitle-tracks"), "2");
        assert_eq!(at("--track-order"), "0:0,0:1,0:3,0:2");
        assert!(a.contains(&"2:Français".to_string()));
        assert_eq!(a.last().unwrap(), "D:/S/Show.S01E02.mkv");
        assert!(plan.jobs[1].output.replace('\\', "/").ends_with("S/output/Show.S01E02.mkv"));
        assert_eq!(plan.columns, ["Video", "VO", "VFF", "Français"]);
    }

    #[test]
    fn reports_missing_tracks_and_skips_the_file() {
        let r = reference();
        let choices: Vec<TrackChoice> = r.iter().map(|t| choice(t, true)).collect();
        let without_forced: Vec<Track> = r.iter().filter(|t| t.id != 3).cloned().collect();
        let files = [file("D:/S/E01.mkv", r.clone()), file("D:/S/E02.mkv", without_forced)];
        let plan = build(&files, &choices, &BatchOptions::default(), |_| Some(u64::MAX));
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(plan.rows[1].found, [true, true, true, false, true]);
        assert_eq!(plan.rows[1].problem.as_deref(), Some("missing: FR Forced"));
    }

    #[test]
    fn skips_a_file_the_merge_would_not_change() {
        let r = reference();
        let same: Vec<TrackChoice> = r.iter().map(|t| TrackChoice { default: t.default, ..choice(t, true) }).collect();
        let files = [file("D:/S/E01.mkv", r.clone())];
        let plan = build(&files, &same, &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(plan.jobs.is_empty());
        assert_eq!(plan.rows[0].problem.as_deref(), Some("nothing to change"));
        // Renaming the file, or moving a track, is a change
        let opts = BatchOptions { rename_pattern: Some("Show - S01EXX".into()), ..Default::default() };
        assert_eq!(build(&[file("D:/S/a.S01E01.mkv", r.clone())], &same, &opts, |_| Some(u64::MAX)).jobs.len(), 1);
        let mut moved = same.clone();
        moved.swap(3, 4);
        assert_eq!(build(&files, &moved, &BatchOptions::default(), |_| Some(u64::MAX)).jobs.len(), 1);
    }

    #[test]
    fn renames_and_detects_duplicates() {
        let r = reference();
        let choices: Vec<TrackChoice> = r.iter().map(|t| choice(t, true)).collect();
        let opts = BatchOptions { rename_pattern: Some("Show - S01EXX".into()), ..Default::default() };
        let files = [file("D:/S/a.S01E01.mkv", r.clone()), file("D:/S/b.S01E01.mkv", r.clone()), file("D:/S/notes.mkv", r.clone())];
        let plan = build(&files, &choices, &opts, |_| Some(u64::MAX));
        assert_eq!(plan.rows[0].output_name, "Show - S01E01.mkv");
        assert_eq!(plan.errors.len(), 1);
        assert!(plan.errors[0].contains("would both be written"));
        assert_eq!(plan.rows[2].problem.as_deref(), Some("no episode number in the name"));
    }

    #[test]
    fn edits_in_place_when_only_names_languages_or_flags_change() {
        let r = reference();
        let mut choices: Vec<TrackChoice> = r.iter().map(|t| choice(t, true)).collect();
        choices[1].name = String::new();
        choices[3].forced = true;
        let files = [file("D:/S/E01.mkv", r.clone())];
        let opts = BatchOptions { replace_originals: true, ..Default::default() };
        let plan = build(&files, &choices, &opts, |_| Some(u64::MAX));
        let job = &plan.jobs[0];
        assert!(job.edit && job.estimated_bytes == 0 && job.work_output == "D:/S/E01.mkv");
        let a = job.args.join(" ");
        assert!(a.starts_with("D:/S/E01.mkv --edit track:1 --set language=und --delete name --set flag-default=0"), "{a}");
        assert!(a.contains("--edit track:4 --set language=fr --set name=FR Forced --set flag-default=0 --set flag-forced=1"), "{a}");
        // Writing to an output folder, or dropping a track, needs mkvmerge
        assert!(!build(&files, &choices, &BatchOptions::default(), |_| Some(u64::MAX)).jobs[0].edit);
        choices[2].keep = false;
        assert!(!build(&files, &choices, &opts, |_| Some(u64::MAX)).jobs[0].edit);
    }

    #[test]
    fn replace_mode_writes_next_to_the_original_and_counts_space() {
        let r = reference();
        let mut choices: Vec<TrackChoice> = r.iter().map(|t| choice(t, true)).collect();
        choices[2].keep = false;
        let files = [file("D:/S/E01.mkv", r.clone()), file("D:/S/E02.mkv", r.clone())];
        let mut opts = BatchOptions { replace_originals: true, use_recycle_bin: false, ..Default::default() };
        let plan = build(&files, &choices, &opts, |_| Some(500));
        let job = &plan.jobs[0];
        assert!(job.work_output.replace('\\', "/").ends_with("S/~mkvbatch-E01.tmp.mkv"));
        assert!(job.output.replace('\\', "/").ends_with("S/E01.mkv"));
        assert_eq!(plan.disk[0].needed, 404);
        assert!(plan.disk[0].ok);
        opts.use_recycle_bin = true;
        let plan = build(&files, &choices, &opts, |_| Some(500));
        assert_eq!(plan.disk[0].needed, 808);
        assert!(!plan.disk[0].ok);
    }

    #[test]
    fn folder_mode_uses_each_file_own_choices() {
        let r = reference();
        // Second file: same languages but different ids and names; its own choices keep only its French audio
        let other = vec![track(0, Kind::Video, "", "und"), track(1, Kind::Audio, "English", "en"), track(2, Kind::Audio, "Français", "fr")];
        let a: Vec<TrackChoice> = r.iter().map(|t| choice(t, true)).collect();
        let b: Vec<TrackChoice> = other.iter().map(|t| choice(t, t.lang != "en")).collect();
        let none: Vec<TrackChoice> = r.iter().map(|t| choice(t, false)).collect();
        let items = vec![
            (file("D:/S/E01.mkv", r.clone()), a),
            (file("D:/S/E02.mkv", other), b),
            (file("D:/S/E03.mkv", r.clone()), none),
        ];
        let plan = build_each(&items, &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        assert_eq!(plan.jobs.len(), 2);
        let args = &plan.jobs[1].args;
        assert_eq!(args[args.iter().position(|x| x == "--audio-tracks").unwrap() + 1], "2");
        assert_eq!(plan.rows[2].problem.as_deref(), Some("no track kept"));
    }

    #[test]
    fn external_tracks_are_added_after_tracks_of_their_type() {
        let r = reference();
        let video = file("D:/S/Ep01.mkv", r.clone());
        let ext = |key: &str, kind, name: &str, default| ExternalChoice { key: key.into(), kind, keep: true, name: name.into(), lang: "fr".into(), default, forced: false };
        let choices = vec![ext("fr.srt", Kind::Subtitles, "FR Full : SRT", true), ext("ac3", Kind::Audio, "VF : AC3", false)];
        let videos = vec![
            (video.clone(), vec![("fr.srt".to_string(), "D:/S/Ep01.fr.srt".to_string()), ("ac3".to_string(), "D:/S/Ep01.ac3".to_string())]),
            (file("D:/S/Ep02.mkv", r.clone()), vec![("fr.srt".to_string(), "D:/S/Ep02.fr.srt".to_string())]),
        ];
        let plan = build_external(&videos, &choices, &[], &[], &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(plan.rows[1].problem.as_deref(), Some("missing: VF : AC3"));
        let a = &plan.jobs[0].args;
        assert_eq!(a[a.iter().position(|x| x == "--track-order").unwrap() + 1], "0:0,0:1,0:2,2:0,0:3,0:4,1:0");
        // The video's own subtitles lose their default flag, its audio keeps it
        assert!(a.contains(&"3:no".to_string()) && !a.contains(&"1:no".to_string()));
        assert_eq!(plan.jobs[0].expected_tracks, 7);
        assert_eq!(plan.columns, ["FR Full : SRT", "VF : AC3"]);
    }

    #[test]
    fn external_tracks_can_drop_the_videos_own_tracks() {
        // First video: video, French and Japanese audio, French subtitles; the second has its audio the other way round
        let first = vec![track(0, Kind::Video, "", "und"), track(1, Kind::Audio, "", "fr"), track(2, Kind::Audio, "", "ja"), track(3, Kind::Subtitles, "Complet", "fr")];
        let second = vec![track(0, Kind::Video, "", "und"), track(1, Kind::Audio, "", "ja"), track(2, Kind::Audio, "", "fr"), track(3, Kind::Subtitles, "Complet", "fr")];
        // Keep the Japanese audio only, drop the video's subtitles, add an external French one as default
        let own: Vec<TrackChoice> = first.iter().map(|t| choice(t, t.kind == Kind::Video || t.lang == "ja")).collect();
        let ext = ExternalChoice { key: "fr.ass".into(), kind: Kind::Subtitles, keep: true, name: "FR".into(), lang: "fr".into(), default: true, forced: false };
        let videos = vec![
            (file("D:/S/Ep01.mkv", first), vec![("fr.ass".to_string(), "D:/S/Ep01.fr.ass".to_string())]),
            (file("D:/S/Ep02.mkv", second), vec![("fr.ass".to_string(), "D:/S/Ep02.fr.ass".to_string())]),
        ];
        let plan = build_external(&videos, &[ext.clone()], &own, &[], &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        assert_eq!(plan.jobs.len(), 2);
        let arg = |a: &Vec<String>, k: &str| a[a.iter().position(|x| x == k).unwrap() + 1].clone();
        assert_eq!(arg(&plan.jobs[0].args, "--audio-tracks"), "2");
        assert_eq!(arg(&plan.jobs[1].args, "--audio-tracks"), "1");
        assert!(plan.jobs[1].args.contains(&"--no-subtitles".to_string()));
        assert_eq!(arg(&plan.jobs[1].args, "--track-order"), "0:0,0:1,1:0");
        assert_eq!(plan.jobs[1].expected_tracks, 3);
        // The added subtitles moved before the Japanese audio in the table: same order in every video
        let order: Vec<String> = ["own:0", "ext:fr.ass", "own:2"].iter().map(|s| s.to_string()).collect();
        let plan = build_external(&videos, &[ext], &own, &order, &BatchOptions::default(), |_| Some(u64::MAX));
        assert_eq!(arg(&plan.jobs[1].args, "--track-order"), "0:0,1:0,0:1");
    }

    #[test]
    fn quotes_display_command() {
        let cmd = display_command("mkvmerge", &["--output".into(), "D:/My Show/a.mkv".into(), "1:".into()]);
        assert_eq!(cmd, r#"mkvmerge --output "D:/My Show/a.mkv" 1:"#);
    }

    #[test]
    fn never_overwrites_a_file_in_the_output_folder_and_tolerates_unknown_space() {
        let dir = std::env::temp_dir().join(format!("mkvbatch-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("output")).unwrap();
        std::fs::write(dir.join("output").join("E02.mkv"), "earlier result").unwrap();
        let t = reference();
        let files = vec![file(&dir.join("E01.mkv").to_string_lossy(), t.clone()), file(&dir.join("E02.mkv").to_string_lossy(), t.clone())];
        let choices: Vec<TrackChoice> = t.iter().map(|x| choice(x, true)).collect();

        let plan = build(&files, &choices, &BatchOptions::default(), |_| None);
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(plan.rows[1].problem.as_deref(), Some("already in the output folder, not overwritten"));
        assert!(plan.disk.iter().all(|d| d.ok && !d.known));

        // Every file already there: nothing to run, but the command can still be shown
        std::fs::write(dir.join("output").join("E01.mkv"), "earlier result").unwrap();
        let plan = build(&files, &choices, &BatchOptions::default(), |_| None);
        assert!(plan.jobs.is_empty());
        assert!(plan.preview_args.as_ref().is_some_and(|a| a.last().unwrap().ends_with("E01.mkv")));

        // Replacing the originals writes next to them: the output folder does not matter
        let opts = BatchOptions { replace_originals: true, ..Default::default() };
        assert_eq!(build(&files, &choices, &opts, |_| Some(u64::MAX)).jobs.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

}
