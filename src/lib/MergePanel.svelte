<script lang="ts">
  import { t, tm } from "./i18n.svelte";
  // Everything under the tracks of a merge page: options, renaming, command preview, check grid,
  // disk space alert, progress, and the action bar.
  import type { Snippet } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, formatBytes, formatDuration, parentFolder, sizeChange, type Finished, type PlanView, type Settings } from "./api";
  import { run, startRun, stopRun, type Owner } from "./run.svelte";
  import { addToQueue, queue, type QueueItem } from "./queue.svelte";
  import { ui } from "./ui.svelte";

  let {
    settings = $bindable(),
    rename = $bindable(false),
    owner,
    fileCount,
    trackSummary,
    canStart,
    getPlan,
    start,
    extraOption,
    queueItem,
    extract = false,
    extractDir = $bindable(""),
    onfinish,
  }: {
    settings: Settings;
    /** Renaming is per page and off for each new folder: a pattern belongs to one series */
    rename?: boolean;
    owner: Owner;
    fileCount: number;
    trackSummary: string;
    canStart: boolean;
    getPlan: () => Promise<PlanView>;
    start: () => Promise<number>;
    extraOption?: Snippet;
    /** What "Add to queue" stores: the merge as set up right now */
    queueItem: () => Pick<QueueItem, "source" | "title" | "detail" | "request" | "options">;
    /** Extract page: no replacing or renaming, files go to an "extract" subfolder */
    extract?: boolean;
    /** Extract page's own output folder (merges keep theirs) */
    extractDir?: string;
    /** End of a run started here (after the notice is shown) */
    onfinish?: (f: Finished) => void;
  } = $props();

  let queued = $state(false);
  function enqueue() {
    addToQueue(queueItem());
    queued = true;
    setTimeout(() => (queued = false), 6000);
  }

  let panel = $state<"none" | "command">("none");
  /** Files the run would skip, shown before starting; `ready` = how many would be merged */
  let skipped = $state<{ rows: PlanView["rows"]; ready: number } | null>(null);
  let plan = $state<PlanView | null>(null);
  let planning = $state(false);
  let diskAlert = $state<string | null>(null);
  let error = $state("");

  let mine = $derived(run.owner === owner);
  let busy = $derived(run.running);
  let failed = $derived(mine ? run.results.filter((r) => !r.ok && r.message !== "cancelled") : []);
  let firstOutput = $derived(mine ? run.results.find((r) => r.ok)?.output : undefined);

  // End of a run: a short notice at the bottom that goes away by itself (failures stay listed above the buttons)
  let toast = $state<{ title: string; detail: string; warn: boolean } | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  let lastFinished: unknown = null;
  $effect(() => {
    const f = run.finished;
    if (!f || f === lastFinished || !mine) return;
    lastFinished = f;
    const done = extract ? t("{n} file(s) extracted", { n: f.succeeded }) : t("{n} file(s) merged", { n: f.succeeded });
    const folder = firstOutput ? (extract ? firstOutput : parentFolder(firstOutput)) : "";
    toast = {
      title: `${f.cancelled ? t("Stopped") : t("Finished")}: ${done}${f.failed ? `, ${t("{n} failed", { n: f.failed })}` : ""}`,
      detail: [t("in {time}", { time: formatDuration(f.elapsedSecs) }), savedText(f), folder ? t("Written to {folder}", { folder }) : ""].filter(Boolean).join(" · "),
      warn: f.failed > 0 || f.cancelled,
    };
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = null), 6000);
    onfinish?.(f);
  });

  function savedText(f: Finished): string {
    const c = sizeChange(f.bytesIn, f.bytesOut);
    if (!c) return "";
    return c.saved ? t("{size} saved (−{pct}%)", { size: c.amount, pct: c.pct }) : t("{size} bigger (+{pct}%)", { size: c.amount, pct: c.pct });
  }

  /** Call after any change that alters the result: the preview and check are refreshed. */
  export function invalidate() {
    plan = null;
    diskAlert = null;
    skipped = null;
    if (panel !== "none") refresh();
  }

  /** Call when the page is cleared or loads other files. */
  export function reset() {
    panel = "none";
    plan = null;
    diskAlert = null;
    skipped = null;
    error = "";
    rename = false;
    if (mine && !run.running) {
      run.owner = null;
      run.finished = null;
      run.results = [];
    }
  }

  let token = 0;
  async function refresh() {
    const tk = ++token;
    planning = true;
    try {
      const p = await getPlan();
      if (tk === token) plan = p;
    } catch (e) {
      if (tk === token) error = tm(String(e));
    } finally {
      if (tk === token) planning = false;
    }
  }

  let copied = $state(false);
  async function copyCommand() {
    if (!plan?.command) return;
    try {
      await navigator.clipboard.writeText(plan.command);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch (e) {
      error = t("Could not copy: {error}", { error: String(e) });
    }
  }

  function toggle(which: "command") {
    panel = panel === which ? "none" : which;
    if (panel !== "none" && !plan) refresh();
  }

  async function chooseOutput() {
    const p = await open({ directory: true, defaultPath: (extract ? extractDir : settings.outputDir) || undefined });
    if (typeof p === "string") {
      if (extract) extractDir = p;
      else settings.outputDir = p;
      invalidate();
    }
  }

  async function onStart(confirmed = false) {
    if (busy) {
      if (mine) stopRun();
      return;
    }
    error = "";
    diskAlert = null;
    skipped = null;
    // Everything is checked before anything is written
    let p: PlanView;
    try {
      p = await getPlan();
    } catch (e) {
      error = tm(String(e));
      return;
    }
    plan = p;
    const short = p.disk.find((d) => !d.ok);
    if (short) {
      diskAlert = t("Needs ≈ {need} in {folder}, {free} free.", { need: formatBytes(short.needed), folder: short.folder, free: formatBytes(short.free) });
      return;
    }
    if (p.errors.length) {
      error = p.errors.map(tm).join(" · ");
      return;
    }
    const skip = p.rows.filter((r) => r.problem);
    if (skip.length && (!confirmed || !p.jobs.length)) {
      skipped = { rows: skip, ready: p.jobs.length };
      return;
    }
    try {
      await startRun(owner, start);
    } catch (e) {
      error = tm(String(e));
    }
  }

  let renamePreview = $derived.by(() => {
    if (!rename) return t("names unchanged");
    const m = settings.renamePattern.match(/X{2,}(?!.*X{2,})/);
    if (!m) return t("add XX where the episode number goes");
    const n = (k: number) => settings.renamePattern.replace(/X{2,}(?!.*X{2,})/, String(k).padStart(m[0].length, "0"));
    return `${n(1)}.mkv, ${n(2)}.mkv …`;
  });
</script>

{#if !extract}
<div class="two">
  {@render extraOption?.()}
  <div class="card opt" data-tour="replace">
    <button class="tog" class:on={settings.replaceOriginals} aria-label={t("Replace the originals")} disabled={busy}
      onclick={() => { settings.replaceOriginals = !settings.replaceOriginals; invalidate(); }}><span></span></button>
    <div>
      <div class="t">{t("Replace the originals")}</div>
      <div class="d">
        {settings.replaceOriginals
          ? (settings.useRecycleBin
            ? t("Each new file is checked first (same tracks, same duration); only then the original goes to the Recycle Bin.")
            : t("Each new file is checked first (same tracks, same duration); only then the original is deleted."))
          : t("Off: new files go to an “output” subfolder, originals untouched.")}
      </div>
    </div>
  </div>
</div>

<div class="card renamerow" data-tour="rename">
  <button class="tog" class:on={rename} aria-label={t("Rename the output files")} disabled={busy}
    onclick={() => { rename = !rename; invalidate(); }}><span></span></button>
  <span class="t">{t("Rename files")}</span>
  <input class="nm pattern" bind:value={settings.renamePattern} onchange={invalidate} disabled={!rename || busy}
    aria-label={t("Name pattern, XX = episode number")} title={t("XX = episode number")} />
  <span class="d" title={t("The episode and season numbers are read from each original name: \"Show - SXXEXX\" keeps every season apart")}>{t("XX = episode (S02E05 → 05), SXX = season")}</span>
  <span style="color: var(--acc)">→</span>
  <span class="mono">{renamePreview}</span>
</div>
{/if}

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && panel !== "none") panel = "none"; }} />

