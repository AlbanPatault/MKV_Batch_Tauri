// The queue: merges prepared on Batch, Folder or External tracks, run one after another.
import { listen } from "@tauri-apps/api/event";
import { api, type EndAction, type QueueEntryState, type SavedEntry } from "./api";
import { startRun } from "./run.svelte";
import { t } from "./i18n.svelte";
import type { Settings } from "./api";

/** Short description of where and how files are written, for queue entries */
export function optionsText(s: Settings, rename: boolean): string {
  const where = s.replaceOriginals ? t("replaces originals") : s.outputDir ? t("to {folder}", { folder: s.outputDir }) : t("output subfolder");
  return [where, rename ? t("renamed “{pattern}”", { pattern: s.renamePattern }) : ""].filter(Boolean).join(" · ");
}

export interface QueueItem extends SavedEntry {
  id: number;
}

export const queue = $state({
  items: [] as QueueItem[],
  endAction: "nothing" as EndAction,
  /** Countdown before sleep or shutdown, once the queue is over */
  countdown: null as { action: EndAction; secs: number } | null,
  endError: "",
  /** Ids of the entries in the current or last run, in order */
  runIds: [] as number[],
  /** null until the entries of last time are read; false when another copy of the app has the queue */
  kept: null as boolean | null,
  saveError: "",
  /** Files not found, by entry id */
  missing: {} as Record<number, number>,
});

let nextId = 1;
/** Queue index sent to Rust → item, for the entries of the current run */
let running: QueueItem[] = [];
let timer: ReturnType<typeof setInterval> | undefined;

export function addToQueue(item: Pick<QueueItem, "source" | "title" | "detail" | "request" | "options">) {
  // The page keeps changing after this: the entry keeps the choices as they are now
  queue.items.push({
    ...$state.snapshot(item) as typeof item,
    id: nextId++, state: "waiting", message: "", succeeded: 0, failed: 0, skipped: 0,
  });
}

/** Brings back the entries of last time. Nothing starts by itself: that is up to the user. */
let loading = false;
export async function loadQueue() {
  // Once: read twice, the entries would be doubled
  if (loading) return;
  loading = true;
  try {
    const saved = await api.loadQueue();
    // Entries added meanwhile come after
    queue.items.unshift(...saved.items.map((i) => ({ ...i, id: nextId++ })));
    queue.kept = saved.kept;
  } catch (e) {
    queue.saveError = String(e);
  }
}

let toSave: SavedEntry[] | null = null;
let saving = false;
/** To run in an effect: saves the entries each time one changes, one save after the other */
export function keepQueue() {
  const items = $state.snapshot(queue.items).map(({ id: _, ...entry }) => entry);
  if (!queue.kept) return;
  toSave = items;
  if (!saving) save();
}
async function save() {
  saving = true;
  // The state is not to be changed inside the effect
  await Promise.resolve();
  while (toSave) {
    const items = toSave;
    toSave = null;
    try {
      await api.saveQueue(items);
      queue.saveError = "";
    } catch (e) {
      queue.saveError = String(e);
    }
  }
  saving = false;
}

/** Counts the files of the waiting entries that are not found (moved, drive unplugged…) */
export async function checkMissing() {
  const waiting = queue.items.filter((i) => i.state === "waiting");
  if (!waiting.length) return;
  const counts = await api.missingFiles(waiting.map((i) => $state.snapshot(i.request))).catch(() => []);
  queue.missing = Object.fromEntries(counts.map((n, i) => [waiting[i].id, n]));
}

export async function startQueue() {
  running = queue.items.filter((i) => i.state === "waiting");
  if (!running.length) return;
  queue.runIds = running.map((i) => i.id);
  const entries = running.map((i) => ({ request: $state.snapshot(i.request), options: $state.snapshot(i.options) }));
  await startRun("queue", () => api.startQueue(entries, queue.endAction));
}

export function cancelEnd() {
  api.cancelEndAction();
  clearInterval(timer);
  queue.countdown = null;
}

let listening = false;
export function listenToQueue() {
  if (listening) return;
  listening = true;
  listen<QueueEntryState>("queue-entry", (e) => {
    const item = running[e.payload.index];
    if (!item) return;
    const { state, message, succeeded, failed, skipped } = e.payload;
    Object.assign(item, { state, message, succeeded, failed, skipped });
  });
  listen<[EndAction, number]>("end-action", (e) => {
    const [action, secs] = e.payload;
    queue.countdown = { action, secs };
    clearInterval(timer);
    timer = setInterval(() => {
      if (!queue.countdown) return clearInterval(timer);
      queue.countdown.secs = Math.max(0, queue.countdown.secs - 1);
    }, 1000);
  });
  listen<string>("end-action-error", (e) => (queue.endError = e.payload));
}
