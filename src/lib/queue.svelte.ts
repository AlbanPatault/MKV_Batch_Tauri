// The queue: merges prepared on Batch, Folder or External tracks, run one after another.
import { listen } from "@tauri-apps/api/event";
import { api, type BatchOptions, type EndAction, type MergeRequest, type QueueEntryState } from "./api";
import { startRun } from "./run.svelte";
import { t } from "./i18n.svelte";
import type { Settings } from "./api";

/** Short description of where and how files are written, for queue entries */
export function optionsText(s: Settings, rename: boolean): string {
  const where = s.replaceOriginals ? t("replaces originals") : s.outputDir ? t("to {folder}", { folder: s.outputDir }) : t("output subfolder");
  return [where, rename ? t("renamed “{pattern}”", { pattern: s.renamePattern }) : ""].filter(Boolean).join(" · ");
}

export interface QueueItem {
  id: number;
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

export const queue = $state({
  items: [] as QueueItem[],
  endAction: "nothing" as EndAction,
  /** Countdown before sleep or shutdown, once the queue is over */
  countdown: null as { action: EndAction; secs: number } | null,
  endError: "",
  /** Ids of the entries in the current or last run, in order */
  runIds: [] as number[],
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