{#if panel === "command"}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="overlay" onclick={(e) => { if (e.target === e.currentTarget) panel = "none"; }}>
    <div class="card dlg" role="dialog" aria-modal="true" aria-label={t("mkvmerge command for the first file")}>
      <div class="pt">{extract ? t("mkvextract command for the first file") : t("mkvmerge command for the first file")}{#if planning}<span class="d"> · {t("updating…")}</span>{/if}</div>
      <pre class="mono">{plan?.command || (planning ? "…" : t("No file can be merged with these settings."))}</pre>
      <div class="dlgbar">
        <button class="btn" disabled={!plan?.command} onclick={copyCommand}>{copied ? t("Copied") : t("Copy command")}</button>
        <button class="btn pri" onclick={() => (panel = "none")}>{t("Close")}</button>
      </div>
    </div>
  </div>
{/if}

{#if skipped}
  {@const shown = skipped.rows.slice(0, 4)}
  <div class="msg warn" role="alert">
    <div style="flex: 1; min-width: 0">
      <div>
        {skipped.ready
          ? t("{n} file(s) will be skipped, {m} will be merged:", { n: skipped.rows.length, m: skipped.ready })
          : t("Nothing to merge: every file would be skipped.")}
      </div>
      {#each shown as r}<div class="ell skipline" title="{r.name} — {tm(r.problem ?? '')}">{r.name} — {tm(r.problem ?? "")}</div>{/each}
      {#if skipped.rows.length > shown.length}<div class="skipline">{t("and {n} more", { n: skipped.rows.length - shown.length })}</div>{/if}
    </div>
    {#if skipped.ready}<button class="btn pri" onclick={() => onStart(true)}>{t("Start anyway")}</button>{/if}
    <button class="lnk" onclick={() => (skipped = null)}>{t("Dismiss")}</button>
  </div>
{/if}

{#if error}
  <div class="msg err" role="alert">{error}<button class="lnk" onclick={() => (error = "")}>{t("Dismiss")}</button></div>
{/if}

{#if diskAlert}
  <div class="alert" role="alert">
    <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="var(--err)" stroke-width="1.8" aria-hidden="true"><path d="M12 3l10 18H2z"></path><path d="M12 10v5M12 18v.5"></path></svg>
    <div style="flex: 1">
      <div class="t">{t("Not enough disk space — nothing was started")}</div>
      <div class="d">{diskAlert} {extract ? t("Choose an output folder on another drive, or free up space.") : settings.useRecycleBin ? t("Replace the originals (with the Recycle Bin off in Settings), choose an output folder on another drive, or free up space.") : t("Replace the originals, choose an output folder on another drive, or free up space.")}</div>
    </div>
    <button class="btn" onclick={chooseOutput}>{t("Output folder…")}</button>
    <button class="btn ghost" onclick={() => (diskAlert = null)}>{t("Dismiss")}</button>
  </div>
{/if}

{#if mine && (run.running || failed.length)}
  <div class="card prog" aria-live="polite">
    {#if run.running && run.progress}
      {@const p = run.progress}
      <div class="row">
        <span class="t">{t("File {n} of {total}", { n: p.index + 1, total: p.total })}</span>
        <span class="d ell" style="flex: 1">{p.file} · {p.filePct}%</span>
        <span class="d">{t("{time} elapsed", { time: formatDuration(p.elapsedSecs) })}{p.etaSecs !== null ? ` · ${t("about {time} left", { time: formatDuration(p.etaSecs) })}` : ""}</span>
      </div>
      <div class="bar"><div style="width: {p.overallPermille / 10}%"></div></div>
    {:else if run.running}
      <div class="d">{t("Starting…")}</div>
    {/if}
    {#each failed as f}<div class="msg err">{f.file}: {tm(f.message)}</div>{/each}
  </div>
{/if}

{#if toast}
  <button class="toast" class:warn={toast.warn} aria-live="polite" onclick={() => (toast = null)} title={t("Dismiss")}>
    <span class="tt">{toast.title}</span>
    {#if toast.detail}<span class="td">{toast.detail}</span>{/if}
  </button>
{/if}

<div class="actions" data-tour="actions">
  <button class="btn" onclick={chooseOutput} disabled={busy || (!extract && settings.replaceOriginals)} title={t("Where new files are written")}>
    {t("Output:")} {extract ? extractDir || t("“extract” subfolder") : settings.replaceOriginals ? t("next to the originals") : settings.outputDir || t("“output” subfolder")}
  </button>
  {#if extract ? extractDir : settings.outputDir && !settings.replaceOriginals}<button class="lnk" onclick={() => { if (extract) extractDir = ""; else settings.outputDir = ""; invalidate(); }}>{t("reset")}</button>{/if}
  <span style="flex: 1"></span>
  {#if queued}
    <span class="d" style="color: var(--ok)">{t("Added — {n} waiting", { n: queue.items.filter((i) => i.state === "waiting").length })}</span>
    <button class="lnk" onclick={() => (ui.page = "queue")}>{t("Open Queue")}</button>
  {:else}
    <span class="d">{trackSummary} · {t("{n} file(s)", { n: fileCount })}</span>
  {/if}
  <button class="btn" onclick={() => toggle("command")}>{t("Preview command")}</button>
  <button class="btn" onclick={enqueue} disabled={!canStart} title={t("Run it later, after the other queued merges")}>{t("Add to queue")}</button>
  {#if busy && mine}
    <button class="btn danger" onclick={() => onStart()}>{t("Stop")}</button>
  {:else}
    <button class="btn pri" onclick={() => onStart()} disabled={busy || !canStart} title={busy ? t("Another merge is running") : ""}>{extract ? t("Extract") : t("Start")}</button>
  {/if}
</div>

<style>
  .t { font-weight: 600; font-size: 14px; color: var(--tx); }
  .d { color: var(--tx3); font-size: 13px; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .two { display: grid; grid-template-columns: repeat(auto-fit, minmax(320px, 1fr)); gap: 12px; flex-shrink: 0; }
  .opt { padding: 12px 14px; display: flex; gap: 12px; align-items: flex-start; }
  .opt .d { margin-top: 3px; color: var(--tx2); font-size: 12px; }
  .renamerow { padding: 10px 14px; display: flex; align-items: center; gap: 12px; flex-wrap: wrap; flex-shrink: 0; }
  .pattern { width: 220px; border-color: var(--line); background: var(--card2); }
  .pattern:disabled { opacity: 0.5; }
  .overlay { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.5); display: flex; align-items: center; justify-content: center; z-index: 20; }
  .dlg { width: min(900px, 90vw); max-height: 80vh; padding: 16px 18px; display: flex; flex-direction: column; gap: 10px; }
  .dlg pre { flex: 1 1 auto; overflow: auto; margin: 0; white-space: pre-wrap; word-break: break-all; }
  .dlgbar { display: flex; justify-content: flex-end; gap: 8px; }
  .pt { font-weight: 600; font-size: 13px; }
  pre { margin: 0; white-space: pre-wrap; word-break: break-all; color: var(--tx2); }
  .msg { padding: 8px 12px; border-radius: 8px; font-size: 13px; display: flex; gap: 12px; align-items: center; justify-content: space-between; flex-shrink: 0; }
  .msg.err { border: 1px solid var(--err); color: var(--err); }
  .msg.warn { border: 1px solid var(--warn); color: var(--tx); align-items: flex-start; }
  .skipline { color: var(--tx2); font-size: 12px; margin-top: 3px; }
  .alert { display: flex; align-items: center; gap: 12px; padding: 12px 14px; border-radius: 10px; border: 1px solid var(--err); background: var(--card); flex-shrink: 0; }
  .prog { padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; flex-shrink: 0; }
  .row { display: flex; align-items: center; gap: 12px; }
  .actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; flex-shrink: 0; }
  .toast {
    position: fixed; left: 50%; bottom: 76px; transform: translateX(-50%); z-index: 25; max-width: min(720px, 80vw);
    display: flex; flex-direction: column; gap: 3px; padding: 12px 18px; border-radius: 10px; text-align: left; cursor: pointer;
    background: var(--card); border: 1px solid var(--ok); border-left-width: 4px; color: var(--tx); font: inherit;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.4); animation: rise 0.25s ease-out;
  }
  .toast.warn { border-color: var(--warn); }
  .toast .tt { font-weight: 600; font-size: 14px; color: var(--ok); }
  .toast.warn .tt { color: var(--warn); }
  .toast .td { font-size: 12px; color: var(--tx2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  @keyframes rise { from { opacity: 0; transform: translate(-50%, 12px); } to { opacity: 1; transform: translate(-50%, 0); } }
</style>
