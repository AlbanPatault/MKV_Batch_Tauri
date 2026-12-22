// Browser-only preview (npm run dev, opened outside Tauri): fakes the Rust commands with sample data so the
// layout can be checked in a normal browser. Never loaded in the Tauri app or in a build.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import type { SavedEntry, BatchOptions, ExternalChoice, FileChoices, MediaFile, MergeRequest, Pairing, Settings, TrackChoice } from "./api";

const folder = "D:\\Series\\Northwind S02";
const files = Array.from({ length: 8 }, (_, i) => `${folder}\\Northwind.S02E0${i + 1}.2160p.UHD.BluRay.x265.mkv`);
const reference: MediaFile = {
  path: files[0], name: files[0].split("\\").pop()!, size: 16.4e9, durationMs: 3_412_000, title: "Northwind.S02E01.2160p-GROUP",
  chapters: 12, attachments: 0,
  tracks: [
    { id: 0, kind: "video", codec: "HEVC/H.265", detail: "3840x2160", name: "", lang: "und", default: true, forced: false, bytes: 14.1e9 },
    { id: 1, kind: "audio", codec: "E-AC-3", detail: "5.1 · 640 kb/s", name: "VFF : E-AC3 5.1", lang: "fr-FR", default: true, forced: false, bytes: 0.3e9 },
    { id: 2, kind: "audio", codec: "E-AC-3", detail: "5.1 · 640 kb/s", name: "VFQ : E-AC3 5.1", lang: "fr-CA", default: false, forced: false, bytes: 0.3e9 },
    { id: 3, kind: "audio", codec: "TrueHD Atmos", detail: "7.1 · 4200 kb/s", name: "VO : TrueHD Atmos 7.1", lang: "en", default: false, forced: false, bytes: 2.0e9 },
    { id: 4, kind: "subtitles", codec: "SubRip/SRT", detail: "", name: "FR Forced : SRT", lang: "fr", default: true, forced: true, bytes: 4e3 },
    { id: 5, kind: "subtitles", codec: "SubRip/SRT", detail: "", name: "FR Full : SRT", lang: "fr", default: false, forced: false, bytes: 60e3 },
    { id: 6, kind: "subtitles", codec: "HDMV PGS", detail: "", name: "ENG Full : PGS", lang: "en", default: false, forced: false, bytes: 1.7e9 },
    { id: 7, kind: "subtitles", codec: "SubRip/SRT", detail: "", name: "ENG SDH : SRT", lang: "en", default: false, forced: false, bytes: 60e3 },
    { id: 8, kind: "subtitles", codec: "SubRip/SRT", detail: "", name: "ES : SRT", lang: "es", default: false, forced: false, bytes: 60e3 },
    { id: 9, kind: "subtitles", codec: "SubRip/SRT", detail: "", name: "DE : SRT", lang: "de", default: false, forced: false, bytes: 60e3 },
  ],
};
const CODEC_IDS = ["V_MPEGH/ISO/HEVC", "A_EAC3", "A_EAC3", "A_TRUEHD", "S_TEXT/UTF8", "S_TEXT/UTF8", "S_HDMV/PGS", "S_TEXT/UTF8", "S_TEXT/UTF8", "S_TEXT/UTF8"];
reference.tracks.forEach((t, i) => (t.codecId = CODEC_IDS[i]));
reference.attachmentList = ["Arial Rounded.ttf", "Gotham Book.otf", "cover.jpg"].map((name, i) => ({ id: i + 1, name, size: 180e3 + i * 40e3, mime: name.endsWith("jpg") ? "image/jpeg" : "font/ttf" }));
reference.attachments = 3;

