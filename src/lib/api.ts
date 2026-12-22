// Types and calls shared with the Rust side (src-tauri/src/model.rs, plan.rs, runner.rs).
import { invoke } from "@tauri-apps/api/core";

export type Kind = "video" | "audio" | "subtitles";

export interface Track {
  id: number;
  kind: Kind;
  codec: string;
  name: string;
  lang: string;
  default: boolean;
  forced: boolean;
  detail: string;
  bytes: number | null;
  /** Matroska codec id (A_OPUS, S_TEXT/ASS…) */
  codecId?: string;
}

export interface Attachment {
  id: number;
  name: string;
  size: number;
  mime: string;
}

export interface MediaFile {
  path: string;
  name: string;
  size: number;
  durationMs: number;
  title: string;
  tracks: Track[];
  chapters: number;
  attachments: number;
  attachmentList?: Attachment[];
}

/** Extract page: what is ticked on one file */
export interface Selection {
  tracks: Record<number, boolean>;
  chapters: boolean;
  attachments: Record<number, boolean>;
  /** Batch mode: every attachment of every file */
  allAttachments: boolean;
}

export interface ExtractItem {
  path: string;
  tracks: number[];
  chapters: boolean;
  attachments: number[];
}

export interface TrackChoice {
  id: number;
  kind: Kind;
  keep: boolean;
  origName: string;
  origLang: string;
  name: string;
  lang: string;
  default: boolean;
  forced: boolean;
}

export interface BatchOptions {
  outputDir: string;
  replaceOriginals: boolean;
  useRecycleBin: boolean;
  renamePattern: string | null;
}

export interface CheckRow {
  name: string;
  found: boolean[];
  outputName: string;
  problem: string | null;
}

export interface DiskNeed {
  folder: string;
  needed: number;
  free: number;
  ok: boolean;
  /** False when the drive did not say how much space is free */
  known: boolean;
}

export interface PlanView {
  jobs: { input: string; output: string }[];
  columns: string[];
  rows: CheckRow[];
  disk: DiskNeed[];
  errors: string[];
  unreadable: string[];
  command: string;
}

export interface Opened {
  folder: string;
  files: string[];
  reference: MediaFile;
}

export interface FolderContent {
  folder: string;
  files: MediaFile[];
  unreadable: string[];
}

export interface FileChoices {
  path: string;
  choices: TrackChoice[];
}

export interface ExternalGroup {
  key: string;
  kind: Kind;
  lang: string;
  forced: boolean;
  name: string;
  count: number;
}

export interface Pairing {
  folder: string;
  videos: { path: string; name: string; files: [string, string][] }[];
  groups: ExternalGroup[];
  orphans: string[];
}

export interface ExternalChoice {
  key: string;
  kind: Kind;
  keep: boolean;
  name: string;
  lang: string;
  default: boolean;
  forced: boolean;
}

/** What a queue entry merges; mirrors `Request` in lib.rs. */
export type MergeRequest =
  | { kind: "same"; files: string[]; choices: TrackChoice[] }
  | { kind: "each"; items: FileChoices[] }
  | { kind: "external"; folder: string; choices: ExternalChoice[]; own: TrackChoice[]; order: string[] }
  | { kind: "extractSame"; files: string[]; choices: TrackChoice[]; chapters: boolean; attachments: boolean }
  | { kind: "extractEach"; items: ExtractItem[] };

export type EndAction = "nothing" | "sleep" | "shutdown";

export interface QueueEntryState {
  index: number;
  state: "running" | "done" | "failed" | "cancelled";
  message: string;
  succeeded: number;
  failed: number;
  skipped: number;
}

/** An entry as it is kept on disk */
export interface SavedEntry {
  /** Page it came from */
  source: "Batch" | "Folder" | "External" | "Extract";
  title: string;
  detail: string;
  request: MergeRequest;
  options: BatchOptions;
  state: "waiting" | QueueEntryState["state"];
  message: string;
  succeeded: number;
  failed: number;
  skipped: number;
}

export interface UpdateInfo {
  current: string;
  latest: string | null;
  newer: boolean;
  notes: string;
}

