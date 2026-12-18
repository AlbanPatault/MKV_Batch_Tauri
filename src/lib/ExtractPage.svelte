<script lang="ts">
  // Extract: tracks, chapters and attachments taken out of MKV files with mkvextract, file by file or the same
  // tracks from every file (found as in Batch: by language, else name, else number).
  import { onMount } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, rowsOf, subFolder, toChoices, type MediaFile, type MergeRequest, type Selection, type Settings } from "./api";
  import { t, tm } from "./i18n.svelte";
  import { run } from "./run.svelte";
  import MergePanel from "./MergePanel.svelte";
  import ExtractList from "./ExtractList.svelte";

  let { settings = $bindable(), active }: { settings: Settings; active: boolean } = $props();

  interface Item {
    file: MediaFile;
    sel: Selection;
    open: boolean;
  }

  let folder = $state("");
  let items = $state<Item[]>([]);
  let unreadable = $state<string[]>([]);
  let batch = $state(true);
  let loading = $state(false);
  let error = $state("");
  let dropping = $state(false);
  let merge = $state<MergePanel>();

  let busy = $derived(run.running);
  let extractDir = $state("");
  let options = $derived({ outputDir: extractDir, replaceOriginals: false, useRecycleBin: false, renamePattern: null });
  let reference = $derived(items[0]);

  const empty = (): Selection => ({ tracks: {}, chapters: false, attachments: {}, allAttachments: false });
  const count = (s: Selection) =>
    Object.values(s.tracks).filter(Boolean).length + (s.chapters ? 1 : 0) + Object.values(s.attachments).filter(Boolean).length + (s.allAttachments ? 1 : 0);

  let selected = $derived(batch && reference ? count(reference.sel) : items.reduce((n, i) => n + count(i.sel), 0));
  let filesWithSomething = $derived(batch ? (selected ? items.length : 0) : items.filter((i) => count(i.sel)).length);

  async function loadPaths(load: () => Promise<{ folder: string; files: MediaFile[]; unreadable: string[] }>) {
    loading = true;
    error = "";
    try {
      const c = await load();
      folder = c.folder;
      items = c.files.map((file) => ({ file, sel: empty(), open: false }));
      unreadable = c.unreadable;
      batch = items.length > 1;
      if (items.length === 1) items[0].open = true;
      merge?.reset();
      settings.lastFolder = c.folder;
    } catch (e) {
      error = tm(String(e));
    } finally {
      loading = false;
    }
  }

  const loadFolder = (path: string) => loadPaths(() => api.readFolder(path));
  const loadFile = (path: string) =>
    loadPaths(async () => {
      const f = await api.readFile(path);
      return { folder: path.replace(/[\\/][^\\/]*$/, ""), files: [f], unreadable: [] };
    });

  async function browseFile() {
    const p = await open({ multiple: false, defaultPath: settings.lastFolder || undefined, filters: [{ name: "MKV", extensions: ["mkv"] }] });
    if (typeof p === "string") loadFile(p);
  }
  async function browseFolder() {
    const p = await open({ directory: true, defaultPath: settings.lastFolder || undefined });
    if (typeof p === "string") loadFolder(p);
  }

  function clear() {
    merge?.reset();
    items = [];
    folder = "";
    unreadable = [];
  }

  function request(): MergeRequest {
    if (batch) {
      const r = reference;
      const choices = toChoices(rowsOf(r.file)).map((c) => ({ ...c, keep: !!r.sel.tracks[c.id] }));
      return { kind: "extractSame", files: items.map((i) => i.file.path), choices, chapters: r.sel.chapters, attachments: r.sel.allAttachments };
    }
    return {
      kind: "extractEach",
      items: items
        .filter((i) => count(i.sel))
        .map((i) => ({
          path: i.file.path,
          tracks: i.file.tracks.filter((tr) => i.sel.tracks[tr.id]).map((tr) => tr.id),
          chapters: i.sel.chapters,
          attachments: (i.file.attachmentList ?? []).filter((a) => i.sel.attachments[a.id]).map((a) => a.id),
        })),
    };
  }

  function setBatch(on: boolean) {
    batch = on;
    merge?.invalidate();
  }

  onMount(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (!active) return;
      if (e.payload.type === "over" || e.payload.type === "enter") dropping = true;
      else if (e.payload.type === "leave") dropping = false;
      else if (e.payload.type === "drop") {
        dropping = false;
        const p = e.payload.paths[0];
        if (!p || busy) return;
        if (/\.mkv$/i.test(p) && e.payload.paths.length === 1) loadFile(p);
        else loadFolder(p);
      }
    });
    return () => un.then((u) => u());
  });
</script>