function planExtract(r: MergeRequest, o: BatchOptions) {
  const list = r.kind === "extractSame" ? r.files : r.kind === "extractEach" ? r.items.map((i) => i.path) : [];
  const out = o.outputDir || `${folder}\\extract`;
  const rows = list.map((f, i) => ({ name: f.split("\\").pop()!, found: [], outputName: out, problem: r.kind === "extractSame" && i === 5 ? "missing: FR Forced : SRT" : null }));
  const ready = rows.filter((x) => !x.problem);
  const stem = list[0]?.split("\\").pop()!.replace(/\.mkv$/, "") ?? "";
  return {
    jobs: ready.map((x) => ({ input: x.name, output: out })), columns: [], rows, errors: [], unreadable: [],
    disk: [{ folder: out, needed: ready.length * 0.3e9, free: 120e9, ok: true, known: true }],
    command: `"C:\\Program Files\\MKVToolNix\\mkvextract.exe" "${list[0]}" tracks 4:"${out}\\${stem}.fr.forced.srt" chapters "${out}\\${stem}.chapters.xml"`,
  };
}

let settings: Settings = {
  mkvmergePath: "", lastFolder: folder, outputDir: "", replaceOriginals: false, useRecycleBin: true, notify: true,
  theme: "dark", language: "auto", checkUpdates: true, lastUpdateCheck: 0, tourDone: false, subfolders: false, renamePattern: "Northwind - S02EXX",
};

function plan(list: string[], choices: TrackChoice[], o: BatchOptions) {
  const kept = choices.filter((c) => c.keep);
  const columns = kept.map((c) => (c.kind === "video" ? "Video" : c.name || c.lang));
  const rows = list.map((f, i) => {
    const name = f.split("\\").pop()!;
    const found = kept.map((c) => !(i === 5 && c.name === "FR Forced : SRT"));
    const ep = String(i + 1).padStart(2, "0");
    return {
      name, found,
      outputName: o.renamePattern ? `${o.renamePattern.replace(/X{2,}/, ep)}.mkv` : name,
      problem: found.every(Boolean) ? null : "missing: FR Forced : SRT",
    };
  });
  const each = kept.reduce((s, c) => s + (reference.tracks.find((t) => t.id === c.id)?.bytes ?? 0), 0);
  const ready = rows.filter((r) => !r.problem);
  const needed = o.replaceOriginals && !o.useRecycleBin ? each : each * ready.length;
  const args = kept.flatMap((c) => [`--language ${c.id}:${c.lang}`, `--track-name "${c.id}:${c.name}"`, `--default-track-flag ${c.id}:${c.default ? "yes" : "no"}`]);
  return {
    jobs: ready.map((r) => ({ input: r.name, output: r.outputName })), columns, rows, errors: [], unreadable: [],
    disk: [{ folder: o.replaceOriginals ? folder : `${folder}\\output`, needed, free: 120e9, ok: needed <= 120e9, known: true }],
    command: `"C:\\Program Files\\MKVToolNix\\mkvmerge.exe" --output "${folder}\\output\\${rows[0].outputName}" ${args.join(" ")} --track-order ${kept.map((c) => `0:${c.id}`).join(",")} "${files[0]}"`,
  };
}

// Folder page: E06 lacks the forced subtitles, so it differs from the others
const folderFiles: MediaFile[] = files.map((path, i) => ({
  ...reference, path, name: path.split("\\").pop()!,
  tracks: i === 5 ? reference.tracks.filter((t) => t.id !== 4) : reference.tracks,
}));

function planFolder(items: FileChoices[], o: BatchOptions) {
  const rows = items.map((it, i) => {
    const name = it.path.split("\\").pop()!;
    const kept = it.choices.filter((c) => c.keep).length;
    return {
      name, found: [],
      outputName: o.renamePattern ? `${o.renamePattern.replace(/X{2,}/, String(i + 1).padStart(2, "0"))}.mkv` : name,
      problem: kept ? null : "no track kept",
    };
  });
  const ready = rows.filter((r) => !r.problem);
  return {
    jobs: ready.map((r) => ({ input: r.name, output: `${folder}\\output\\${r.outputName}` })), columns: [], rows, errors: [], unreadable: [],
    disk: [{ folder: `${folder}\\output`, needed: ready.length * 14e9, free: 320e9, ok: true, known: true }],
    command: `"C:\\Program Files\\MKVToolNix\\mkvmerge.exe" --output "${folder}\\output\\${rows[0].outputName}" … "${items[0].path}"`,
  };
}