export interface Settings {
  mkvmergePath: string;
  lastFolder: string;
  outputDir: string;
  replaceOriginals: boolean;
  useRecycleBin: boolean;
  notify: boolean;
  theme: "dark" | "light";
  renamePattern: string;
  language: "auto" | "en" | "fr";
  checkUpdates: boolean;
  lastUpdateCheck: number;
  /** The Batch tour was seen (finished or skipped) */
  tourDone: boolean;
  /** Folders are opened with their subfolders (a whole series) */
  subfolders: boolean;
}

export interface TourStep {
  /** Value of the element's data-tour attribute */
  target: string;
  title: string;
  text: string;
}

export interface Progress {
  index: number;
  total: number;
  file: string;
  filePct: number;
  overallPermille: number;
  elapsedSecs: number;
  etaSecs: number | null;
}

export interface FileDone {
  index: number;
  file: string;
  output: string;
  ok: boolean;
  message: string;
  warnings: string[];
  secs: number;
  /** Size before and after, for a merged or edited file (0 otherwise) */
  bytesIn?: number;
  bytesOut?: number;
}

export interface FileLog extends FileDone {
  command: string;
}

/** One run, as written in the logs folder */
export interface RunLog {
  id: number;
  source: string;
  folder: string;
  options: string;
  mkvmerge: string;
  error: string | null;
  files: FileLog[];
  finished: Finished | null;
}

export interface Finished {
  succeeded: number;
  failed: number;
  cancelled: boolean;
  elapsedSecs: number;
  /** Total size of the merged files before and after */
  bytesIn?: number;
  bytesOut?: number;
}

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  mkvmergeInfo: () => invoke<{ path: string; version: string }>("mkvmerge_info"),
  openPath: (path: string) => invoke<Opened>("open_path", { path }),
  planBatch: (files: string[], choices: TrackChoice[], options: BatchOptions) =>
    invoke<PlanView>("plan_batch", { files, choices, options }),
  startBatch: (files: string[], choices: TrackChoice[], options: BatchOptions) =>
    invoke<number>("start_batch", { files, choices, options }),
  readFolder: (path: string) => invoke<FolderContent>("read_folder", { path }),
  planFolder: (items: FileChoices[], options: BatchOptions) => invoke<PlanView>("plan_folder", { items, options }),
  startFolder: (items: FileChoices[], options: BatchOptions) => invoke<number>("start_folder", { items, options }),
  scanExternal: (path: string) => invoke<Pairing>("scan_external", { path }),
  planExtract: (request: MergeRequest, options: BatchOptions) => invoke<PlanView>("plan_extract", { request, options }),
  startExtract: (request: MergeRequest, options: BatchOptions) => invoke<number>("start_extract", { request, options }),
  readFile: (path: string) => invoke<MediaFile>("read_file", { path }),
  planExternal: (folder: string, choices: ExternalChoice[], own: TrackChoice[], order: string[], options: BatchOptions) =>
    invoke<PlanView>("plan_external", { folder, choices, own, order, options }),
  startExternal: (folder: string, choices: ExternalChoice[], own: TrackChoice[], order: string[], options: BatchOptions) =>
    invoke<number>("start_external", { folder, choices, own, order, options }),
  startQueue: (entries: { request: MergeRequest; options: BatchOptions }[], endAction: EndAction) =>
    invoke<number>("start_queue", { entries, endAction }),
  /** Entries left when the app was closed; `kept` is false when another copy of the app has the queue */
  loadQueue: () => invoke<{ items: SavedEntry[]; kept: boolean }>("load_queue"),
  saveQueue: (items: SavedEntry[]) => invoke<void>("save_queue", { items }),
  /** For each request, how many of its files are not found */
  missingFiles: (requests: MergeRequest[]) => invoke<number[]>("missing_files", { requests }),
  cancelEndAction: () => invoke<void>("cancel_end_action"),
  listLogs: () => invoke<RunLog[]>("list_logs"),
  setUiLanguage: (lang: string) => invoke<void>("set_ui_language", { lang }),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
  openReleasesPage: () => invoke<void>("open_releases_page"),
  /** Downloads the new version, replaces the exe and restarts */
  installUpdate: () => invoke<void>("install_update"),
  storageInfo: () => invoke<{ portable: boolean; folder: string }>("storage_info"),
  /** Settings or queue files that could not be read at startup, and the name they are kept under */
  unreadableFiles: () => invoke<{ what: "settings" | "queue"; kept: string }[]>("unreadable_files"),
  /** Moves settings, queue and logs next to the exe, or back to the user's profile, then restarts */
  setPortable: (on: boolean) => invoke<void>("set_portable", { on }),
  quitApp: () => invoke<void>("quit_app"),
  windowReady: () => invoke<void>("window_ready"),
  clearLogs: () => invoke<void>("clear_logs"),
  openLogsFolder: () => invoke<void>("open_logs_folder"),
  cancelBatch: () => invoke<void>("cancel_batch"),
};

