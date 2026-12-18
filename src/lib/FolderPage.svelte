<script lang="ts">
  import { t, tm } from "./i18n.svelte";
  import { optionsText } from "./queue.svelte";
  // Folder: every file of a folder with its own tracks. For files that are similar but not identical,
  // and to look at the results of a run.
  import { onMount } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, formatBytes, formatDuration, rowsOf, subFolder, toChoices, type MediaFile, type Row, type Settings } from "./api";
  import { run } from "./run.svelte";
  import TrackTable from "./TrackTable.svelte";
  import MergePanel from "./MergePanel.svelte";

  let { settings = $bindable(), active }: { settings: Settings; active: boolean } = $props();

  interface Item {
    file: MediaFile;
    rows: Row[];
    open: boolean;
    /** Same tracks (type, codec, language, id) as another file */
    key: string;
  }

  let folder = $state("");
  let items = $state<Item[]>([]);
  let unreadable = $state<string[]>([]);
  let loading = $state(false);
  let error = $state("");
  let dropping = $state(false);
  let merge = $state<MergePanel>();
  let rename = $state(false);

  let busy = $derived(run.running);
  let options = $derived({
    outputDir: settings.outputDir,
    replaceOriginals: settings.replaceOriginals,
    useRecycleBin: settings.useRecycleBin,
    renamePattern: rename ? settings.renamePattern : null,
  });

  const fingerprint = (f: MediaFile) => f.tracks.map((t) => `${t.id}:${t.kind}:${t.codec}:${t.lang}`).join("|");

  // The most common track layout; files that differ from it are flagged
  let majority = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const i of items) counts.set(i.key, (counts.get(i.key) ?? 0) + 1);
    return [...counts.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "";
  });
  let differing = $derived(items.filter((i) => i.key !== majority).length);
  let totalTracks = $derived(items.reduce((n, i) => n + i.rows.length, 0));
  let keptTracks = $derived(items.reduce((n, i) => n + i.rows.filter((r) => r.keep).length, 0));

  /** Loads a folder, or the folder of a file. */
  export async function load(path: string) {
    loading = true;
    error = "";
    try {
      const c = await api.readFolder(path);
      // Starts collapsed: open the files to change
      items = c.files.map((file) => ({ file, rows: rowsOf(file), open: false, key: fingerprint(file) }));
      unreadable = c.unreadable;
      folder = c.folder;
      merge?.reset();
    } catch (e) {
      error = tm(String(e));
    } finally {
      loading = false;
    }
  }

  function clear() {
    merge?.reset();
    items = [];
    unreadable = [];
    folder = "";
  }

  async function browse() {
    const p = await open({ directory: true, defaultPath: settings.lastFolder || undefined });
    if (typeof p === "string") load(p);
  }

  /** Copies one file's choices (keep, order, names, languages, flags) to the files with the same tracks. */
  function applyToSimilar(source: Item) {
    for (const target of items) {
      if (target === source || target.key !== source.key) continue;
      target.rows = source.rows.map((r) => {
        const own = target.rows.find((t) => t.id === r.id)!;
        return { ...own, keep: r.keep, name: r.name, lang: r.lang, default: r.default, forced: r.forced };
      });
    }
    merge?.invalidate();
  }

  const setAll = (open: boolean) => items.forEach((i) => (i.open = open));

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
</script>

