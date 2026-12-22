mod awake;
mod endaction;
mod external;
mod extract;
mod log;
mod update;
mod model;
mod plan;
mod portable;
mod probe;
mod queue;
mod rename;
mod runner;
mod settings;
mod store;
mod window_state;

use model::{BatchOptions, MediaFile, TrackChoice};
use serde::{Deserialize, Serialize};
use settings::Settings;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

struct AppState {
    settings_file: store::JsonFile,
    queue_file: queue::QueueFile,
    /// Files that could not be read at startup, to tell the user
    unreadable: Mutex<Vec<Unreadable>>,
    storage: portable::Storage,
    /// Where data goes when portable mode is off
    profile: PathBuf,
    logs_dir: PathBuf,
    settings: Mutex<Settings>,
    /// Files already read, by path, with their modification time
    cache: Mutex<HashMap<String, (SystemTime, MediaFile)>>,
    running: Mutex<Option<Arc<runner::Control>>>,
    /// Set by the user during the delay before sleep or shutdown
    end_cancelled: AtomicBool,
    /// Language the window shows, for notifications
    ui_french: AtomicBool,
    /// Told each time the window is moved or resized
    window_moved: std::sync::mpsc::Sender<()>,
}

impl AppState {
    /// Folders are opened with their subfolders (a whole series)
    fn deep(&self) -> bool {
        self.settings.lock().unwrap().subfolders
    }

    fn mkvmerge(&self) -> Result<PathBuf, String> {
        probe::locate(&self.settings.lock().unwrap().mkvmerge_path)
            .ok_or_else(|| "mkvmerge was not found: install MKVToolNix or set its path in Settings".to_string())
    }

    fn read(&self, exe: &Path, path: &str) -> Result<MediaFile, String> {
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).map_err(|e| format!("{path}: {e}"))?;
        if let Some((time, file)) = self.cache.lock().unwrap().get(path) {
            if *time == modified {
                return Ok(file.clone());
            }
        }
        let file = probe::probe(exe, Path::new(path))?;
        self.cache.lock().unwrap().insert(path.to_string(), (modified, file.clone()));
        Ok(file)
    }

    /// Reads several files, four at a time (mkvmerge -J is mostly disk bound).
    fn read_all(self: &Arc<Self>, paths: &[String]) -> Result<Vec<Result<MediaFile, String>>, String> {
        let exe = self.mkvmerge()?;
        let results = Mutex::new(vec![None; paths.len()]);
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..4.min(paths.len()) {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if i >= paths.len() {
                        break;
                    }
                    let r = self.read(&exe, &paths[i]);
                    results.lock().unwrap()[i] = Some(r);
                });
            }
        });
        Ok(results.into_inner().unwrap().into_iter().map(Option::unwrap).collect())
    }
}

type AppStateRef<'a> = State<'a, Arc<AppState>>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MkvMergeInfo {
    path: String,
    version: String,
}

#[tauri::command]
fn get_settings(state: AppStateRef) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(state: AppStateRef, mut settings: Settings) -> Result<(), String> {
    // Written by Rust only; the window's copy may be older
    let mut current = state.settings.lock().unwrap();
    settings.last_update_check = settings.last_update_check.max(current.last_update_check);
    settings.window = current.window.clone();
    state.settings_file.save(&settings)?;
    *current = settings;
    Ok(())
}

