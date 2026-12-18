<script lang="ts">
  import { t, tm, i18n } from "./i18n.svelte";
  import { optionsText } from "./queue.svelte";
  // Batch: one file sets the tracks to keep, optionally applied to every MKV of its folder.
  import { onMount } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, formatBytes, formatDuration, rowsOf, toChoices, type Opened, type Row, type Settings } from "./api";
  import { run } from "./run.svelte";
  import TrackTable from "./TrackTable.svelte";
  import MergePanel from "./MergePanel.svelte";
  import Tour from "./Tour.svelte";

  let {
    settings = $bindable(),
    active,
  }: { settings: Settings; active: boolean } = $props();

  let opened = $state<Opened | null>(null);
  let rows = $state<Row[]>([]);
  let applyAll = $state(true);
  let loading = $state(false);
  let error = $state("");
  let dropping = $state(false);
  let merge = $state<MergePanel>();
  let rename = $state(false);

  let files = $derived(opened ? (applyAll ? opened.files : [opened.reference.path]) : []);
  let options = $derived({
    outputDir: settings.outputDir,
    replaceOriginals: settings.replaceOriginals,
    useRecycleBin: settings.useRecycleBin,
    renamePattern: rename ? settings.renamePattern : null,
  });
  let busy = $derived(run.running);

  async function load(path: string) {
    loading = true;
    error = "";
    try {
      const o = await api.openPath(path);
      opened = o;
      rows = rowsOf(o.reference);
      merge?.reset();
      settings.lastFolder = o.folder;
    } catch (e) {
      error = tm(String(e));
    } finally {
      loading = false;
    }
  }

  /** Originals were replaced: show the reference file as it is now (or the folder's first file when it was renamed) */
  async function reloadAfterReplace(o: Opened) {
    try {
      await api.readFile(o.reference.path);
      load(o.reference.path);
    } catch {
      load(o.folder);
    }
  }

  function clear() {
    merge?.reset();
    opened = null;
    rows = [];
  }

  async function browse(directory: boolean) {
    const p = await open({
      directory,
      filters: directory ? undefined : [{ name: "MKV", extensions: ["mkv"] }],
      defaultPath: settings.lastFolder || undefined,
    });
    if (typeof p === "string") load(p);
  }

  onMount(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (!active) return;
      if (e.payload.type === "over" || e.payload.type === "enter") dropping = true;
      else if (e.payload.type === "leave") dropping = false;
      else if (e.payload.type === "drop") {
        dropping = false;
        if (e.payload.paths.length && !busy) load(e.payload.paths[0]);
      }
    });
    return () => un.then((u) => u());
  });

  let keptCount = $derived(rows.filter((r) => r.keep).length);

  // First launch: a short tour, the first step before a file is open, the others once one is
  let tourSteps = $derived.by(() => {
    void i18n.lang;
    return opened
      ? [
          { target: "tracks", title: t("The tracks of the file"), text: t("Tick the tracks to keep. Name and language can be changed; drag a track (or use the arrows) to change the order. Default and Forced are the flags players read.") },
          { target: "apply", title: t("The whole folder at once"), text: t("The same tracks are found in every MKV of the folder: by language, else by name, else by number. A file that lacks one is skipped and named before starting.") },
          { target: "replace", title: t("New files or replaced originals"), text: t("By default the new files go to an “output” subfolder and the originals are not touched. Replacing them checks each new file first (same tracks, same duration).") },
          { target: "rename", title: t("Renaming (optional)"), text: t("A pattern such as “Show - S01EXX”: XX becomes each file's episode number.") },
          { target: "actions", title: t("Start"), text: t("Preview command shows what mkvmerge will run, Add to queue keeps this setup for later, Start runs it now. Progress also shows on the taskbar icon.") },
        ]
      : [{ target: "open", title: t("Welcome to MKV Batch"), text: t("Batch takes one MKV as a model: the tracks you keep there are kept in every file of its folder. Open a file to go on with the tour.") }];
  });
  function endTour() {
    settings.tourDone = true;
  }
</script>

