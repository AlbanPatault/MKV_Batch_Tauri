<script lang="ts">
  import { t, tm } from "./i18n.svelte";
  // Queue: merges prepared on the other pages, run one after another, then optionally sleep or shut down.
  import { formatDuration } from "./api";
  import { run, stopRun } from "./run.svelte";
  import { queue, startQueue, cancelEnd, checkMissing, type QueueItem } from "./queue.svelte";
  import { ui } from "./ui.svelte";
  import { untrack } from "svelte";

  let error = $state("");

  let mine = $derived(run.owner === "queue");
  let busy = $derived(run.running);
  let waiting = $derived(queue.items.filter((i) => i.state === "waiting").length);
  let finished = $derived(queue.items.filter((i) => i.state !== "waiting" && i.state !== "running").length);
  let current = $derived(queue.items.find((i) => i.state === "running"));
  let position = $derived(current ? queue.runIds.indexOf(current.id) + 1 : 0);
  let inRun = $derived(queue.runIds.length);

  // Entries may be days old: look for their files each time the page is opened, and after a run
  $effect(() => {
    if (ui.page === "queue" && queue.kept !== null && !run.running) untrack(checkMissing);
  });

  async function start() {
    error = "";
    try {
      await startQueue();
    } catch (e) {
      error = tm(String(e));
    }
  }

  function move(item: QueueItem, dir: -1 | 1) {
    const a = queue.items;
    const i = a.indexOf(item);
    const j = i + dir;
    if (j < 0 || j >= a.length) return;
    [a[i], a[j]] = [a[j], a[i]];
  }

  // Entries of the run in progress are already sent to Rust: they cannot be moved or removed until it ends
  const locked = (item: QueueItem) => item.state === "running" || (mine && busy && queue.runIds.includes(item.id));
  const remove = (item: QueueItem) => (queue.items = queue.items.filter((i) => i !== item));
  const clearFinished = () => (queue.items = queue.items.filter((i) => i.state === "waiting" || i.state === "running"));

  function stateText(i: QueueItem): string {
    switch (i.state) {
      case "waiting": return queue.missing[i.id] ? t("waiting · {n} not found", { n: queue.missing[i.id] }) : t("waiting");
      case "running": return t("running…");
      case "cancelled": return t("stopped");
      case "failed": return i.message ? tm(i.message) : t("{n} merged, {f} failed", { n: i.succeeded, f: i.failed });
      case "done": return i.skipped ? t("{n} merged, {s} skipped", { n: i.succeeded, s: i.skipped }) : t("{n} merged", { n: i.succeeded });
    }
  }
  const stateColor = (i: QueueItem) =>
    i.state === "done" ? "var(--ok)" : i.state === "failed" ? "var(--err)" : i.state === "running" ? "var(--acc)" :
    (i.state === "waiting" && queue.missing[i.id]) || (i.state === "cancelled" && i.message) ? "var(--warn)" : "var(--tx3)";
  const stateTitle = (i: QueueItem) =>
    i.state === "waiting" && queue.missing[i.id] ? t("Files or folder moved, deleted, or on a drive that is not connected. They will be skipped.") : tm(i.message);
  const ACTION_TEXT = { nothing: "", sleep: "Going to sleep in {n} s — the queue is finished", shutdown: "Shutting down in {n} s — the queue is finished" };
</script>