export function formatBytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(0)} MB`;
  return `${Math.max(1, Math.round(n / 1e3))} KB`;
}

/** "1.2 GB saved (−18%)", or how much bigger; null when sizes are unknown */
export function sizeChange(bytesIn = 0, bytesOut = 0): { saved: boolean; amount: string; pct: number } | null {
  if (!bytesIn || !bytesOut) return null;
  const diff = bytesIn - bytesOut;
  return { saved: diff >= 0, amount: formatBytes(Math.abs(diff)), pct: Math.round((Math.abs(diff) / bytesIn) * 100) };
}

/** Subfolder of `path` under `root` ("Season 2"), empty when it is directly in it */
export function subFolder(root: string, path: string): string {
  const dir = parentFolder(path);
  const r = root.replace(/[\\/]+$/, "");
  return dir.length > r.length && dir.toLowerCase().startsWith(r.toLowerCase()) ? dir.slice(r.length + 1) : "";
}

export function formatDuration(secs: number): string {
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = Math.floor(secs % 60);
  return h > 0 ? `${h} h ${String(m).padStart(2, "0")}` : m > 0 ? `${m} min ${String(s).padStart(2, "0")}` : `${s} s`;
}

export const LANGUAGES: [string, string][] = [
  ["und", "Undetermined"], ["fr", "French"], ["fr-FR", "French (France)"], ["fr-CA", "French (Canada)"],
  ["en", "English"], ["en-US", "English (US)"], ["en-GB", "English (UK)"], ["es", "Spanish"], ["es-419", "Spanish (Latin America)"],
  ["de", "German"], ["it", "Italian"], ["pt", "Portuguese"], ["pt-BR", "Portuguese (Brazil)"], ["nl", "Dutch"],
  ["ja", "Japanese"], ["ko", "Korean"], ["zh", "Chinese"], ["ru", "Russian"], ["ar", "Arabic"], ["pl", "Polish"],
];

/** A track as shown in the tables: the choice plus what is displayed about it. */
export interface Row extends TrackChoice {
  codec: string;
  detail: string;
  /** External tracks: a file added to each video, not a track of the file */
  ext?: { key: string; count: number; total: number };
}

const KIND_ORDER: Kind[] = ["video", "audio", "subtitles"];

/** Rows of a file, grouped by type, every track kept. */
export function rowsOf(file: MediaFile): Row[] {
  return KIND_ORDER.flatMap((k) =>
    file.tracks.filter((t) => t.kind === k).map((t) => ({
      id: t.id, kind: t.kind, keep: true, origName: t.name, origLang: t.lang,
      name: t.name, lang: t.lang, default: t.default, forced: t.forced, codec: t.codec, detail: t.detail,
    })),
  );
}

/** What a choice sends to Rust (rows also carry display fields). */
export function toChoices(rows: Row[]): TrackChoice[] {
  return rows.map(({ id, kind, keep, origName, origLang, name, lang, default: d, forced }) => ({
    id, kind, keep, origName, origLang, name, lang, default: d, forced,
  }));
}

export function parentFolder(path: string): string {
  const i = Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/"));
  return i > 0 ? path.slice(0, i) : path;
}