// External tracks: FR and ENG subtitles plus a French AC3 for most episodes; Ep07 lacks the English file,
// Ep08 has nothing, and one subtitle matches no video
const extFolder = "E:\\Anime\\Season 3";
const pairing: Pairing = {
  folder: extFolder,
  videos: Array.from({ length: 8 }, (_, i) => {
    const n = `Ep0${i + 1}`;
    const files: [string, string][] = i === 7 ? [] : [["ac3", `${extFolder}\\${n}.ac3`], ["fr.srt", `${extFolder}\\${n}.fr.srt`], ["en.srt", `${extFolder}\\${n}.en.srt`]];
    if (i === 6) files.pop();
    if (i === 0) files.push(["fr.forced.srt", `${extFolder}\\${n}.fr.forced.srt`]);
    return { path: `${extFolder}\\${n}.mkv`, name: `${n}.mkv`, files };
  }),
  groups: [
    { key: "ac3", kind: "audio", lang: "und", forced: false, name: "AC3", count: 7 },
    { key: "fr.srt", kind: "subtitles", lang: "fr", forced: false, name: "FR Full : SRT", count: 7 },
    { key: "en.srt", kind: "subtitles", lang: "en", forced: false, name: "ENG Full : SRT", count: 6 },
    { key: "fr.forced.srt", kind: "subtitles", lang: "fr", forced: true, name: "FR Forced : SRT", count: 1 },
  ],
  orphans: ["Ep10.fr.srt"],
};

function planExternal(choices: ExternalChoice[], o: BatchOptions) {
  const kept = choices.filter((c) => c.keep);
  const rows = pairing.videos.map((v) => {
    const found = kept.map((c) => v.files.some(([k]) => k === c.key));
    const missing = kept.filter((_, i) => !found[i]).map((c) => c.name);
    return { name: v.name, found, outputName: v.name, problem: missing.length ? `missing: ${missing.join(", ")}` : null };
  });
  const ready = rows.filter((r) => !r.problem);
  return {
    jobs: ready.map((r) => ({ input: r.name, output: `${extFolder}\\output\\${r.name}` })), columns: kept.map((c) => c.name), rows,
    errors: kept.length ? [] : ["no external track is kept"], unreadable: [],
    disk: [{ folder: `${extFolder}\\output`, needed: ready.length * 1.4e9, free: 220e9, ok: true, known: true }],
    command: `"C:\\Program Files\\MKVToolNix\\mkvmerge.exe" --output "${extFolder}\\output\\Ep01.mkv" "${extFolder}\\Ep01.mkv" ${kept.map((c) => `--language 0:${c.lang} --track-name "0:${c.name}" "${extFolder}\\Ep01.${c.key}"`).join(" ")}`,
  };
}

let timer: ReturnType<typeof setInterval> | undefined;

const MKV = "C:\\Program Files\\MKVToolNix\\mkvmerge.exe";
const fileLog = (i: number, ok: boolean, message: string, warnings: string[] = []) => ({
  index: i, file: `Northwind.S02E0${i + 1}.2160p.mkv`, output: `D:\\Series\\Northwind S02\\output\\Northwind.S02E0${i + 1}.2160p.mkv`,
  ok, message, warnings, secs: 190 + i * 7,
  command: `"${MKV}" -o "D:\\Series\\Northwind S02\\output\\Northwind.S02E0${i + 1}.2160p.mkv" --audio-tracks 1,3 --subtitle-tracks 4,5 --language 1:fr "D:\\Series\\Northwind S02\\Northwind.S02E0${i + 1}.2160p.mkv"`,
});
let logs = [
  { id: Date.now() - 3600e3, source: "Batch", folder: "D:\\Series\\Northwind S02", options: "output subfolder", mkvmerge: MKV, error: null,
    files: [fileLog(0, true, "done"), fileLog(1, true, "done", ["Track 3: The AC-3 header contains an unexpected frame size; the file may be damaged."]), fileLog(2, false, "new file has 5 tracks instead of 6"), fileLog(3, true, "done")],
    finished: { succeeded: 3, failed: 1, cancelled: false, elapsedSecs: 812 } },
  { id: Date.now() - 86400e3, source: "Queue · External", folder: "E:\\Anime\\Season 3", options: "replace originals (Recycle Bin) · renamed \"Show - S03EXX\"", mkvmerge: MKV,
    error: "not enough space in E:\\Anime\\Season 3", files: [], finished: null },
  { id: Date.now() - 2 * 86400e3, source: "Folder", folder: "D:\\Series\\Northwind S02", options: "output subfolder", mkvmerge: MKV, error: null,
    files: [fileLog(0, true, "done"), fileLog(1, true, "done")], finished: { succeeded: 2, failed: 0, cancelled: false, elapsedSecs: 401 } },
];