<div class="head">
  <h1>{t("Folder")}</h1>
  <span class="d">{t("Each file configured on its own")}</span>
  <span style="flex: 1"></span>
  <button class="btn pri" onclick={browse} disabled={busy}>{t("Select folder…")}</button>
  {#if items.length}
    <button class="btn" onclick={() => setAll(true)}>{t("Expand all")}</button>
    <button class="btn" onclick={() => setAll(false)}>{t("Collapse all")}</button>
    <button class="btn danger" onclick={clear} disabled={busy}>{t("Clear")}</button>
  {/if}
</div>

{#if error}
  <div class="msg err" role="alert">{error}<button class="lnk" onclick={() => (error = "")}>{t("Dismiss")}</button></div>
{/if}

{#if !items.length}
  <div class="drop" class:over={dropping}>
    <svg width="56" height="56" viewBox="0 0 24 24" fill="none" stroke="var(--acc)" stroke-width="1.4" aria-hidden="true"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"></path></svg>
    <div style="font-size: 20px; font-weight: 600">{loading ? t("Reading the folder…") : t("Drop a folder here")}</div>
    <div style="color: var(--tx2); font-size: 14px">{t("or")} <button class="lnk" onclick={browse}>{t("select a folder")}</button> — {t("every MKV in it is listed with its own tracks")}</div>
    {#if settings.lastFolder}
      <div class="recent">
        <div class="cap">{t("Last folder")}</div>
        <button class="btn" onclick={() => load(settings.lastFolder)}>{settings.lastFolder}</button>
      </div>
    {/if}
  </div>
{:else}
  <div class="summary">
    {folder} · {t("{n} file(s)", { n: items.length })} · {t("{n} tracks", { n: totalTracks })}
    {#if differing}· <span style="color: var(--warn)">{t("{n} file(s) differ from the others", { n: differing })}</span>{/if}
    {#if unreadable.length}· <span style="color: var(--err)" title={unreadable.map(tm).join("\n")}>{t("{n} unreadable", { n: unreadable.length })}</span>{/if}
    {#if loading}· {t("reading…")}{/if}
  </div>

  <div class="card list">
    {#each items as item (item.file.path)}
      {@const similar = items.filter((i) => i !== item && i.key === item.key).length}
      <button class="fhead" onclick={() => (item.open = !item.open)} aria-expanded={item.open}>
        <span class="chev">{item.open ? "▾" : "▸"}</span>
        <span class="fname">{#if subFolder(folder, item.file.path)}<span class="sub">{subFolder(folder, item.file.path)} ›</span> {/if}{item.file.name}</span>
        {#if item.key !== majority}<span class="badge" style="color: var(--warn)">{t("different tracks")}</span>{/if}
        <span class="d">{formatDuration(item.file.durationMs / 1000)} · {formatBytes(item.file.size)}</span>
        <span class="d kept">{t("{n}/{total} tracks kept", { n: item.rows.filter((r) => r.keep).length, total: item.rows.length })}</span>
      </button>
      {#if item.open}
        <div class="tracks">
          <TrackTable bind:rows={item.rows} onchange={() => merge?.invalidate()} disabled={busy} />
          {#if similar}
            <div class="similar">
              <button class="lnk" onclick={() => applyToSimilar(item)} disabled={busy}>
                {t("Apply these choices to the {n} other file(s) with the same tracks", { n: similar })}
              </button>
            </div>
          {/if}
        </div>
      {/if}
    {/each}
  </div>

  <MergePanel
    bind:this={merge}
    bind:settings
    bind:rename
    owner="folder"
    onfinish={(f) => { if (options.replaceOriginals && f.succeeded && !f.failed) load(folder); }}
    fileCount={items.length}
    trackSummary={t("{n} of {total} tracks", { n: keptTracks, total: totalTracks })}
    canStart={keptTracks > 0}
    getPlan={() => api.planFolder(items.map((i) => ({ path: i.file.path, choices: toChoices(i.rows) })), options)}
    start={() => api.startFolder(items.map((i) => ({ path: i.file.path, choices: toChoices(i.rows) })), options)}
    queueItem={() => ({
      source: "Folder",
      title: `${folder} (${t("{n} file(s)", { n: items.length })})`,
      detail: `${t("{n} of {total} tracks kept, set file by file", { n: keptTracks, total: totalTracks })} · ${optionsText(settings, rename)}`,
      request: { kind: "each", items: items.map((i) => ({ path: i.file.path, choices: toChoices(i.rows) })) },
      options,
    })}
  />
{/if}

<style>
  .head { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; flex-shrink: 0; }
  h1 { margin: 0; font-size: 24px; font-weight: 600; }
  .d { color: var(--tx3); font-size: 13px; }
  .msg { padding: 8px 12px; border-radius: 8px; font-size: 13px; display: flex; gap: 12px; align-items: center; justify-content: space-between; flex-shrink: 0; }
  .msg.err { border: 1px solid var(--err); color: var(--err); }
  .drop { flex: 1; min-height: 300px; border: 2px dashed var(--line); border-radius: 14px; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px; background: var(--card); }
  .drop.over { border-color: var(--acc); }
  .recent { margin-top: 18px; display: flex; flex-direction: column; align-items: center; gap: 8px; }
  .cap { font-size: 12px; color: var(--tx3); text-transform: uppercase; letter-spacing: 0.06em; }
  .summary { font-size: 13px; color: var(--tx2); flex-shrink: 0; }
  .list { flex: 1 1 0; min-height: 170px; overflow: auto; }
  .fhead { width: 100%; display: flex; align-items: center; gap: 10px; padding: 0 14px; height: 44px; border: 0; border-bottom: 1px solid var(--line); background: var(--card2); cursor: pointer; text-align: left; font-size: 14px; }
  .fhead:hover { filter: brightness(1.1); }
  .chev { color: var(--tx3); width: 12px; }
  .sub { color: var(--tx3); font-weight: 400; }
  .fname { font-weight: 600; flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kept { min-width: 120px; text-align: right; }
  .tracks { border-bottom: 1px solid var(--line); }
  .similar { padding: 8px 14px; }
</style>
