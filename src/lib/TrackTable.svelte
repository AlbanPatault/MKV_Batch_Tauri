<script lang="ts">
  // Editable track list: keep, order (drag the grip or use the arrows), name, language, default and forced flags.
  // A track only moves among tracks of its own type. The parent supplies the scrolling container.
  import { onMount } from "svelte";
  import { LANGUAGES, type Kind, type Row } from "./api";
  import { t, i18n, languageName } from "./i18n.svelte";
  import Flag from "./Flag.svelte";

  let { rows = $bindable(), onchange, disabled = false }: { rows: Row[]; onchange: () => void; disabled?: boolean } = $props();

  const KIND_LABEL: Record<Kind, [string, string]> = { video: ["Video", "vid"], audio: ["Audio", "aud"], subtitles: ["Subtitles", "sub"] };

  let dragId = $state<number | null>(null);
  let overId = $state<number | null>(null);

  let languages = $derived.by(() => {
    void i18n.lang;
    const known = new Set(LANGUAGES.map(([c]) => c));
    const extra = [...new Set(rows.map((r) => r.lang).filter((c) => !known.has(c)))];
    return [...LANGUAGES.map(([c]) => c), ...extra].map((c) => [c, languageName(c)] as [string, string]);
  });

  function move(id: number, dir: -1 | 1) {
    const i = rows.findIndex((r) => r.id === id);
    let j = i + dir;
    while (j >= 0 && j < rows.length && rows[j].kind !== rows[i].kind) j += dir;
    if (j < 0 || j >= rows.length) return;
    const a = [...rows];
    [a[i], a[j]] = [a[j], a[i]];
    rows = a;
    onchange();
  }

  function dropOn(targetId: number) {
    const dragged = rows.find((r) => r.id === dragId);
    const target = rows.find((r) => r.id === targetId);
    if (dragged && target && dragged !== target && dragged.kind === target.kind) {
      const before = rows.indexOf(dragged) > rows.indexOf(target);
      const a = rows.filter((r) => r !== dragged);
      const ti = a.findIndex((r) => r.id === targetId);
      a.splice(before ? ti : ti + 1, 0, dragged);
      rows = a;
      onchange();
    }
  }

  // Players use one default track per type
  function setDefault(row: Row, value: boolean) {
    if (value) for (const r of rows) if (r.kind === row.kind && r !== row) r.default = false;
    row.default = value;
    onchange();
  }

  onMount(() => {
    const endDrag = () => {
      if (dragId !== null && overId !== null) dropOn(overId);
      dragId = null;
      overId = null;
    };
    window.addEventListener("pointerup", endDrag);
    return () => window.removeEventListener("pointerup", endDrag);
  });
</script>

<div class="trow headrow">
  <span>{t("Order")}</span><span>{t("Keep")}</span><span>{t("Type")}</span><span>#</span><span>{t("Name")}</span><span>{t("Codec")}</span><span>{t("Language")}</span><span class="mid">{t("Default")}</span><span class="mid">{t("Forced")}</span>
