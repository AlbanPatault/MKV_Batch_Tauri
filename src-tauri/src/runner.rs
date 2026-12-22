//! Runs the jobs one after another with `mkvmerge --gui-mode`, reporting progress, then checks each result.

use crate::plan::Job;
use crate::probe;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub index: usize,
    pub total: usize,
    pub file: String,
    pub file_pct: u32,
    /// 0..=1000, weighted by the work of each file
    pub overall_permille: u32,
    pub elapsed_secs: u64,
    pub eta_secs: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileDone {
    pub index: usize,
    pub file: String,
    pub output: String,
    pub ok: bool,
    pub message: String,
    /// mkvmerge warnings (the file is written anyway)
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub secs: u64,
    /// Size before and after, for a merged or edited file (0 otherwise)
    #[serde(default)]
    pub bytes_in: u64,
    #[serde(default)]
    pub bytes_out: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Finished {
    pub succeeded: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub elapsed_secs: u64,
    /// Total size of the merged files before and after
    #[serde(default)]
    pub bytes_in: u64,
    #[serde(default)]
    pub bytes_out: u64,
}

pub trait Sink: Send + Sync {
    fn progress(&self, p: &Progress);
    fn file_done(&self, d: &FileDone, job: &Job);
}

#[derive(Default)]
pub struct Control {
    cancel: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl Control {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

pub struct Settings {
    pub mkvmerge: PathBuf,
    pub replace_originals: bool,
    pub use_recycle_bin: bool,
}

/// Progress of a run, in bytes of work (see `Job::work`).
struct Estimate {
    total: f64,
    /// Files behind us, whatever became of them: the progress bar
    passed: f64,
    /// Work really done: a file that failed at once says nothing about the speed
    worked: f64,
}

impl Estimate {
    fn new(jobs: &[Job]) -> Self {
        Estimate { total: jobs.iter().map(|j| j.work() as f64).sum(), passed: 0.0, worked: 0.0 }
    }

    /// (0 to 1, seconds left) while a job of this `work` is at `pct` %. No time given before 1 % of the work is done.
    fn at(&self, work: u64, pct: u32, elapsed: f64) -> (f64, Option<u64>) {
        let current = work as f64 * pct as f64 / 100.0;
        let (position, worked) = (self.passed + current, self.worked + current);
        let eta = (worked > self.total * 0.01).then(|| (elapsed * (self.total - position) / worked).round() as u64);
        (position / self.total, eta)
    }

    fn file_done(&mut self, work: u64, pct: u32) {
        self.passed += work as f64;
        self.worked += work as f64 * pct as f64 / 100.0;
    }
}

pub fn run(jobs: &[Job], settings: &Settings, control: &Arc<Control>, sink: &dyn Sink) -> Finished {
    let start = Instant::now();
    let mut estimate = Estimate::new(jobs);
    let (mut succeeded, mut failed) = (0, 0);
    let (mut all_in, mut all_out) = (0u64, 0u64);

    for (index, job) in jobs.iter().enumerate() {
        if control.cancelled() {
            break;
        }
        let name = file_name(&job.input);
        let reached = Cell::new(0);
        let report = |pct: u32| {
            reached.set(pct);
            let elapsed = start.elapsed().as_secs_f64();
            let (overall, eta) = estimate.at(job.work(), pct, elapsed);
            sink.progress(&Progress {
                index,
                total: jobs.len(),
                file: name.clone(),
                file_pct: pct,
                overall_permille: (overall * 1000.0).round() as u32,
                elapsed_secs: elapsed as u64,
                eta_secs: eta,
            });
        };
        report(0);

        let file_start = Instant::now();
        let mut warnings = Vec::new();
        let result = if job.edit {
            edit(job, settings, control, &report, &mut warnings)
        } else if job.extract.is_empty() {
            merge(job, settings, control, &report, &mut warnings).and_then(|_| finish(job, settings))
        } else {
            extract(job, settings, control, &report, &mut warnings)
        };
        // Remove what was written, but never a file that was there before (an edited file is the original)
        if !job.edit && result.as_ref().is_err_and(|e| e != "already in the output folder, not overwritten") {
            let _ = std::fs::remove_file(&job.work_output);
            for f in &job.extract {
                let _ = std::fs::remove_file(f);
            }
        }
        let cancelled = control.cancelled();
        let (bytes_in, bytes_out) = match (&result, job.extract.is_empty()) {
            (Ok(_), true) => (job.input_size, std::fs::metadata(&job.output).map(|m| m.len()).unwrap_or(0)),
            _ => (0, 0),
        };
        if bytes_out > 0 {
            all_in += bytes_in;
            all_out += bytes_out;
        }
        match &result {
            Ok(_) => succeeded += 1,
            Err(_) if !cancelled => failed += 1,
            Err(_) => {}
        }
        let ok = result.is_ok();
        sink.file_done(&FileDone {
            index,
            file: name,
            output: job.output.clone(),
            ok,
            message: match result {
                Ok(m) => m,
                Err(_) if cancelled => "cancelled".into(),
                Err(e) => e,
            },
            warnings,
            secs: file_start.elapsed().as_secs(),
            bytes_in,
            bytes_out,
        }, job);
        let pct = if ok { 100 } else { reached.get() };
        estimate.file_done(job.work(), pct);
    }

    Finished { succeeded, failed, cancelled: control.cancelled(), elapsed_secs: start.elapsed().as_secs(), bytes_in: all_in, bytes_out: all_out }
}

/// mkvpropedit, next to mkvmerge
pub fn mkvpropedit(mkvmerge: &Path) -> PathBuf {
    mkvmerge.with_file_name(if cfg!(windows) { "mkvpropedit.exe" } else { "mkvpropedit" })
}

/// Changes names, languages and flags in place with mkvpropedit (a second, no copy), then renames when asked.
fn edit(job: &Job, settings: &Settings, control: &Control, report: &dyn Fn(u32), warnings: &mut Vec<String>) -> Result<String, String> {
    let (input, output) = (Path::new(&job.input), Path::new(&job.output));
    let renamed = !output.to_string_lossy().eq_ignore_ascii_case(&input.to_string_lossy());
    if renamed && output.exists() {
        return Err(format!("{} already exists, original kept", file_name(&job.output)));
    }
    let exe = mkvpropedit(&settings.mkvmerge);
    if !exe.is_file() {
        return Err(format!("mkvpropedit was not found next to mkvmerge ({})", exe.display()));
    }
    tool(&exe, "mkvpropedit", &job.args, control, report, warnings)?;
    let out = probe::probe(&settings.mkvmerge, input).map_err(|e| format!("edited file unreadable: {e}"))?;
    if out.tracks.len() != job.expected_tracks {
        return Err(format!("edited file has {} tracks instead of {}", out.tracks.len(), job.expected_tracks));
    }
    if renamed {
        std::fs::rename(input, output).map_err(|e| format!("edited, but not renamed: {e}"))?;
    }
    report(100);
    Ok("edited in place (mkvpropedit)".into())
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Runs mkvmerge for one job. Its exit code is 0 (ok), 1 (warnings, file written) or 2 (error).
fn merge(job: &Job, settings: &Settings, control: &Control, report: &dyn Fn(u32), warnings: &mut Vec<String>) -> Result<(), String> {
    // The file may have appeared since the check
    if !settings.replace_originals && Path::new(&job.output).exists() {
        return Err("already in the output folder, not overwritten".into());
    }
    if let Some(dir) = Path::new(&job.work_output).parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    tool(&settings.mkvmerge, "mkvmerge", &job.args, control, report, warnings)
}

/// Extracts tracks, chapters and attachments of one file with mkvextract, then checks every file is there.
fn extract(job: &Job, settings: &Settings, control: &Control, report: &dyn Fn(u32), warnings: &mut Vec<String>) -> Result<String, String> {
    if job.extract.iter().any(|f| Path::new(f).exists()) {
        return Err("already in the output folder, not overwritten".into());
    }
    for f in &job.extract {
        if let Some(dir) = Path::new(f).parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
    }
    let exe = crate::extract::mkvextract(&settings.mkvmerge);
    if !exe.is_file() {
        return Err(format!("mkvextract was not found next to mkvmerge ({})", exe.display()));
    }
    tool(&exe, "mkvextract", &job.args, control, report, warnings)?;
    match job.extract.iter().find(|f| !Path::new(f).exists()) {
        Some(f) => Err(format!("{} was not written", file_name(f))),
        None => Ok("done".into()),
    }
}

/// Runs mkvmerge or mkvextract in GUI mode: progress lines, errors and warnings.
fn tool(exe: &Path, what: &str, args: &[String], control: &Control, report: &dyn Fn(u32), warnings: &mut Vec<String>) -> Result<(), String> {
    let mut child = probe::command(exe)
        .args(["--gui-mode", "--ui-language", "en"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {what}: {e}"))?;
    let stdout = child.stdout.take().unwrap();
    *control.child.lock().unwrap() = Some(child);

    let mut errors = Vec::new();
    let mut last = 0;
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(pct) = line.strip_prefix("#GUI#progress ").and_then(|p| p.trim().trim_end_matches('%').parse::<u32>().ok()) {
            if pct != last {
                last = pct;
                report(pct.min(100));
            }
        } else if let Some(e) = line.strip_prefix("#GUI#error ") {
            errors.push(e.trim().to_string());
        } else if let Some(w) = line.strip_prefix("#GUI#warning ") {
            warnings.push(w.trim().to_string());
        } else if let Some(e) = line.strip_prefix("Error: ") {
            errors.push(e.trim().to_string());
        }
    }
    let status = control.child.lock().unwrap().take().and_then(|mut c| c.wait().ok());
    if control.cancelled() {
        return Err("cancelled".into());
    }
    match status.and_then(|s| s.code()) {
        Some(0) | Some(1) => Ok(()),
        _ if !errors.is_empty() => Err(errors.join("; ")),
        code => Err(format!("{what} failed (exit code {code:?})")),
    }
}

/// Checks the new file, then puts it in place of the original when asked to.
fn finish(job: &Job, settings: &Settings) -> Result<String, String> {
    let out = probe::probe(&settings.mkvmerge, Path::new(&job.work_output)).map_err(|e| format!("new file unreadable: {e}"))?;
    if out.tracks.len() != job.expected_tracks {
        return Err(format!("new file has {} tracks instead of {}", out.tracks.len(), job.expected_tracks));
    }
    let tolerance = 1500.max(job.duration_ms / 200);
    if job.duration_ms > 0 && out.duration_ms.abs_diff(job.duration_ms) > tolerance {
        return Err(format!("new file lasts {} s instead of {} s", out.duration_ms / 1000, job.duration_ms / 1000));
    }
    if !settings.replace_originals {
        return Ok("done".into());
    }

    let (input, output, work) = (Path::new(&job.input), Path::new(&job.output), Path::new(&job.work_output));
    let renamed = !output.to_string_lossy().eq_ignore_ascii_case(&input.to_string_lossy());
    if renamed && output.exists() {
        return Err(format!("{} already exists, original kept", file_name(&job.output)));
    }
    if settings.use_recycle_bin {
        trash::delete(input).map_err(|e| format!("cannot move the original to the Recycle Bin: {e}"))?;
    } else {
        std::fs::remove_file(input).map_err(|e| format!("cannot delete the original: {e}"))?;
    }
    std::fs::rename(work, output).map_err(|e| format!("original removed but the new file is still {}: {e}", work.display()))?;
    Ok(if settings.use_recycle_bin { "replaced (original in the Recycle Bin)".into() } else { "replaced".into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BatchOptions, TrackChoice};
    use crate::plan;

    struct Collect(Mutex<Vec<String>>);
    impl Sink for Collect {
        fn progress(&self, p: &Progress) {
            self.0.lock().unwrap().push(format!("p {} {}", p.index, p.file_pct));
        }
        fn file_done(&self, d: &FileDone, _: &Job) {
            self.0.lock().unwrap().push(format!("d {} {} {}", d.index, d.ok, d.message));
        }
    }

    fn job(input_size: u64, estimated_bytes: u64, args: &[&str], extract: bool, edit: bool) -> Job {
        Job {
            input: "a.mkv".into(), output: "b.mkv".into(), work_output: "b.mkv".into(), args: args.iter().map(|a| a.to_string()).collect(),
            expected_tracks: 1, duration_ms: 0, input_size, estimated_bytes, extract: if extract { vec!["x".into()] } else { vec![] }, edit,
        }
    }
    const GB: u64 = 1_000_000_000;

    #[test]
    fn an_edit_weighs_little_beside_a_copy() {
        let (copy, edit) = (job(10 * GB, 9 * GB, &[], false, false), job(10 * GB, 0, &[], false, true));
        assert!(copy.work() > 100 * edit.work());
        // The video left out is read but not written
        assert!(job(10 * GB, GB, &[], false, false).work() < copy.work());
        // Nine edits done in 5 s, then the only copy: nearly everything is left
        let mut jobs = vec![edit; 9];
        jobs.push(copy.clone());
        let mut e = Estimate::new(&jobs);
        for j in &jobs[..9] {
            e.file_done(j.work(), 100);
        }
        let (done, eta) = e.at(copy.work(), 0, 5.0);
        assert!(done < 0.05 && eta.unwrap() > 100, "{done} {eta:?}");
        // Halfway through the copy, after 60 s: about as long again
        let (done, eta) = e.at(copy.work(), 50, 60.0);
        assert!((0.5..0.53).contains(&done) && (50..60).contains(&eta.unwrap()), "{done} {eta:?}");
        e.file_done(copy.work(), 100);
        assert_eq!(e.passed, e.total);
    }

    #[test]
    fn extraction_reads_the_whole_file_only_for_tracks() {
        let tracks = job(10 * GB, 1000, &["a.mkv", "tracks", "2:x.srt"], true, false);
        let fonts = job(10 * GB, 1000, &["a.mkv", "attachments", "1:x.ttf"], true, false);
        assert!(tracks.work() > 10 * GB && fonts.work() < GB);
    }

    #[test]
    fn a_file_that_fails_at_once_does_not_shorten_the_time_left() {
        let j = job(GB, GB, &[], false, false);
        let mut e = Estimate::new(&vec![j.clone(); 4]);
        e.file_done(j.work(), 100);
        let before = e.at(j.work(), 0, 10.0);
        assert_eq!(before, (0.25, Some(30)));
        e.file_done(j.work(), 0);
        assert_eq!(e.at(j.work(), 0, 10.0), (0.5, Some(20)));
        // Nothing worked yet: no guess
        let mut e = Estimate::new(&vec![j.clone(); 2]);
        e.file_done(j.work(), 0);
        assert_eq!(e.at(j.work(), 0, 1.0).1, None);
    }

    /// End-to-end on a real file: needs mkvmerge and ffmpeg, skipped when either is missing.
    #[test]
    fn merges_and_replaces_a_real_file() {
        let Some(mkvmerge) = probe::locate("") else { return };
        let dir = std::env::temp_dir().join(format!("mkvbatch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("Show.S01E04.mkv");
        let made = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=10:duration=3", "-f", "lavfi", "-i", "sine=d=3",
                "-f", "lavfi", "-i", "sine=f=660:d=3", "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-preset", "ultrafast",
                "-c:a", "aac", "-metadata:s:a:0", "language=fre", "-metadata:s:a:1", "language=eng"])
            .arg(&src)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }

        let file = probe::probe(&mkvmerge, &src).unwrap();
        let mut choices: Vec<TrackChoice> = file
            .tracks
            .iter()
            .map(|t| TrackChoice { id: t.id, kind: t.kind, keep: t.lang != "en", orig_name: t.name.clone(), orig_lang: t.lang.clone(), name: t.name.clone(), lang: t.lang.clone(), default: true, forced: false })
            .collect();
        choices[1].name = "VF".into();
        let opts = BatchOptions { replace_originals: true, use_recycle_bin: false, rename_pattern: Some("Show - S01EXX".into()), ..Default::default() };
        let plan = plan::build(&[file], &choices, &opts, |_| Some(u64::MAX));
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);

        let sink = Collect(Mutex::new(Vec::new()));
        let settings = Settings { mkvmerge: mkvmerge.clone(), replace_originals: true, use_recycle_bin: false };
        let result = run(&plan.jobs, &settings, &Arc::new(Control::default()), &sink);
        let log = sink.0.lock().unwrap().join("\n");
        assert_eq!((result.succeeded, result.failed), (1, 0), "{log}");
        assert!(log.contains("p 0 100"), "{log}");

        let renamed = dir.join("Show - S01E04.mkv");
        assert!(!src.exists() && renamed.exists());
        let out = probe::probe(&mkvmerge, &renamed).unwrap();
        assert_eq!(out.tracks.len(), 2);
        assert_eq!(out.tracks[1].name, "VF");
        assert!(!dir.join("~mkvbatch-Show.S01E04.tmp.mkv").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Names, language and flags changed in place with mkvpropedit, then renamed: needs MKVToolNix and ffmpeg.
    #[test]
    fn edits_a_real_file_in_place() {
        let Some(mkvmerge) = probe::locate("") else { return };
        let dir = std::env::temp_dir().join(format!("mkvbatch-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("Show.S01E02.mkv");
        let made = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=10:duration=2", "-f", "lavfi", "-i", "sine=d=2",
                "-map", "0", "-map", "1", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-metadata:s:a:0", "language=eng"])
            .arg(&src)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        let file = probe::probe(&mkvmerge, &src).unwrap();
        let mut choices: Vec<TrackChoice> = file.tracks.iter().map(|t| TrackChoice { id: t.id, kind: t.kind, keep: true, orig_name: t.name.clone(), orig_lang: t.lang.clone(), name: t.name.clone(), lang: t.lang.clone(), default: true, forced: false }).collect();
        choices[1].name = "VO".into();
        choices[1].lang = "en-GB".into();
        let opts = BatchOptions { replace_originals: true, rename_pattern: Some("Show - S01EXX".into()), ..Default::default() };
        let plan = plan::build(&[file], &choices, &opts, |_| Some(u64::MAX));
        assert!(plan.jobs[0].edit, "{:?}", plan.jobs[0]);
        let sink = Collect(Mutex::new(Vec::new()));
        let settings = Settings { mkvmerge: mkvmerge.clone(), replace_originals: true, use_recycle_bin: false };
        let result = run(&plan.jobs, &settings, &Arc::new(Control::default()), &sink);
        assert_eq!((result.succeeded, result.failed), (1, 0), "{}", sink.0.lock().unwrap().join("\n"));
        assert!(result.bytes_in > 0 && result.bytes_out > 0);
        let renamed = dir.join("Show - S01E02.mkv");
        assert!(!src.exists() && renamed.exists());
        let out = probe::probe(&mkvmerge, &renamed).unwrap();
        assert_eq!((out.tracks[1].name.as_str(), out.tracks[1].lang.as_str()), ("VO", "en-GB"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// External subtitles added to a real file: needs mkvmerge and ffmpeg, skipped when either is missing.
    #[test]
    fn adds_external_subtitles_to_a_real_file() {
        use crate::external::{scan, ExternalChoice};
        let Some(mkvmerge) = probe::locate("") else { return };
        let dir = std::env::temp_dir().join(format!("mkvbatch-ext-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("Ep01.mkv");
        let made = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=10:duration=3", "-c:v", "libx264", "-preset", "ultrafast"])
            .arg(&video)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        std::fs::write(dir.join("Ep01.fr.forced.srt"), "1\n00:00:01,000 --> 00:00:02,000\nBonjour\n").unwrap();

        let pairing = scan(&dir);
        let g = &pairing.groups[0];
        assert_eq!((g.key.as_str(), g.lang.as_str(), g.forced), ("fr.forced.srt", "fr", true));
        let choice = ExternalChoice { key: g.key.clone(), kind: g.kind, keep: true, name: g.name.clone(), lang: g.lang.clone(), default: true, forced: g.forced };
        let file = probe::probe(&mkvmerge, &video).unwrap();
        let videos = vec![(file, pairing.videos[0].files.clone())];
        let plan = plan::build_external(&videos, &[choice], &[], &[], &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);

        let sink = Collect(Mutex::new(Vec::new()));
        let settings = Settings { mkvmerge: mkvmerge.clone(), replace_originals: false, use_recycle_bin: false };
        let result = run(&plan.jobs, &settings, &Arc::new(Control::default()), &sink);
        assert_eq!((result.succeeded, result.failed), (1, 0), "{}", sink.0.lock().unwrap().join("\n"));
        let out = probe::probe(&mkvmerge, &dir.join("output").join("Ep01.mkv")).unwrap();
        let sub = &out.tracks[1];
        assert_eq!((sub.lang.as_str(), sub.name.as_str(), sub.forced, sub.default), ("fr", "FR Forced : SRT", true, true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Tracks extracted from a real file with mkvextract: needs MKVToolNix and ffmpeg.
    #[test]
    fn extracts_tracks_from_a_real_file() {
        let Some(mkvmerge) = probe::locate("") else { return };
        let dir = std::env::temp_dir().join(format!("mkvbatch-extract-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("Ep01.mkv");
        let made = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=10:duration=3", "-c:v", "libx264", "-preset", "ultrafast"])
            .arg(&video)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        std::fs::write(dir.join("Ep01.fr.srt"), "1\n00:00:01,000 --> 00:00:02,000\nBonjour\n").unwrap();
        let muxed = dir.join("Show.mkv");
        let ok = probe::command(&mkvmerge).arg("-o").arg(&muxed).arg(&video).arg("--language").arg("0:fr").arg(dir.join("Ep01.fr.srt")).status();
        assert!(ok.is_ok_and(|s| s.code().is_some_and(|c| c <= 1)));

        let file = probe::probe(&mkvmerge, &muxed).unwrap();
        let item = crate::extract::ExtractItem { path: file.path.clone(), tracks: vec![0, 1], chapters: true, attachments: vec![] };
        let plan = crate::extract::build_each(&[(file, item)], &BatchOptions::default(), |_| Some(u64::MAX));
        assert_eq!(plan.jobs.len(), 1, "{:?}", plan.rows);
        let sink = Collect(Mutex::new(Vec::new()));
        let settings = Settings { mkvmerge: mkvmerge.clone(), replace_originals: false, use_recycle_bin: false };
        let result = run(&plan.jobs, &settings, &Arc::new(Control::default()), &sink);
        assert_eq!((result.succeeded, result.failed), (1, 0), "{}", sink.0.lock().unwrap().join("\n"));
        let srt = std::fs::read_to_string(dir.join("extract").join("Show.fr.srt")).unwrap();
        assert!(srt.contains("Bonjour"));
        assert!(dir.join("extract").join("Show.h264").exists());
        // A second run never overwrites what is there
        let again = crate::extract::build_each(&[(probe::probe(&mkvmerge, &muxed).unwrap(), crate::extract::ExtractItem { path: muxed.to_string_lossy().into(), tracks: vec![1], chapters: false, attachments: vec![] })], &BatchOptions::default(), |_| Some(u64::MAX));
        assert!(again.jobs.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file that appears in the output folder after the check is left alone: needs mkvmerge and ffmpeg.
    #[test]
    fn does_not_overwrite_a_file_that_appeared_after_the_check() {
        let Some(mkvmerge) = probe::locate("") else { return };
        let dir = std::env::temp_dir().join(format!("mkvbatch-noover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("E01.mkv");
        let made = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=10:duration=2", "-c:v", "libx264", "-preset", "ultrafast"])
            .arg(&src)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        let file = probe::probe(&mkvmerge, &src).unwrap();
        let choices: Vec<TrackChoice> = file.tracks.iter().map(|t| TrackChoice { id: t.id, kind: t.kind, keep: true, orig_name: t.name.clone(), orig_lang: t.lang.clone(), name: t.name.clone(), lang: t.lang.clone(), default: true, forced: false }).collect();
        let plan = plan::build(&[file], &choices, &BatchOptions::default(), |_| Some(u64::MAX));
        assert_eq!(plan.jobs.len(), 1);

        std::fs::create_dir_all(dir.join("output")).unwrap();
        std::fs::write(dir.join("output").join("E01.mkv"), "keep me").unwrap();
        let sink = Collect(Mutex::new(Vec::new()));
        let settings = Settings { mkvmerge, replace_originals: false, use_recycle_bin: true };
        let result = run(&plan.jobs, &settings, &Arc::new(Control::default()), &sink);
        assert_eq!((result.succeeded, result.failed), (0, 1));
        assert_eq!(std::fs::read_to_string(dir.join("output").join("E01.mkv")).unwrap(), "keep me");
        let _ = std::fs::remove_dir_all(&dir);
    }

}