// The saved queue lives in the browser tab, so that reloading the page is like restarting the app
function savedQueue(): SavedEntry[] {
  const items = JSON.parse(sessionStorage.getItem("queue") ?? "[]") as SavedEntry[];
  return items.filter((i) => i.state !== "done").map((i) =>
    i.state === "running" ? { ...i, state: "cancelled", message: "the app closed unexpectedly during this entry: its last file may be incomplete" } : i);
}

// Queue: three files per entry; the second entry fails as if the disk were full
function simulateQueue(count: number, endAction: string) {
  let entry = 0, file = 0, pct = 0, t = 0, merged = 0;
  clearInterval(timer);
  emit("queue-entry", { index: 0, state: "running", message: "", succeeded: 0, failed: 0, skipped: 0 });
  timer = setInterval(() => {
    t += 1;
    if (entry === 1) {
      emit("queue-entry", { index: 1, state: "failed", message: "not enough space in D:\\Series\\Northwind S02\\output", succeeded: 0, failed: 0, skipped: 0 });
      entry = 2; file = 0; pct = 0;
      if (entry < count) emit("queue-entry", { index: entry, state: "running", message: "", succeeded: 0, failed: 0, skipped: 0 });
    }
    if (entry >= count) {
      clearInterval(timer);
      emit("merge-finished", { succeeded: merged, failed: 0, cancelled: false, elapsedSecs: t * 4 });
      if (endAction !== "nothing") emit("end-action", [endAction, 60]);
      return;
    }
    pct += 10;
    if (pct > 100) { pct = 0; file++; merged++; }
    if (file >= 3) {
      emit("queue-entry", { index: entry, state: "done", message: "", succeeded: 3, failed: 0, skipped: entry === 0 ? 1 : 0 });
      entry++; file = 0;
      if (entry < count && entry !== 1) emit("queue-entry", { index: entry, state: "running", message: "", succeeded: 0, failed: 0, skipped: 0 });
      return;
    }
    emit("merge-progress", { index: file, total: 3, file: `Ep0${file + 1}.mkv`, filePct: pct, overallPermille: Math.round(((file + pct / 100) / 3) * 1000), elapsedSecs: t * 4, etaSecs: 120 - t });
  }, 120);
  return count;
}

function simulate(jobs: { input: string; output: string }[]) {
  let i = 0, pct = 0, t = 0;
  clearInterval(timer);
  timer = setInterval(() => {
    pct += 5; t += 1;
    if (pct > 100) { emit("merge-file-done", { index: i, file: jobs[i].input, output: `${folder}\\output\\${jobs[i].output.split("\\").pop()}`, ok: true, message: "done", bytesIn: 16.4e9, bytesOut: 12.1e9 }); pct = 0; i++; }
    if (i >= jobs.length) { clearInterval(timer); emit("merge-finished", { succeeded: i, failed: 0, cancelled: false, elapsedSecs: t * 4, bytesIn: i * 16.4e9, bytesOut: i * 12.1e9 }); return; }
    const overall = (i + pct / 100) / jobs.length;
    emit("merge-progress", { index: i, total: jobs.length, file: jobs[i].input, filePct: pct, overallPermille: Math.round(overall * 1000), elapsedSecs: t * 4, etaSecs: Math.round((t * 4 * (1 - overall)) / Math.max(overall, 0.01)) });
  }, 120);
  return jobs.length;
}

