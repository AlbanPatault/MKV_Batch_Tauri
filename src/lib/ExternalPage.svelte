<script lang="ts">
  import { t, tm } from "./i18n.svelte";
  import { optionsText } from "./queue.svelte";
  // External tracks: subtitle and audio files added to the videos of a folder, paired by file name.
  // One table: the tracks of the first video and, marked "Added", one row per kind of file ("fr.srt", "ac3"…)
  // found next to the videos. What is set there applies to every video (own tracks found as in Batch).
  import { onMount } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, rowsOf, toChoices, type ExternalChoice, type Kind, type Pairing, type Row, type Settings } from "./api";
  import { run } from "./run.svelte";
  import MergePanel from "./MergePanel.svelte";
  import TrackTable from "./TrackTable.svelte";

  let { settings = $bindable(), active }: { settings: Settings; active: boolean } = $props();

  let pairing = $state<Pairing | null>(null);
  let rows = $state<Row[]>([]);
  let ownFrom = $state("");
  /** How the first video's own tracks looked when read: sent to Rust only once changed */
  let pristine = "";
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

  const ownSignature = (list: Row[]) =>
    JSON.stringify(list.map((r) => (r.ext ? `+${r.ext.key}` : [r.id, r.keep, r.name, r.lang, r.default, r.forced])));
  let ownTouched = $derived(rows.length > 0 && ownSignature(rows) !== pristine);

  let choices = $derived<ExternalChoice[]>(
    rows.filter((r) => r.ext).map((r) => ({ key: r.ext!.key, kind: r.kind, keep: r.keep, name: r.name, lang: r.lang, default: r.default, forced: r.forced })),
  );
  let own = $derived(ownTouched ? toChoices(rows.filter((r) => !r.ext)) : []);
  let order = $derived(ownTouched ? rows.map((r) => (r.ext ? `ext:${r.ext.key}` : `own:${r.id}`)) : []);
  let kept = $derived(choices.filter((c) => c.keep));
  let ownKept = $derived(rows.filter((r) => !r.ext && r.keep).length);

  // Per video: which kept groups it lacks
  let videos = $derived(
    (pairing?.videos ?? []).map((v) => {
      const keys = new Set(v.files.map(([k]) => k));
      return { ...v, missing: kept.filter((c) => !keys.has(c.key)).map((c) => c.key) };
    }),
  );
  let incompleteList = $derived(videos.filter((v) => v.missing.length));
  let complete = $derived(videos.length - incompleteList.length);

  const KINDS: Kind[] = ["video", "audio", "subtitles"];

  async function load(path: string) {
    loading = true;
    error = "";
    try {
      const p = await api.scanExternal(path);
      pairing = p;
      settings.lastFolder = p.folder;
      merge?.reset();
      const first = p.videos.find((v) => v.files.length) ?? p.videos[0];
      let own: Row[] = [];
      try {
        const f = await api.readFile(first.path);
        own = rowsOf(f);
        ownFrom = f.name;
      } catch (e) {
        error = tm(String(e));
      }
      // A file kind found next to most videos is added; one-off files are left unticked
      const added: Row[] = p.groups.map((g, i) => ({
        id: 10000 + i, kind: g.kind, keep: g.count * 2 >= p.videos.length, origName: g.name, origLang: g.lang,
        name: g.name, lang: g.lang, default: false, forced: g.forced,
        codec: g.key.split(".").pop()!.toUpperCase(), detail: "", ext: { key: g.key, count: g.count, total: p.videos.length },
      }));
      // Added rows go after the video's own tracks of their type
      rows = KINDS.flatMap((k) => [...own.filter((r) => r.kind === k), ...added.filter((r) => r.kind === k)]);
      pristine = ownSignature(rows);
    } catch (e) {
      error = tm(String(e));
    } finally {
      loading = false;
    }
  }

  function clear() {
    merge?.reset();
    pairing = null;
    rows = [];
  }

  async function browse() {
    const p = await open({ directory: true, defaultPath: settings.lastFolder || undefined });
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
</script>

<div class="head">
  <h1>{t("External tracks")}</h1>
  <span class="d">{t("Add subtitle and audio files to the MKVs of a folder, matched by file name")}</span>
  <span style="flex: 1"></span>
  <button class="btn pri" onclick={browse} disabled={busy}>{t("Select folder…")}</button>
  {#if pairing}
    <button class="btn" onclick={() => load(pairing!.folder)} disabled={busy} title={t("Read the folder again")}>{t("Rescan")}</button>
    <button class="btn danger" onclick={clear} disabled={busy}>{t("Clear")}</button>
  {/if}
</div>

{#if error}
  <div class="msg err" role="alert">{error}<button class="lnk" onclick={() => (error = "")}>{t("Dismiss")}</button></div>
{/if}

{#if !pairing}
  <div class="drop" class:over={dropping}>
    <svg width="56" height="56" viewBox="0 0 24 24" fill="none" stroke="var(--acc)" stroke-width="1.4" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2"></rect><path d="M7 13h4M13 13h4M7 16h7"></path></svg>
    <div style="font-size: 20px; font-weight: 600">{loading ? t("Reading the folder…") : t("Drop a folder with videos and track files")}</div>
    <div class="d" style="font-size: 14px; color: var(--tx2)">
      {t("or")} <button class="lnk" onclick={browse}>{t("select a folder")}</button> — {t("Ep01.fr.srt, Ep01.en.forced.srt and Ep01.ac3 all go with Ep01.mkv")}
    </div>
    {#if settings.lastFolder}
      <div class="recent">
        <div class="cap">{t("Last folder")}</div>
        <button class="btn" onclick={() => load(settings.lastFolder)}>{settings.lastFolder}</button>
      </div>
    {/if}
  </div>
{:else}
  <div class="summary">
    {pairing.folder} · {t("{n} video(s)", { n: videos.length })} · {t("{n} complete", { n: complete })}
    {#if incompleteList.length}
      · <span style="color: var(--warn)" title={incompleteList.map((v) => `${v.name}: ${t("no {key}", { key: v.missing.join(", ") })}`).join("\n")}>
        {t("{n} incomplete (skipped)", { n: incompleteList.length })}
      </span>
    {/if}
    {#if pairing.orphans.length}· <span style="color: var(--warn)" title={pairing.orphans.join("\n")}>{t("{n} file(s) match no video", { n: pairing.orphans.length })}</span>{/if}
  </div>

  <div class="card table">
    <div class="ct">
      {t("Tracks of the videos")}
      <span class="d" style="font-weight: 400"> · {t("set on {name}, found in the other videos as in Batch", { name: ownFrom })}</span>
    </div>
    {#if !choices.length}<div class="d note">{t("No subtitle or audio file in this folder.")}</div>{/if}
    <TrackTable bind:rows onchange={() => merge?.invalidate()} disabled={busy} />
  </div>

  <MergePanel
    bind:this={merge}
    bind:settings
    bind:rename
    owner="external"
    onfinish={(f) => { if (options.replaceOriginals && f.succeeded && !f.failed && pairing) load(pairing.folder); }}
    fileCount={complete}
    trackSummary={ownTouched
      ? t("{n} of the videos' tracks kept, {m} added", { n: ownKept, m: kept.length })
      : t("{n} track(s) added", { n: kept.length })}
    canStart={(kept.length > 0 || ownTouched) && complete > 0}
    getPlan={() => api.planExternal(pairing!.folder, choices, own, order, options)}
    start={() => api.startExternal(pairing!.folder, choices, own, order, options)}
    queueItem={() => ({
      source: "External",
      title: `${pairing!.folder} (${t("{n} video(s)", { n: complete })})`,
      detail: `${t("Adds {names}", { names: kept.map((c) => c.name).join(", ") })} · ${optionsText(settings, rename)}`,
      request: { kind: "external", folder: pairing!.folder, choices, own, order },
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
  .table { flex: 1 1 0; min-height: 170px; overflow: auto; }
  .ct { padding: 10px 14px; font-weight: 600; font-size: 14px; border-bottom: 1px solid var(--line); }
  .note { padding: 8px 14px; }
</style>