<div class="head">
  <h1>{t("Batch")}</h1>
  <span class="d">{t("One file sets the tracks to keep — optionally applied to its whole folder")}</span>
  <span style="flex: 1"></span>
  <span class="opens" data-tour="open">
    <button class="btn pri" onclick={() => browse(false)} disabled={busy}>{t("Open file…")}</button>
    <button class="btn" onclick={() => browse(true)} disabled={busy}>{t("Open folder…")}</button>
  </span>
  {#if opened}<button class="btn danger" onclick={clear} disabled={busy}>{t("Clear")}</button>{/if}
</div>

{#if error}
  <div class="msg err" role="alert">{error}<button class="lnk" onclick={() => (error = "")}>{t("Dismiss")}</button></div>
{/if}

{#if !opened}
  <div class="drop" class:over={dropping}>
    <svg width="56" height="56" viewBox="0 0 24 24" fill="none" stroke="var(--acc)" stroke-width="1.4" aria-hidden="true"><path d="M12 15V4M7.5 8.5L12 4l4.5 4.5"></path><path d="M4 15v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3"></path></svg>
    <div style="font-size: 20px; font-weight: 600">{loading ? t("Reading…") : t("Drop an MKV file or a folder here")}</div>
    <div style="color: var(--tx2); font-size: 14px">{t("or")} <button class="lnk" onclick={() => browse(false)}>{t("browse for a file")}</button></div>
    {#if settings.lastFolder}
      <div class="recent">
        <div class="cap">{t("Last folder")}</div>
        <button class="btn" onclick={() => load(settings.lastFolder)}>{settings.lastFolder}</button>
      </div>
    {/if}
  </div>
{:else}
  <div class="fileinfo">
    <span class="badge vid">MKV</span>
    <span style="font-weight: 600; font-size: 15px">{opened.reference.name}</span>
    <span class="pill">{formatDuration(opened.reference.durationMs / 1000)}</span>
    <span class="pill">{formatBytes(opened.reference.size)}</span>
    {#if opened.reference.chapters}<span class="pill">{t("chapters kept")}</span>{/if}
    {#if opened.reference.attachments}<span class="pill">{t("{n} attachment(s) kept", { n: opened.reference.attachments })}</span>{/if}
    <span class="d">{opened.folder} · {t("{n} MKV file(s)", { n: opened.files.length })}</span>
  </div>

  <!-- Scrolls on its own so the window does not -->
  <div class="card table" data-tour="tracks">
    <TrackTable bind:rows onchange={() => merge?.invalidate()} disabled={busy} />
  </div>

  {#snippet applyOption()}
    <div class="card opt" data-tour="apply">
      <button class="tog" class:on={applyAll} aria-label={t("Apply to the whole folder")} disabled={busy}
        onclick={() => { applyAll = !applyAll; merge?.invalidate(); }}><span></span></button>
      <div>
        <div class="t">{t("Apply to the whole folder")}</div>
        <div class="od">{t("{n} MKV file(s) — tracks found again by language, else by name", { n: opened!.files.length })}</div>
      </div>
    </div>
  {/snippet}

  <MergePanel
    bind:this={merge}
    bind:settings
    bind:rename
    owner="batch"
    onfinish={(f) => { if (options.replaceOriginals && f.succeeded && !f.failed && opened) reloadAfterReplace(opened); }}
    fileCount={files.length}
    trackSummary={t("{n} of {total} tracks", { n: keptCount, total: rows.length })}
    canStart={keptCount > 0}
    getPlan={() => api.planBatch(files, toChoices(rows), options)}
    start={() => api.startBatch(files, toChoices(rows), options)}
    extraOption={applyOption}
    queueItem={() => ({
      source: "Batch",
      title: `${opened!.folder} (${t("{n} file(s)", { n: files.length })})`,
      detail: `${t("{n} of {total} tracks kept", { n: keptCount, total: rows.length })} · ${optionsText(settings, rename)}`,
      request: { kind: "same", files, choices: toChoices(rows) },
      options,
    })}
  />
{/if}

{#if active && !settings.tourDone && !loading}
  <Tour steps={tourSteps} waiting={opened ? "" : t("Open a file to go on")} onfinish={endTour} onskip={endTour} />
{/if}

<style>
  .opens { display: flex; gap: 12px; }
  .head { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; flex-shrink: 0; }
  h1 { margin: 0; font-size: 24px; font-weight: 600; }
  .d { color: var(--tx3); font-size: 13px; }
  .t { font-weight: 600; font-size: 14px; }
  .msg { padding: 8px 12px; border-radius: 8px; font-size: 13px; display: flex; gap: 12px; align-items: center; justify-content: space-between; flex-shrink: 0; }
  .msg.err { border: 1px solid var(--err); color: var(--err); }
  .drop { flex: 1; min-height: 300px; border: 2px dashed var(--line); border-radius: 14px; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px; background: var(--card); }
  .drop.over { border-color: var(--acc); }
  .recent { margin-top: 18px; display: flex; flex-direction: column; align-items: center; gap: 8px; }
  .cap { font-size: 12px; color: var(--tx3); text-transform: uppercase; letter-spacing: 0.06em; }
  .fileinfo { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; flex-shrink: 0; }
  .table { flex: 1 1 0; min-height: 170px; overflow: auto; }
  .opt { padding: 12px 14px; display: flex; gap: 12px; align-items: flex-start; }
  .od { margin-top: 3px; color: var(--tx2); font-size: 12px; }
</style>