mockWindows("main");
mockIPC(
  (cmd, raw) => {
    const a = raw as Record<string, unknown>;
    switch (cmd) {
      case "get_settings": return settings;
      case "save_settings": settings = a.settings as Settings; return null;
      case "mkvmerge_info": return { path: "C:\\Program Files\\MKVToolNix\\mkvmerge.exe", version: "mkvmerge v103.0 ('The Darkness') 64-bit" };
      case "open_path": return new Promise((r) => setTimeout(() => r({ folder, files, reference }), 300));
      case "plan_batch": return plan(a.files as string[], a.choices as TrackChoice[], a.options as BatchOptions);
      case "start_batch": return simulate(plan(a.files as string[], a.choices as TrackChoice[], a.options as BatchOptions).jobs);
      case "read_folder": return new Promise((r) => setTimeout(() => r({ folder, files: folderFiles, unreadable: [] }), 300));
      case "scan_external": return new Promise((r) => setTimeout(() => r(pairing), 300));
      case "plan_extract": return planExtract(a.request as MergeRequest, a.options as BatchOptions);
      case "start_extract": return simulate(planExtract(a.request as MergeRequest, a.options as BatchOptions).jobs);
      case "read_file": return { ...reference, path: a.path as string, name: (a.path as string).split("\\").pop() };
      case "plan_external": return planExternal(a.choices as ExternalChoice[], a.options as BatchOptions);
      case "start_external": return simulate(planExternal(a.choices as ExternalChoice[], a.options as BatchOptions).jobs);
      case "start_queue": return simulateQueue((a.entries as unknown[]).length, a.endAction as string);
      // ?second in the address fakes another copy of the app that has the queue
      case "load_queue": return location.search.includes("second") ? { items: [], kept: false } : { items: savedQueue(), kept: true };
      case "save_queue": sessionStorage.setItem("queue", JSON.stringify(a.items)); return null;
      // ?missing in the address fakes files that are gone
      case "missing_files": return (a.requests as MergeRequest[]).map((_, i) => (location.search.includes("missing") && i === 0 ? 2 : 0));
      case "cancel_end_action": return null;
      case "list_logs": return logs;
      case "set_ui_language": return null;
      // ?update in the address fakes a newer release, to see the banner
      case "check_update": return location.search.includes("update") ? { current: "1.0.0", latest: "1.1.0", newer: true, notes: "" } : { current: "1.0.0", latest: "1.0.0", newer: false, notes: "" };
      case "open_releases_page": return null;
      case "quit_app": return null;
      case "storage_info": return { portable: false, folder: "C:\\Users\\me\\AppData\\Roaming\\app.mkvbatch" };
      // ?unreadable in the address fakes a damaged file, to see the notice
      case "unreadable_files": return location.search.includes("unreadable") ? [{ what: "settings", kept: "C:\\Users\\me\\AppData\\Roaming\\app.mkvbatch\\settings.unreadable.json" }] : [];
      case "set_portable": setTimeout(() => location.reload(), 500); return null;
      case "install_update": setTimeout(() => location.reload(), 1500); return null;
      case "window_ready": return null;
      case "clear_logs": logs = []; return null;
      case "open_logs_folder": return null;
      case "plan_folder": return planFolder(a.items as FileChoices[], a.options as BatchOptions);
      case "start_folder": return simulate(planFolder(a.items as FileChoices[], a.options as BatchOptions).jobs);
      case "cancel_batch": clearInterval(timer); emit("merge-finished", { succeeded: 0, failed: 0, cancelled: true, elapsedSecs: 3 }); return null;
      default: return null;
    }
  },
  { shouldMockEvents: true },
);
