<script lang="ts">
  // What to take out of one file: tracks by type, chapters, attachments (one by one, or all at once in batch mode).
  import type { Kind, MediaFile, Selection } from "./api";
  import { formatBytes } from "./api";
  import { t, languageName } from "./i18n.svelte";
  import Flag from "./Flag.svelte";

  let {
    file,
    sel = $bindable(),
    batch = false,
    disabled = false,
    onchange,
  }: { file: MediaFile; sel: Selection; batch?: boolean; disabled?: boolean; onchange: () => void } = $props();

  const KINDS: [Kind, string, string][] = [["video", "Video", "vid"], ["audio", "Audio", "aud"], ["subtitles", "Subtitles", "sub"]];
  let showAttachments = $state(false);

  // Extension written by mkvextract (same table as extract.rs)
  const EXT: [string, string][] = [
    ["V_MPEG4/ISO/AVC", "h264"], ["V_MPEGH/ISO/HEVC", "h265"], ["V_AV1", "ivf"], ["V_VP8", "ivf"], ["V_VP9", "ivf"], ["V_MPEG", "mpg"],
    ["A_AAC", "aac"], ["A_AC3", "ac3"], ["A_EAC3", "eac3"], ["A_DTS", "dts"], ["A_TRUEHD", "thd"], ["A_FLAC", "flac"], ["A_OPUS", "opus"],
    ["A_VORBIS", "ogg"], ["A_MPEG/L3", "mp3"], ["A_PCM", "wav"], ["S_TEXT/UTF8", "srt"], ["S_TEXT/ASS", "ass"], ["S_TEXT/SSA", "ssa"],
    ["S_HDMV/PGS", "sup"], ["S_VOBSUB", "sub"], ["S_TEXT/WEBVTT", "vtt"],
  ];
  const ext = (id: string | undefined) => EXT.find(([p]) => (id ?? "").toUpperCase().startsWith(p))?.[1] ?? "";

  let attachmentsOn = $derived(file.attachmentList?.filter((a) => sel.attachments[a.id]).length ?? 0);

  function setAllAttachments(on: boolean) {
    for (const a of file.attachmentList ?? []) sel.attachments[a.id] = on;
    onchange();
  }
</script>

<div class="list">
  {#each KINDS as [kind, label, cls]}
    {@const tracks = file.tracks.filter((tr) => tr.kind === kind)}
    {#if tracks.length}
      <div class="group {cls}"><b>{t(label)}</b></div>
      {#each tracks as tr (tr.id)}
        <div class="row" class:off={!sel.tracks[tr.id]}>
          <button class="chk" class:on={sel.tracks[tr.id]} aria-pressed={!!sel.tracks[tr.id]} aria-label={t("Extract this track")} {disabled}
            onclick={() => { sel.tracks[tr.id] = !sel.tracks[tr.id]; onchange(); }}>{sel.tracks[tr.id] ? "✓" : ""}</button>
          <span class="badge {cls}">{t(label)}</span>
          <span class="tid">{tr.id}</span>
          <span class="ell" class:muted={!tr.name}>{tr.name || t("(no name)")}</span>
          <span class="ell"><b>{tr.codec}</b>{tr.detail ? ` · ${tr.detail}` : ""}</span>
          <span class="lang"><Flag lang={tr.lang} /><span class="ell">{languageName(tr.lang)}</span>{#if tr.forced}<span class="d">· {t("forced")}</span>{/if}</span>
          <span class="mono d">{ext(tr.codecId) ? `.${ext(tr.codecId)}` : ""}</span>
          <span class="d num">{tr.bytes ? formatBytes(tr.bytes) : ""}</span>
        </div>
      {/each}
    {/if}
  {/each}

  <div class="group"><b>{t("Other")}</b></div>
  <div class="row" class:off={!sel.chapters}>
    <button class="chk" class:on={sel.chapters} aria-pressed={sel.chapters} aria-label={t("Extract the chapters")} disabled={disabled || !file.chapters}
      onclick={() => { sel.chapters = !sel.chapters; onchange(); }}>{sel.chapters ? "✓" : ""}</button>
    <span class="wide">{t("Chapters")} <span class="d">· {file.chapters ? t("{n} entries, XML file", { n: file.chapters }) : t("none in this file")}</span></span>
  </div>
  {#if batch}
    <div class="row" class:off={!sel.allAttachments}>
      <button class="chk" class:on={sel.allAttachments} aria-pressed={sel.allAttachments} aria-label={t("Extract the attachments")} {disabled}
        onclick={() => { sel.allAttachments = !sel.allAttachments; onchange(); }}>{sel.allAttachments ? "✓" : ""}</button>
      <span class="wide">{t("Attachments")} <span class="d">· {t("all those of each file (fonts, covers…)")}</span></span>
    </div>
  {:else}
    {@const list = file.attachmentList ?? []}
    <div class="row" class:off={!attachmentsOn}>
      <button class="chk" class:on={attachmentsOn > 0 && attachmentsOn === list.length} class:part={attachmentsOn > 0 && attachmentsOn < list.length}
        aria-label={t("Extract the attachments")} disabled={disabled || !list.length}
        onclick={() => setAllAttachments(attachmentsOn < list.length)}>{attachmentsOn === list.length && list.length ? "✓" : attachmentsOn ? "–" : ""}</button>
      <span class="wide">
        {t("Attachments")}
        <span class="d">· {list.length ? t("{n} of {total} selected", { n: attachmentsOn, total: list.length }) : t("none in this file")}</span>
        {#if list.length}<button class="lnk" onclick={() => (showAttachments = !showAttachments)}>{showAttachments ? t("hide") : t("show")}</button>{/if}
      </span>
    </div>
    {#if showAttachments}
      {#each list as a (a.id)}
        <div class="row sub" class:off={!sel.attachments[a.id]}>
          <button class="chk" class:on={sel.attachments[a.id]} aria-pressed={!!sel.attachments[a.id]} aria-label={a.name} {disabled}
            onclick={() => { sel.attachments[a.id] = !sel.attachments[a.id]; onchange(); }}>{sel.attachments[a.id] ? "✓" : ""}</button>
          <span class="wide ell">{a.name} <span class="d">· {a.mime} · {formatBytes(a.size)}</span></span>
        </div>
      {/each}
    {/if}
  {/if}
</div>

<style>
  .list { font-size: 13px; }
  .group { padding: 10px 12px 5px; border-bottom: 1px solid var(--line); font-size: 14px; }
  .group b { font-weight: 600; }
  .row {
    display: grid; grid-template-columns: 28px 104px 30px minmax(120px, 1.2fr) minmax(140px, 1.2fr) 190px 56px 70px;
    gap: 8px; align-items: center; padding: 5px 12px; min-height: 36px; border-bottom: 1px solid var(--line);
  }
  .row.off { color: var(--tx3); }
  .row.sub { padding-left: 48px; }
  .wide { grid-column: 2 / -1; }
  .tid { color: var(--tx3); }
  .row > .badge { justify-self: start; }
  .muted { color: var(--tx3); }
  .lang { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .num { text-align: right; }
  .d { color: var(--tx3); font-size: 12px; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chk.part { background: var(--card2); color: var(--acc); }
  .lnk { margin-left: 8px; }
</style>