#[tauri::command]
async fn mkvmerge_info(state: AppStateRef<'_>) -> Result<MkvMergeInfo, String> {
    let exe = state.mkvmerge()?;
    let version = probe::version(&exe).unwrap_or_default();
    Ok(MkvMergeInfo { path: exe.to_string_lossy().into_owned(), version })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Opened {
    folder: String,
    /// All MKV files of the folder, in natural order
    files: Vec<String>,
    /// The file whose tracks are shown (the dropped file, or the folder's first one)
    reference: MediaFile,
}

/// A dropped or chosen file or folder: reads the reference file and lists its folder.
#[tauri::command]
async fn open_path(state: AppStateRef<'_>, path: String) -> Result<Opened, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        let deep = state.deep();
        let (folder, reference) = if p.is_dir() {
            let first = probe::list_mkvs_in(p, deep).into_iter().next().ok_or("no MKV file in this folder")?;
            (p.to_path_buf(), first)
        } else {
            (p.parent().unwrap_or(Path::new(".")).to_path_buf(), p.to_path_buf())
        };
        let files: Vec<String> = probe::list_mkvs_in(&folder, deep).iter().map(|f| f.to_string_lossy().into_owned()).collect();
        let exe = state.mkvmerge()?;
        let reference = state.read(&exe, &reference.to_string_lossy())?;
        let mut s = state.settings.lock().unwrap();
        s.last_folder = folder.to_string_lossy().into_owned();
        let _ = state.settings_file.save(&*s);
        Ok(Opened { folder: folder.to_string_lossy().into_owned(), files, reference })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderContent {
    folder: String,
    files: Vec<MediaFile>,
    /// Files that could not be read, with the reason
    unreadable: Vec<String>,
}

/// Reads every MKV of a folder (or of the folder of a dropped file).
#[tauri::command]
async fn read_folder(state: AppStateRef<'_>, path: String) -> Result<FolderContent, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        let folder = if p.is_dir() { p.to_path_buf() } else { p.parent().unwrap_or(Path::new(".")).to_path_buf() };
        let paths: Vec<String> = probe::list_mkvs_in(&folder, state.deep()).iter().map(|f| f.to_string_lossy().into_owned()).collect();
        if paths.is_empty() {
            return Err("no MKV file in this folder".to_string());
        }
        let (files, unreadable) = split_read(&paths, state.read_all(&paths)?);
        Ok(FolderContent { folder: folder.to_string_lossy().into_owned(), files, unreadable })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn split_read(paths: &[String], read: Vec<Result<MediaFile, String>>) -> (Vec<MediaFile>, Vec<String>) {
    let mut ok = Vec::new();
    let mut unreadable = Vec::new();
    for (path, r) in paths.iter().zip(read) {
        match r {
            Ok(f) => ok.push(f),
            Err(e) => unreadable.push(format!("{}: {e}", Path::new(path).file_name().unwrap_or_default().to_string_lossy())),
        }
    }
    (ok, unreadable)
}

/// One file of the Folder page with the choices made on it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileChoices {
    path: String,
    choices: Vec<TrackChoice>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlanView {
    #[serde(flatten)]
    plan: plan::Plan,
    /// Files that could not be read at all
    unreadable: Vec<String>,
    /// The first job's command line, for the preview
    command: String,
}

/// What to merge: one set of choices applied to several files (Batch), or each file with its own (Folder).
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Request {
    Same { files: Vec<String>, choices: Vec<TrackChoice> },
    Each { items: Vec<FileChoices> },
    /// External tracks: the folder is scanned again, so files added or removed since are taken into account
    External {
        folder: String,
        choices: Vec<external::ExternalChoice>,
        /// The videos' own tracks, chosen on the first video and found again in the others; empty = keep them all
        #[serde(default)]
        own: Vec<TrackChoice>,
        /// Output order as shown in the table: "own:<id on the first video>" and "ext:<group key>"; empty = each
        /// added track right after the video's own tracks of its type
        #[serde(default)]
        order: Vec<String>,
    },
    /// Extraction, the same tracks from every file (chosen on the first one)
    ExtractSame { files: Vec<String>, choices: Vec<TrackChoice>, chapters: bool, attachments: bool },
    /// Extraction, file by file
    ExtractEach { items: Vec<extract::ExtractItem> },
}

impl Request {
    /// How many of its files (or its folder) are not there any more
    fn missing(&self) -> usize {
        let count = |paths: &mut dyn Iterator<Item = &String>| paths.filter(|p| !Path::new(p).exists()).count();
        match self {
            Request::Same { files, .. } | Request::ExtractSame { files, .. } => count(&mut files.iter()),
            Request::Each { items } => count(&mut items.iter().map(|i| &i.path)),
            Request::ExtractEach { items } => count(&mut items.iter().map(|i| &i.path)),
            Request::External { folder, .. } => count(&mut std::iter::once(folder)),
        }
    }

    fn is_extract(&self) -> bool {
        matches!(self, Request::ExtractSame { .. } | Request::ExtractEach { .. })
    }
}

fn make_plan(state: &Arc<AppState>, request: &Request, options: &BatchOptions) -> Result<PlanView, String> {
    let free = |p: &Path| fs4::available_space(p).ok();
    let (plan, unreadable) = match request {
        Request::Same { files, choices } => {
            let (ok, unreadable) = split_read(files, state.read_all(files)?);
            (plan::build(&ok, choices, options, free), unreadable)
        }
        Request::Each { items } => {
            let paths: Vec<String> = items.iter().map(|i| i.path.clone()).collect();
            let read = state.read_all(&paths)?;
            let mut unreadable = Vec::new();
            let mut ok = Vec::new();
            for (item, r) in items.iter().zip(read) {
                match r {
                    Ok(f) => ok.push((f, item.choices.clone())),
                    Err(e) => unreadable.push(format!("{}: {e}", Path::new(&item.path).file_name().unwrap_or_default().to_string_lossy())),
                }
            }
            (plan::build_each(&ok, options, free), unreadable)
        }
        Request::External { folder, choices, own, order } => {
            let pairing = external::scan_in(Path::new(folder), state.deep());
            let paths: Vec<String> = pairing.videos.iter().map(|v| v.path.clone()).collect();
            let read = state.read_all(&paths)?;
            let mut unreadable = Vec::new();
            let mut ok = Vec::new();
            for (video, r) in pairing.videos.into_iter().zip(read) {
                match r {
                    Ok(f) => ok.push((f, video.files)),
                    Err(e) => unreadable.push(format!("{}: {e}", video.name)),
                }
            }
            (plan::build_external(&ok, choices, own, order, options, free), unreadable)
        }
        Request::ExtractSame { files, choices, chapters, attachments } => {
            let (ok, unreadable) = split_read(files, state.read_all(files)?);
            (extract::build(&ok, choices, *chapters, *attachments, options, free), unreadable)
        }
        Request::ExtractEach { items } => {
            let paths: Vec<String> = items.iter().map(|i| i.path.clone()).collect();
            let read = state.read_all(&paths)?;
            let mut unreadable = Vec::new();
            let mut ok = Vec::new();
            for (item, r) in items.iter().zip(read) {
                match r {
                    Ok(f) => ok.push((f, item.clone())),
                    Err(e) => unreadable.push(format!("{}: {e}", Path::new(&item.path).file_name().unwrap_or_default().to_string_lossy())),
                }
            }
            (extract::build_each(&ok, options, free), unreadable)
        }
    };
    let mut exe = state.mkvmerge()?;
    if request.is_extract() {
        exe = extract::mkvextract(&exe);
    } else if plan.jobs.first().is_some_and(|j| j.edit) {
        exe = runner::mkvpropedit(&exe);
    }
    let args = plan.jobs.first().map(|j| &j.args).or(plan.preview_args.as_ref());
    let command = args.map(|a| plan::display_command(&exe.to_string_lossy(), a)).unwrap_or_default();
    Ok(PlanView { plan, unreadable, command })
}

#[tauri::command]
async fn plan_batch(state: AppStateRef<'_>, files: Vec<String>, choices: Vec<TrackChoice>, options: BatchOptions) -> Result<PlanView, String> {
    let state = state.inner().clone();
    let request = Request::Same { files, choices };
    tauri::async_runtime::spawn_blocking(move || make_plan(&state, &request, &options)).await.map_err(|e| e.to_string())?
}

/// Videos of a folder (or of a dropped file's folder) with the subtitle and audio files that go with them.
#[tauri::command]
async fn scan_external(state: AppStateRef<'_>, path: String) -> Result<external::Pairing, String> {
    let deep = state.deep();
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        let folder = if p.is_dir() { p.to_path_buf() } else { p.parent().unwrap_or(Path::new(".")).to_path_buf() };
        let pairing = external::scan_in(&folder, deep);
        if pairing.videos.is_empty() {
            return Err("no MKV file in this folder".to_string());
        }
        Ok(pairing)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn plan_external(state: AppStateRef<'_>, folder: String, choices: Vec<external::ExternalChoice>, own: Vec<TrackChoice>, order: Vec<String>, options: BatchOptions) -> Result<PlanView, String> {
    let state = state.inner().clone();
    let request = Request::External { folder, choices, own, order };
    tauri::async_runtime::spawn_blocking(move || make_plan(&state, &request, &options)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn start_external(app: AppHandle, state: AppStateRef<'_>, folder: String, choices: Vec<external::ExternalChoice>, own: Vec<TrackChoice>, order: Vec<String>, options: BatchOptions) -> Result<usize, String> {
    start(app, state.inner().clone(), Request::External { folder, choices, own, order }, options).await
}

#[tauri::command]
async fn plan_extract(state: AppStateRef<'_>, request: Request, options: BatchOptions) -> Result<PlanView, String> {
    let state = state.inner().clone();
    if !request.is_extract() {
        return Err("not an extraction".into());
    }
    tauri::async_runtime::spawn_blocking(move || make_plan(&state, &request, &options)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn start_extract(app: AppHandle, state: AppStateRef<'_>, request: Request, options: BatchOptions) -> Result<usize, String> {
    if !request.is_extract() {
        return Err("not an extraction".into());
    }
    start(app, state.inner().clone(), request, options).await
}

/// Tracks of one file (the first video on External tracks).
#[tauri::command]
async fn read_file(state: AppStateRef<'_>, path: String) -> Result<MediaFile, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.read(&state.mkvmerge()?, &path)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn plan_folder(state: AppStateRef<'_>, items: Vec<FileChoices>, options: BatchOptions) -> Result<PlanView, String> {
    let state = state.inner().clone();
    let request = Request::Each { items };
    tauri::async_runtime::spawn_blocking(move || make_plan(&state, &request, &options)).await.map_err(|e| e.to_string())?
}

/// Sends progress to the window and keeps the run's journal.
struct EventSink {
    app: AppHandle,
    exe: String,
    log: Mutex<log::RunLog>,
}

impl EventSink {
    fn new(app: &AppHandle, exe: &Path, log: log::RunLog) -> Self {
        EventSink { app: app.clone(), exe: exe.to_string_lossy().into_owned(), log: Mutex::new(log) }
    }
    /// Writes the journal with the run's outcome.
    fn close(&self, state: &AppState, finished: &runner::Finished) {
        let mut log = self.log.lock().unwrap();
        log.finished = Some(finished.clone());
        write_log(&self.app, state, &log);
    }
}

fn write_log(app: &AppHandle, state: &AppState, log: &log::RunLog) {
    if log::save(&state.logs_dir, log).is_ok() {
        let _ = app.emit("log-added", log.id);
    }
}

/// The journal of a run, before any file is merged
fn new_log(source: &str, request: &Request, options: &BatchOptions, exe: &Path) -> log::RunLog {
    let parent = |p: &str| Path::new(p).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let (kind, folder) = match request {
        Request::Same { files, .. } => ("Batch", files.first().map(|f| parent(f)).unwrap_or_default()),
        Request::Each { items } => ("Folder", items.first().map(|i| parent(&i.path)).unwrap_or_default()),
        Request::External { folder, .. } => ("External", folder.clone()),
        Request::ExtractSame { files, .. } => ("Extract", files.first().map(|f| parent(f)).unwrap_or_default()),
        Request::ExtractEach { items } => ("Extract", items.first().map(|i| parent(&i.path)).unwrap_or_default()),
    };
    let mut opts = vec![if options.replace_originals {
        if options.use_recycle_bin { "replace originals (Recycle Bin)".to_string() } else { "replace originals (deleted)".to_string() }
    } else if !options.output_dir.is_empty() {
        format!("output to {}", options.output_dir)
    } else {
        "output subfolder".to_string()
    }];
    if let Some(p) = &options.rename_pattern {
        opts.push(format!("renamed \"{p}\""));
    }
    log::RunLog {
        id: log::new_id(),
        source: if source.is_empty() { kind.to_string() } else { format!("{source} · {kind}") },
        folder,
        options: opts.join(" · "),
        mkvmerge: exe.to_string_lossy().into_owned(),
        ..Default::default()
    }
}

impl runner::Sink for EventSink {
    fn progress(&self, p: &runner::Progress) {
        let _ = self.app.emit("merge-progress", p);
        if let Some(w) = self.app.get_webview_window("main") {
            let _ = w.set_progress_bar(ProgressBarState { status: Some(ProgressBarStatus::Normal), progress: Some((p.overall_permille / 10) as u64) });
        }
    }
    fn file_done(&self, d: &runner::FileDone, job: &plan::Job) {
        let _ = self.app.emit("merge-file-done", d);
        let exe = if job.edit {
            runner::mkvpropedit(Path::new(&self.exe)).to_string_lossy().into_owned()
        } else if job.extract.is_empty() {
            self.exe.clone()
        } else {
            extract::mkvextract(Path::new(&self.exe)).to_string_lossy().into_owned()
        };
        let command = plan::display_command(&exe, &job.args);
        self.log.lock().unwrap().files.push(log::FileLog { done: d.clone(), command });
    }
}

/// Plans again (files may have changed since the preview) and starts merging in the background.
#[tauri::command]
async fn start_batch(app: AppHandle, state: AppStateRef<'_>, files: Vec<String>, choices: Vec<TrackChoice>, options: BatchOptions) -> Result<usize, String> {
    start(app, state.inner().clone(), Request::Same { files, choices }, options).await
}

#[tauri::command]
async fn start_folder(app: AppHandle, state: AppStateRef<'_>, items: Vec<FileChoices>, options: BatchOptions) -> Result<usize, String> {
    start(app, state.inner().clone(), Request::Each { items }, options).await
}

async fn start(app: AppHandle, state: Arc<AppState>, request: Request, options: BatchOptions) -> Result<usize, String> {
    let control = claim(&state)?;
    let result = prepare_and_run(app, state.clone(), request, options, control).await;
    if result.is_err() {
        *state.running.lock().unwrap() = None;
    }
    result
}

/// Takes the single "merge running" slot, so two starts cannot both go through.
fn claim(state: &AppState) -> Result<Arc<runner::Control>, String> {
    let mut running = state.running.lock().unwrap();
    if running.is_some() {
        return Err("a merge is already running".into());
    }
    let control = Arc::new(runner::Control::default());
    *running = Some(control.clone());
    Ok(control)
}

async fn prepare_and_run(app: AppHandle, state: Arc<AppState>, request: Request, options: BatchOptions, control: Arc<runner::Control>) -> Result<usize, String> {
    let exe = state.mkvmerge()?;
    let run_log = new_log("", &request, &options, &exe);
    let st = state.clone();
    let opts = options.clone();
    let view = tauri::async_runtime::spawn_blocking(move || make_plan(&st, &request, &opts)).await.map_err(|e| e.to_string())??;
    if let Some(e) = view.plan.errors.first() {
        return Err(e.clone());
    }
    if let Some(d) = view.plan.disk.iter().find(|d| !d.ok) {
        return Err(format!("not enough space in {}", d.folder));
    }
    let jobs = view.plan.jobs;
    if jobs.is_empty() {
        return Err("no file can be merged".into());
    }

    let settings = runner::Settings { mkvmerge: exe.clone(), replace_originals: options.replace_originals, use_recycle_bin: options.use_recycle_bin };
    let count = jobs.len();
    std::thread::spawn(move || {
        let awake = awake::hold();
        let sink = EventSink::new(&app, &exe, run_log);
        let finished = runner::run(&jobs, &settings, &control, &sink);
        drop(awake);
        sink.close(&state, &finished);
        end_run(&app, &state, &finished, None);
    });
    Ok(count)
}

/// After a merge or a queue: taskbar, UI, notification.
fn end_run(app: &AppHandle, state: &AppState, finished: &runner::Finished, what: Option<&str>) {
    *state.running.lock().unwrap() = None;
    if let Some(w) = app.get_webview_window("main") {
        // Giving a value would show the bar again (Windows): clear it, or leave it red until the window is looked at
        let state = if finished.failed > 0 && !finished.cancelled {
            ProgressBarState { status: Some(ProgressBarStatus::Error), progress: Some(100) }
        } else {
            ProgressBarState { status: Some(ProgressBarStatus::None), progress: None }
        };
        let _ = w.set_progress_bar(state);
        if !finished.cancelled && !w.is_focused().unwrap_or(true) {
            let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
        }
    }
    let _ = app.emit("merge-finished", finished);
    if state.settings.lock().unwrap().notify && !finished.cancelled {
        let fr = state.ui_french.load(Ordering::SeqCst);
        let (s, f) = (finished.succeeded, finished.failed);
        let mut body = match (f, fr) {
            (0, false) => format!("{s} file(s) merged"),
            (0, true) => format!("{s} fichier(s) traité(s)"),
            (_, false) => format!("{s} merged, {f} failed"),
            (_, true) => format!("{s} traité(s), {f} en échec"),
        };
        if what.is_some() {
            body = format!("{}: {body}", if fr { "File terminée" } else { "Queue finished" });
        }
        let _ = app.notification().builder().title("MKV Batch").body(body).show();
    }
}

/// One queue entry: what to merge and how.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueEntry {
    request: Request,
    options: BatchOptions,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct EntryState {
    index: usize,
    /// running, done, failed or cancelled
    state: &'static str,
    message: String,
    succeeded: usize,
    failed: usize,
    skipped: usize,
}

/// Runs the entries one after another. Each entry is checked (files, space) when its turn comes, so space
/// used by the entries before it is taken into account; an entry that cannot run is marked failed and the
/// queue goes on.
#[tauri::command]
async fn start_queue(app: AppHandle, state: AppStateRef<'_>, entries: Vec<QueueEntry>, end_action: endaction::EndAction) -> Result<usize, String> {
    let state = state.inner().clone();
    let mkvmerge = state.mkvmerge()?;
    let control = claim(&state)?;
    state.end_cancelled.store(false, Ordering::SeqCst);
    let count = entries.len();

    std::thread::spawn(move || {
        let awake = awake::hold();
        let start = std::time::Instant::now();
        let (mut succeeded, mut failed) = (0, 0);
        let (mut bytes_in, mut bytes_out) = (0u64, 0u64);
        let emit = |index, state, message: String, f: Option<&runner::Finished>, skipped| {
            let (succeeded, failed) = f.map(|f| (f.succeeded, f.failed)).unwrap_or((0, 0));
            let _ = app.emit("queue-entry", EntryState { index, state, message, succeeded, failed, skipped });
        };
        for (index, entry) in entries.iter().enumerate() {
            if control.cancelled() {
                break;
            }
            emit(index, "running", String::new(), None, 0);
            let mut run_log = new_log("Queue", &entry.request, &entry.options, &mkvmerge);
            let view = match make_plan(&state, &entry.request, &entry.options) {
                Ok(v) => v,
                Err(e) => {
                    run_log.error = Some(e.clone());
                    write_log(&app, &state, &run_log);
                    emit(index, "failed", e, None, 0);
                    continue;
                }
            };
            let gone = match &entry.request {
                Request::External { folder, .. } if !Path::new(folder).is_dir() => Some(format!("folder not found: {folder}")),
                _ if view.plan.rows.is_empty() => view.unreadable.first().map(|u| format!("no file could be read: {u}")),
                _ => None,
            };
            let problem = gone
                .or_else(|| view.plan.errors.first().cloned())
                .or_else(|| view.plan.disk.iter().find(|d| !d.ok).map(|d| format!("not enough space in {}", d.folder)))
                .or_else(|| view.plan.jobs.is_empty().then(|| "no file can be merged".to_string()));
            if let Some(p) = problem {
                run_log.error = Some(p.clone());
                write_log(&app, &state, &run_log);
                emit(index, "failed", p, None, 0);
                continue;
            }
            let skipped = view.plan.rows.iter().filter(|r| r.problem.is_some()).count() + view.unreadable.len();
            let settings = runner::Settings { mkvmerge: mkvmerge.clone(), replace_originals: entry.options.replace_originals, use_recycle_bin: entry.options.use_recycle_bin };
            let sink = EventSink::new(&app, &mkvmerge, run_log);
            let f = runner::run(&view.plan.jobs, &settings, &control, &sink);
            sink.close(&state, &f);
            succeeded += f.succeeded;
            failed += f.failed;
            bytes_in += f.bytes_in;
            bytes_out += f.bytes_out;
            let st = if f.cancelled { "cancelled" } else if f.failed > 0 { "failed" } else { "done" };
            emit(index, st, String::new(), Some(&f), skipped);
        }
        let finished = runner::Finished { succeeded, failed, cancelled: control.cancelled(), elapsed_secs: start.elapsed().as_secs(), bytes_in, bytes_out };
        end_run(&app, &state, &finished, Some("queue"));

        // Sleep or shut down, after a delay the user can use to cancel. Still held during it when there is something to
        // do: a computer asleep by itself before the end would shut down when the user wakes it.
        if end_action != endaction::EndAction::Nothing && !finished.cancelled {
            let _ = app.emit("end-action", (end_action, endaction::DELAY_SECS));
            for _ in 0..endaction::DELAY_SECS * 4 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if state.end_cancelled.load(Ordering::SeqCst) {
                    return;
                }
            }
            drop(awake);
            if let Err(e) = endaction::perform(end_action) {
                let _ = app.emit("end-action-error", e);
            }
        }
    });
    Ok(count)
}

#[derive(Serialize)]
struct SavedQueue {
    items: Vec<queue::Item>,
    /// False when another copy of the app has the queue: this one's is not saved
    kept: bool,
}

/// The entries left when the app was closed. They are only shown: the user starts them.
#[tauri::command]
async fn load_queue(state: AppStateRef<'_>) -> Result<SavedQueue, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        if !state.queue_file.acquire() {
            return SavedQueue { items: Vec::new(), kept: false };
        }
        let restored = state.queue_file.load(|i| Request::deserialize(&i.request).is_ok() && BatchOptions::deserialize(&i.options).is_ok());
        if let Some(kept) = restored.unreadable {
            state.unreadable.lock().unwrap().push(Unreadable::new("queue", kept));
        }
        SavedQueue { items: restored.items, kept: true }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_queue(state: AppStateRef<'_>, items: Vec<queue::Item>) -> Result<(), String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.queue_file.save(&items)).await.map_err(|e| e.to_string())?
}

/// For each entry, how many of its files are not found
#[tauri::command]
async fn missing_files(requests: Vec<Request>) -> Result<Vec<usize>, String> {
    tauri::async_runtime::spawn_blocking(move || requests.iter().map(Request::missing).collect()).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_update(state: AppStateRef<'_>) -> Result<update::UpdateInfo, String> {
    let info = tauri::async_runtime::spawn_blocking(update::check).await.map_err(|e| e.to_string())??;
    let mut s = state.settings.lock().unwrap();
    s.last_update_check = log::now_ms() / 1000;
    let _ = state.settings_file.save(&*s);
    Ok(info)
}

/// Opens the releases page in the browser. Only that page: the window cannot open other addresses.
#[tauri::command]
fn open_releases_page() -> Result<(), String> {
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", update::RELEASES_PAGE]);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(update::RELEASES_PAGE);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// The page is drawn: show the window (hidden until then, so no white flash at launch)
#[tauri::command]
fn window_ready(window: tauri::WebviewWindow) {
    show_main(&window);
}

fn show_main(w: &tauri::WebviewWindow) {
    if w.is_visible().unwrap_or(true) {
        return;
    }
    let maximized = w.state::<Arc<AppState>>().settings.lock().unwrap().window.maximized;
    if maximized {
        let _ = w.maximize();
    }
    let _ = w.show();
    let _ = w.set_focus();
}

/// Before quitting: the last move may be too recent to have been saved
fn remember_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        window_state::remember(&w);
    }
}

/// Downloads the new version, puts it in place of this exe and starts it.
#[tauri::command]
async fn install_update(app: AppHandle, state: AppStateRef<'_>) -> Result<(), String> {
    if state.running.lock().unwrap().is_some() {
        return Err("a merge is running".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = exe.clone();
    tauri::async_runtime::spawn_blocking(move || update::install(&path, env!("CARGO_PKG_VERSION"))).await.map_err(|e| e.to_string())??;
    remember_window(&app);
    // The new start takes the queue
    state.queue_file.close();
    if let Err(e) = std::process::Command::new(&exe).spawn() {
        state.queue_file.reopen();
        return Err(format!("updated; start it again by hand ({e})"));
    }
    app.exit(0);
    Ok(())
}

#[derive(Serialize)]
struct StorageInfo {
    portable: bool,
    folder: String,
}

/// A file of the app that could not be read; `kept` is where it is now, empty when it could not be renamed
#[derive(Serialize, Clone)]
struct Unreadable {
    /// settings or queue
    what: &'static str,
    kept: String,
}

impl Unreadable {
    fn new(what: &'static str, kept: Option<PathBuf>) -> Self {
        Unreadable { what, kept: kept.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() }
    }
}

#[tauri::command]
fn unreadable_files(state: AppStateRef) -> Vec<Unreadable> {
    state.unreadable.lock().unwrap().clone()
}

#[tauri::command]
fn storage_info(state: AppStateRef) -> StorageInfo {
    StorageInfo { portable: state.storage.portable, folder: state.storage.data.to_string_lossy().into_owned() }
}

/// Moves settings, queue and logs next to the exe (portable mode) or back to the user's profile, then restarts.
#[tauri::command]
fn set_portable(app: AppHandle, state: AppStateRef, on: bool) -> Result<(), String> {
    if state.running.lock().unwrap().is_some() {
        return Err("a merge is running".into());
    }
    if on == state.storage.portable {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    remember_window(&app);
    state.settings_file.save(&*state.settings.lock().unwrap())?;
    // Nothing must be written in the old place once the data has moved
    state.settings_file.close();
    state.queue_file.close();
    if let Err(e) = portable::switch(on, exe.parent().unwrap_or(Path::new(".")), &state.profile) {
        state.settings_file.reopen();
        state.queue_file.reopen();
        return Err(e);
    }
    // The data has moved: quit even if the new start fails
    let _ = std::process::Command::new(&exe).spawn();
    app.exit(0);
    Ok(())
}

/// After the user confirmed closing during a merge: stops it, lets the runner remove its unfinished file, then quits.
#[tauri::command]
fn quit_app(app: AppHandle, state: AppStateRef) {
    remember_window(&app);
    let control = state.running.lock().unwrap().clone();
    if let Some(c) = control {
        state.queue_file.freeze();
        c.cancel();
        for _ in 0..50 {
            if state.running.lock().unwrap().is_none() {
                state.queue_file.stopped_to_quit();
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    app.exit(0);
}

#[tauri::command]
fn set_ui_language(state: AppStateRef, lang: String) {
    state.ui_french.store(lang == "fr", Ordering::SeqCst);
}

#[tauri::command]
fn list_logs(state: AppStateRef) -> Vec<log::RunLog> {
    log::list(&state.logs_dir)
}

#[tauri::command]
fn clear_logs(state: AppStateRef) {
    log::clear(&state.logs_dir);
}

/// Opens the logs folder in the file manager.
#[tauri::command]
fn open_logs_folder(state: AppStateRef) -> Result<(), String> {
    let _ = std::fs::create_dir_all(&state.logs_dir);
    let exe = if cfg!(windows) { "explorer" } else { "xdg-open" };
    std::process::Command::new(exe).arg(&state.logs_dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_end_action(state: AppStateRef) {
    state.end_cancelled.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn cancel_batch(state: AppStateRef) {
    if let Some(control) = state.running.lock().unwrap().as_ref() {
        control.cancel();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let exe = std::env::current_exe()?;
            update::clean_up(&exe);
            let exe_dir = exe.parent().unwrap_or(Path::new(".")).to_path_buf();
            let new_profile = app.path().app_config_dir()?;
            let local = app.path().app_local_data_dir()?;
            let profile = portable::adopt_old_profile(&new_profile);
            let storage = portable::locate(&exe_dir, &profile);
            // WebView2 of the previous run may take a few seconds to let go of the folder
            std::thread::spawn(move || {
                for _ in 0..10 {
                    let (left, old) = (portable::clean_up(&exe_dir), portable::remove_old_cache(&new_profile, &local));
                    if left && old {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
            });
            let queue_file = queue::QueueFile::new(storage.data.join(portable::QUEUE));
            let settings_file = store::JsonFile::new(storage.data.join("settings.json"));
            let mut unreadable = Vec::new();
            let settings = match settings_file.load::<Settings>() {
                store::Loaded::Read(s) => s,
                store::Loaded::Missing => Settings::default(),
                store::Loaded::Unreadable(kept) => {
                    unreadable.push(Unreadable::new("settings", kept));
                    Settings::default()
                }
            };
            let logs_dir = storage.data.join("logs");
            let window_state = settings.window.clone();
            let (window_moved, moved) = std::sync::mpsc::channel();
            app.manage(Arc::new(AppState { settings_file, queue_file, unreadable: Mutex::new(unreadable), storage: storage.clone(), profile, logs_dir, settings: Mutex::new(settings), cache: Mutex::default(), running: Mutex::default(), end_cancelled: AtomicBool::new(false), ui_french: AtomicBool::new(false), window_moved }));

            // Created here and not by tauri.conf.json ("create": false), to choose where WebView2 keeps its files
            let config = app.config().app.windows.first().cloned().ok_or("no window in tauri.conf.json")?;
            let mut window = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?.title(format!("{} {}", config.title, env!("CARGO_PKG_VERSION")));
            if let Some(dir) = storage.webview {
                window = window.data_directory(dir);
            }
            let w = window.build()?;
            window_state::restore(&w, &window_state);
            window_state::watch(w.clone(), moved);
            // Shown by the page once drawn; shown anyway after a while if the page never says so
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                show_main(&w);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_settings, save_settings, mkvmerge_info, open_path, read_folder, plan_batch, plan_folder, start_batch, start_folder, scan_external, read_file, plan_extract, start_extract, plan_external, start_external, start_queue, load_queue, save_queue, missing_files, cancel_batch, cancel_end_action, list_logs, clear_logs, open_logs_folder, set_ui_language, check_update, install_update, open_releases_page, window_ready, storage_info, unreadable_files, set_portable, quit_app])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) = event {
                let _ = window.state::<Arc<AppState>>().window_moved.send(());
            }
            // A red bar left by failed files goes once the window is looked at
            if let tauri::WindowEvent::Focused(true) = event {
                let state = window.state::<Arc<AppState>>();
                if state.running.lock().unwrap().is_none() {
                    if let Some(w) = window.app_handle().get_webview_window("main") {
                        let _ = w.set_progress_bar(ProgressBarState { status: Some(ProgressBarStatus::None), progress: None });
                    }
                }
            }
            // Closing during a merge would leave mkvmerge running and a half-written file: ask first
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                remember_window(window.app_handle());
                let state = window.state::<Arc<AppState>>();
                if state.running.lock().unwrap().is_some() {
                    api.prevent_close();
                    let _ = window.emit("close-requested", ());
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