</div>
{#each rows as row, i (row.id)}
  {#if i === 0 || rows[i - 1].kind !== row.kind}
    {@const group = rows.filter((r) => r.kind === row.kind)}
    <div class="group {KIND_LABEL[row.kind][1]}">
      <b>{t(KIND_LABEL[row.kind][0])}</b>
      <span>{t("{n} of {total} kept", { n: group.filter((r) => r.keep).length, total: group.length })}</span>
    </div>
  {/if}
  <div
    class="trow"
    class:off={!row.keep}
    class:added={!!row.ext}
    class:target={overId === row.id && dragId !== row.id}
    class:dragging={dragId === row.id}
    role="row"
    tabindex="-1"
    onpointerenter={() => { if (dragId !== null) overId = row.id; }}
  >
    <span class="grip">
      <span class="handle" role="button" tabindex="-1" aria-label={t("Drag to reorder")} title={t("Hold and drag to reorder")}
        onpointerdown={(e) => { if (disabled) return; e.preventDefault(); dragId = row.id; }}>⠿</span>
      <button class="mv" aria-label={t("Move up")} {disabled} onclick={() => move(row.id, -1)}>▲</button>
      <button class="mv" aria-label={t("Move down")} {disabled} onclick={() => move(row.id, 1)}>▼</button>
    </span>
    <span>
      <button class="chk" class:on={row.keep} aria-label={t("Keep this track")} aria-pressed={row.keep} {disabled}
        onclick={() => { row.keep = !row.keep; onchange(); }}>{row.keep ? "✓" : ""}</button>
    </span>
    <span><span class="badge {KIND_LABEL[row.kind][1]}">{t(KIND_LABEL[row.kind][0])}</span></span>
    <span class="tid" title={row.ext ? t("Added file") : ""}>{row.ext ? "+" : row.id}</span>
    <span><input class="nm" bind:value={row.name} onchange={onchange} aria-label={t("Track name")} placeholder={t("(no name)")} {disabled} /></span>
    {#if row.ext}
      <span class="codec" title={t("Added from the files *.{key} next to the videos", { key: row.ext.key })}>
        <span class="addtag">{t("Added")}</span> <b>*.{row.ext.key}</b> · <span class:warnc={row.ext.count < row.ext.total}>{t("{n} of {total} videos", { n: row.ext.count, total: row.ext.total })}</span>
      </span>
    {:else}
      <span class="codec" title="{row.codec}{row.detail ? ` · ${row.detail}` : ''}"><b>{row.codec}</b>{#if row.detail} · {row.detail}{/if}</span>
    {/if}
    <span class="langcell">
      <Flag lang={row.lang} />
      <select class="sel" bind:value={row.lang} onchange={onchange} aria-label={t("Track language")} {disabled}>
        {#each languages as [code, label] (code)}<option value={code}>{label}</option>{/each}
      </select>
    </span>
    <span class="mid">
      {#if row.kind !== "video"}
        <button class="chk" class:on={row.default} aria-label={t("Default track")} aria-pressed={row.default} {disabled}
          onclick={() => setDefault(row, !row.default)}>{row.default ? "✓" : ""}</button>
      {/if}
    </span>
    <span class="mid">
      {#if row.kind === "subtitles"}
        <button class="chk" class:on={row.forced} aria-label={t("Forced track")} aria-pressed={row.forced} {disabled}
          onclick={() => { row.forced = !row.forced; onchange(); }}>{row.forced ? "✓" : ""}</button>
      {/if}
    </span>
  </div>
{/each}

<style>
  .trow { display: grid; grid-template-columns: 70px 54px 104px 34px minmax(140px, 1.2fr) minmax(160px, 1.3fr) 196px 78px 62px; align-items: center; min-height: 42px; padding: 0 12px; border-bottom: 1px solid var(--line); font-size: 14px; }
  .trow.headrow { min-height: 34px; font-size: 12px; color: var(--tx3); background: var(--card2); position: sticky; top: 0; z-index: 1; }
  .trow.off { opacity: 0.45; }
  .trow.off .nm { text-decoration: line-through; }
  .trow:not(.headrow):hover { background: var(--card2); }
  .trow.target { box-shadow: inset 0 2px 0 var(--acc); }
  .trow.dragging { opacity: 0.6; }
  .trow.added { background: color-mix(in srgb, var(--acc) 9%, transparent); box-shadow: inset 3px 0 0 var(--acc); }
  .trow.added .tid { color: var(--acc); font-weight: 700; font-size: 14px; }
  .addtag { font-size: 11px; font-weight: 600; color: var(--acc); border: 1px solid var(--acc); border-radius: 999px; padding: 1px 7px; margin-right: 4px; }
  .warnc { color: var(--warn); }
  .grip { display: flex; align-items: center; gap: 2px; color: var(--tx3); user-select: none; }
  .handle { cursor: grab; padding: 4px 3px; touch-action: none; }
  .mv { width: 18px; height: 22px; border: 0; background: transparent; cursor: pointer; color: var(--tx3); padding: 0; font-size: 11px; }
  .mv:hover:not(:disabled) { color: var(--tx); }
  .group { display: flex; align-items: baseline; gap: 10px; padding: 12px 12px 6px; border-bottom: 1px solid var(--line); font-size: 14px; }
  .group b { font-weight: 600; }
  .group span { color: var(--tx3); font-size: 12px; }
  .mid { display: flex; justify-content: center; text-align: center; }
  .langcell { display: flex; align-items: center; gap: 8px; }
  .tid { color: var(--tx3); font-size: 12px; }
  .codec { font-size: 12px; color: var(--tx2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .codec b { color: var(--tx); font-weight: 600; }
</style>