<div class="head">
  <h1>{t("Extract")}</h1>
  <span class="d">{t("Take tracks, chapters and attachments out of MKV files")}</span>
  <span style="flex: 1"></span>
  <button class="btn pri" onclick={browseFile} disabled={busy}>{t("Open a file…")}</button>
  <button class="btn" onclick={browseFolder} disabled={busy}>{t("Open a folder…")}</button>
  {#if items.length}<button class="btn danger" onclick={clear} disabled={busy}>{t("Clear")}</button>{/if}
</div>

{#if error}
  <div class="msg err" role="alert">{error}<button class="lnk" onclick={() => (error = "")}>{t("Dismiss")}</button></div>
{/if}

{#if !items.length}
  <div class="drop" class:over={dropping}>
    <svg width="56" height="56" viewBox="0 0 24 24" fill="none" stroke="var(--acc)" stroke-width="1.4" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2"></rect><path d="M12 9v6M9 12l3 3 3-3"></path></svg>
    <div style="font-size: 20px; font-weight: 600">{loading ? t("Reading files…") : t("Drop an MKV file or a folder here")}</div>
    <div class="d" style="font-size: 14px; color: var(--tx2)">
      {t("or")} <button class="lnk" onclick={browseFile}>{t("open a file")}</button> · <button class="lnk" onclick={browseFolder}>{t("open a folder")}</button>
    </div>
    {#if settings.lastFolder}
      <div class="recent">
        <div class="cap">{t("Last folder")}</div>
        <button class="btn" onclick={() => loadFolder(settings.lastFolder)}>{settings.lastFolder}</button>
      </div>
    {/if}
  </div>
{:else}
  <div class="summary">
    {folder} · {t("{n} file(s)", { n: items.length })}
    {#if unreadable.length}· <span style="color: var(--warn)" title={unreadable.join("\n")}>{t("{n} unreadable", { n: unreadable.length })}</span>{/if}
  </div>

  {#if items.length > 1}
    <div class="card mode">
      <button class="tog" class:on={batch} aria-label={t("Same tracks from every file")} disabled={busy} onclick={() => setBatch(!batch)}><span></span></button>
      <div>
        <div class="t">{t("Same tracks from every file")}</div>
        <div class="d">
          {batch
            ? t("Chosen on {name}, found in the other files by language, else name, else number — as in Batch.", { name: reference.file.name })
            : t("Off: choose file by file.")}
        </div>
      </div>
      {#if !batch}
        <span style="flex: 1"></span>
        <button class="btn" onclick={() => items.forEach((i) => (i.open = true))}>{t("Expand all")}</button>
        <button class="btn" onclick={() => items.forEach((i) => (i.open = false))}>{t("Collapse all")}</button>
      {/if}
    </div>
  {/if}

  <div class="card scroll">
    {#if batch}
      <ExtractList file={reference.file} bind:sel={reference.sel} batch={items.length > 1} disabled={busy} onchange={() => merge?.invalidate()} />
    {:else}
      {#each items as item (item.file.path)}
        {@const n = count(item.sel)}
        <button class="fhead" onclick={() => (item.open = !item.open)} aria-expanded={item.open}>
          <span class="caret" class:open={item.open}>›</span>
          <span class="fname ell">{#if subFolder(folder, item.file.path)}<span class="sub">{subFolder(folder, item.file.path)} ›</span> {/if}{item.file.name}</span>
          <span class="d">{n ? t("{n} selected", { n }) : t("nothing selected")}</span>
        </button>
        {#if item.open}
          <ExtractList file={item.file} bind:sel={item.sel} disabled={busy} onchange={() => merge?.invalidate()} />
        {/if}
      {/each}
    {/if}
  </div>

  <MergePanel
    bind:this={merge}
    bind:settings
    bind:extractDir
    extract
    owner="extract"
    fileCount={filesWithSomething}
    trackSummary={t("{n} item(s) selected", { n: selected })}
    canStart={selected > 0}
    getPlan={() => api.planExtract(request(), options)}
    start={() => api.startExtract(request(), options)}
    queueItem={() => ({
      source: "Extract",
      title: `${folder} (${t("{n} file(s)", { n: filesWithSomething })})`,
      detail: batch ? t("Same tracks from every file") : t("File by file"),
      request: request(),
      options,
    })}
  />
{/if}

<style>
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
  .summary { font-size: 13px; color: var(--tx2); flex-shrink: 0; }
  .mode { display: flex; align-items: center; gap: 12px; padding: 10px 14px; flex-shrink: 0; }
  .scroll { flex: 1 1 0; min-height: 160px; overflow: auto; }
  .fhead { display: flex; align-items: center; gap: 10px; width: 100%; padding: 8px 12px; border: 0; border-bottom: 1px solid var(--line); background: var(--card2); color: var(--tx); font: inherit; font-size: 13px; text-align: left; cursor: pointer; }
  .fname { flex: 1; font-weight: 600; }
  .sub { color: var(--tx3); font-weight: 400; }
  .caret { display: inline-block; width: 12px; transition: transform 0.15s; color: var(--tx3); }
  .caret.open { transform: rotate(90deg); }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
