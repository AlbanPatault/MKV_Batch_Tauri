// The merge in progress, shared by every page: only one runs at a time, and its progress must survive
// switching pages.
import { listen } from "@tauri-apps/api/event";
import { api, type FileDone, type Finished, type Progress } from "./api";

export type Owner = "batch" | "folder" | "external" | "extract" | "queue";

export const run = $state({
  owner: null as Owner | null,
  running: false,
  progress: null as Progress | null,
  results: [] as FileDone[],
  finished: null as Finished | null,
});

let listening = false;

export function listenToRuns() {
  if (listening) return;
  listening = true;
  listen<Progress>("merge-progress", (e) => (run.progress = e.payload));
  listen<FileDone>("merge-file-done", (e) => run.results.push(e.payload));
  listen<Finished>("merge-finished", (e) => {
    run.finished = e.payload;
    run.running = false;
  });
}

/** Starts a merge for a page; throws (and resets) when Rust refuses it. */
export async function startRun(owner: Owner, start: () => Promise<number>) {
  run.owner = owner;
  run.running = true;
  run.progress = null;
  run.results = [];
  run.finished = null;
  try {
    await start();
  } catch (e) {
    run.running = false;
    run.owner = null;
    throw e;
  }
}

export function stopRun() {
  api.cancelBatch();
}