<div class="head">
  <h1>{t("Queue")}</h1>
  <span class="d">{t("Merges prepared on the other pages, run one after another. Kept when the app is closed, never started by themselves.")}</span>
  <span style="flex: 1"></span>
  {#if finished}<button class="btn" onclick={clearFinished} disabled={busy}>{t("Clear finished")}</button>{/if}
  {#if queue.items.length}<button class="btn danger" onclick={() => (queue.items = [])} disabled={busy}>{t("Clear all")}</button>{/if}
</div>

{#if queue.countdown}
  <div class="alert" role="alert">
    <span class="t" style="flex: 1">{t(ACTION_TEXT[queue.countdown.action], { n: queue.countdown.secs })}</span>
    <button class="btn pri" onclick={cancelEnd}>{t("Cancel")}</button>
  </div>
{/if}
{#if queue.endError}
  <div class="msg err" role="alert">{t("Could not sleep or shut down: {error}", { error: queue.endError })}<button class="lnk" onclick={() => (queue.endError = "")}>{t("Dismiss")}</button></div>
{/if}
{#if queue.kept === false}
  <div class="msg warn" role="status">{t("Another MKV Batch is open and has the queue: the entries added here are lost when this one is closed.")}</div>
{/if}
{#if queue.saveError}
  <div class="msg err" role="alert">{t("The queue could not be saved: {error}", { error: queue.saveError })}</div>
{/if}
{#if error}
  <div class="msg err" role="alert">{error}<button class="lnk" onclick={() => (error = "")}>{t("Dismiss")}</button></div>
{/if}

{#if !queue.items.length}
  <div class="card empty">
    <div class="t">{t("Nothing queued")}</div>
    <div class="d">{t("Set up a merge on")} <button class="lnk" onclick={() => (ui.page = "batch")}>{t("Batch")}</button>,
      <button class="lnk" onclick={() => (ui.page = "folder")}>{t("Folder")}</button> {t("or")}
      <button class="lnk" onclick={() => (ui.page = "external")}>{t("External tracks")}</button>{t(", then press “Add to queue”.")}
      {t("Each entry is checked again when its turn comes, with the disk space left at that point.")}</div>
  </div>
  <span style="flex: 1"></span>
{:else}
  <div class="card list">
    {#each queue.items as item, n (item.id)}
      <div class="qrow" class:active={item.state === "running"}>
        <span class="num">{n + 1}</span>
        <span class="pill">{t(item.source)}</span>
        <div class="txt">
          <div class="qt" title={item.title}>{item.title}</div>
          <div class="d ell" title={item.detail}>{item.detail}</div>
          {#if item.state === "cancelled" && item.message}<div class="d why">{tm(item.message)}</div>{/if}
        </div>
        <span class="st" style="color: {stateColor(item)}" title={stateTitle(item)}>{stateText(item)}</span>
        <span class="tools">
          <button class="mv" aria-label={t("Move up")} disabled={item.state !== "waiting" || locked(item)} onclick={() => move(item, -1)}>▲</button>
          <button class="mv" aria-label={t("Move down")} disabled={item.state !== "waiting" || locked(item)} onclick={() => move(item, 1)}>▼</button>
          <button class="mv" aria-label={t("Remove")} disabled={locked(item)} onclick={() => remove(item)}>✕</button>
        </span>
      </div>
    {/each}
  </div>
{/if}

{#if mine && run.running}
  <div class="card prog" aria-live="polite">
    <div class="row">
      <span class="t">{t("Entry {n} of {total}", { n: position, total: inRun })}</span>
      <span class="d ell" style="flex: 1">{current?.title ?? ""}</span>
    </div>
    {#if run.progress}
      {@const p = run.progress}
      <div class="row">
        <span class="d ell" style="flex: 1">{t("File {n} of {total}", { n: p.index + 1, total: p.total })} · {p.file} · {p.filePct}%</span>
        <span class="d">{p.etaSecs !== null ? t("entry: about {time} left", { time: formatDuration(p.etaSecs) }) : ""}</span>
      </div>
      <div class="bar"><div style="width: {p.overallPermille / 10}%"></div></div>
    {/if}
  </div>
{:else if mine && run.finished}
  <div class="card prog">
    <span class="t" style="color: {run.finished.failed ? 'var(--warn)' : 'var(--ok)'}">
      {run.finished.cancelled ? t("Queue stopped") : t("Queue finished")}: {t("{n} file(s) merged", { n: run.finished.succeeded })}{run.finished.failed ? `, ${t("{n} failed", { n: run.finished.failed })}` : ""}, {t("in {time}", { time: formatDuration(run.finished.elapsedSecs) })}
    </span>
  </div>
{/if}

<div class="actions">
  <span class="d">{t("When the queue ends")}</span>
  <span class="seg">
    <button class:on={queue.endAction === "nothing"} disabled={busy} onclick={() => (queue.endAction = "nothing")}>{t("Do nothing")}</button>
    <button class:on={queue.endAction === "sleep"} disabled={busy} onclick={() => (queue.endAction = "sleep")}>{t("Sleep")}</button>
    <button class:on={queue.endAction === "shutdown"} disabled={busy} onclick={() => (queue.endAction = "shutdown")}>{t("Shut down")}</button>
  </span>
  {#if queue.endAction !== "nothing"}<span class="d">{t("after a 60 s countdown you can cancel; not if the queue is stopped")}</span>{/if}
  <span style="flex: 1"></span>
  <span class="d">{t("{n} waiting", { n: waiting })}</span>
  {#if busy && mine}
    <button class="btn danger" onclick={stopRun}>{t("Stop")}</button>
  {:else}
    <button class="btn pri" onclick={start} disabled={busy || !waiting} title={busy ? t("Another merge is running") : ""}>{t("Start queue")}</button>
  {/if}
</div>

<style>
  .head { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; flex-shrink: 0; }
  h1 { margin: 0; font-size: 24px; font-weight: 600; }
  .d { color: var(--tx3); font-size: 13px; }
  .why { color: var(--warn); }
  .t { font-weight: 600; font-size: 14px; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .msg { padding: 8px 12px; border-radius: 8px; font-size: 13px; display: flex; gap: 12px; align-items: center; justify-content: space-between; flex-shrink: 0; }
  .msg.warn { border: 1px solid var(--warn); color: var(--warn); }
  .msg.err { border: 1px solid var(--err); color: var(--err); }
  .alert { display: flex; align-items: center; gap: 12px; padding: 12px 14px; border-radius: 10px; border: 1px solid var(--warn); background: var(--card); flex-shrink: 0; }
  .empty { padding: 24px; display: flex; flex-direction: column; gap: 8px; line-height: 1.6; }
  .list { flex: 1 1 0; min-height: 170px; overflow: auto; }
  .qrow { display: grid; grid-template-columns: 24px 76px minmax(0, 1fr) minmax(120px, auto) 70px; gap: 10px; align-items: center; padding: 8px 14px; border-bottom: 1px solid var(--line); }
  .qrow.active { background: var(--card2); box-shadow: inset 3px 0 0 var(--acc); }
  .num { color: var(--tx3); font-size: 13px; text-align: right; }
  .txt { min-width: 0; }
  .qt { font-weight: 600; font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .st { font-size: 13px; text-align: right; max-width: 280px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tools { display: flex; gap: 2px; justify-content: flex-end; }
  .mv { width: 22px; height: 24px; border: 0; background: transparent; cursor: pointer; color: var(--tx3); padding: 0; font-size: 12px; }
  .mv:hover:not(:disabled) { color: var(--tx); }
  .mv:disabled { opacity: 0.3; cursor: default; }
  .prog { padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; flex-shrink: 0; }
  .row { display: flex; align-items: center; gap: 12px; }
  .actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; flex-shrink: 0; }
  .seg button:disabled { opacity: 0.5; cursor: default; }
</style>
