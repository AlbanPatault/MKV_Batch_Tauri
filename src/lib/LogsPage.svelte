<script lang="ts">
  import { t, tm, i18n } from "./i18n.svelte";
  // Logs: every run, newest first, with what happened to each file.
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { api, formatBytes, formatDuration, sizeChange, type RunLog, type FileLog } from "./api";

  let { active = false }: { active?: boolean } = $props();

  let logs = $state<RunLog[]>([]);
  let selectedId = $state<number | null>(null);
  let problemsOnly = $state(false);
  let confirmClear = $state(false);
  let copied = $state("");
  let error = $state("");

  const hasProblem = (l: RunLog) => !!l.error || (l.finished?.failed ?? 0) > 0 || l.files.some((f) => !f.ok || f.warnings?.length);
  let shown = $derived(problemsOnly ? logs.filter(hasProblem) : logs);
  let selected = $derived(logs.find((l) => l.id === selectedId) ?? shown[0]);

  async function refresh() {
    try {
      logs = await api.listLogs();
      error = "";
    } catch (e) {
      error = tm(String(e));
    }
  }

  onMount(() => {
    refresh();
    const un = listen("log-added", refresh);
    return () => { un.then((f) => f()); };
  });
  // Reload when the page is shown again
  $effect(() => { if (active) refresh(); });

  async function clearAll() {
    await api.clearLogs();
    confirmClear = false;
    selectedId = null;
    await refresh();
  }

  const date = (id: number) => new Date(id).toLocaleString(i18n.lang, { dateStyle: "medium", timeStyle: "short" });

  function savedLine(l: RunLog): string {
    const c = sizeChange(l.finished?.bytesIn, l.finished?.bytesOut);
    if (!c) return "";
    return ` · ${formatBytes(l.finished!.bytesIn!)} → ${formatBytes(l.finished!.bytesOut!)} (${c.saved ? t("{size} saved (−{pct}%)", { size: c.amount, pct: c.pct }) : t("{size} bigger (+{pct}%)", { size: c.amount, pct: c.pct })})`;
  }

  function summary(l: RunLog): { text: string; color: string } {
    if (l.error) return { text: t("not run"), color: "var(--err)" };
    const f = l.finished;
    if (!f) return { text: t("interrupted"), color: "var(--warn)" };
    const warned = l.files.filter((x) => x.ok && x.warnings?.length).length;
    const parts = [t("{n} ok", { n: f.succeeded })];
    if (f.failed) parts.push(t("{n} failed", { n: f.failed }));
    if (warned) parts.push(t("{n} with warnings", { n: warned }));
    if (f.cancelled) parts.push(t("stopped"));
    return { text: parts.join(" · "), color: f.failed ? "var(--err)" : warned || f.cancelled ? "var(--warn)" : "var(--ok)" };
  }

  function fileState(f: FileLog) {
    if (!f.ok) return f.message === "cancelled" ? { icon: "■", color: "var(--tx3)" } : { icon: "✗", color: "var(--err)" };
    return f.warnings?.length ? { icon: "!", color: "var(--warn)" } : { icon: "✓", color: "var(--ok)" };
  }

  const base = (p: string) => p.split(/[\\/]/).pop() ?? p;
  // Logs are written in English by Rust; their labels are translated when shown
  const sourceText = (s: string) => s.split(" · ").map((x) => t(x)).join(" · ");
  function optionsLine(o: string): string {
    return o.split(" · ").map((part) => {
      let m = part.match(/^output to (.+)$/);
      if (m) return t("to {folder}", { folder: m[1] });
      m = part.match(/^renamed "(.+)"$/);
      if (m) return t("renamed “{pattern}”", { pattern: m[1] });
      return t(part);
    }).join(" · ");
  }

  function report(l: RunLog): string {
    const lines = [
      `MKV Batch — ${l.source} — ${date(l.id)}`,
      `Folder: ${l.folder}`,
      `Options: ${l.options}`,
      `mkvmerge: ${l.mkvmerge}`,
    ];
    if (l.error) lines.push(`Not run: ${l.error}`);
    if (l.finished) lines.push(`Result: ${summary(l).text}, in ${formatDuration(l.finished.elapsedSecs)}${savedLine(l)}`);
    for (const f of l.files) {
      lines.push("", `${f.ok ? "OK  " : "FAIL"} ${f.file} → ${f.output} (${formatDuration(f.secs ?? 0)}): ${f.message}`);
      for (const w of f.warnings ?? []) lines.push(`     warning: ${w}`);
      lines.push(`     ${f.command}`);
    }
    return lines.join("\n");
  }

  async function copy(text: string, what: string) {
    try {
      await navigator.clipboard.writeText(text);
      copied = what;
      setTimeout(() => (copied = ""), 2000);
    } catch (e) {
      error = t("Could not copy: {error}", { error: String(e) });
    }
  }
</script>

<div class="head">
  <h1>{t("Logs")}</h1>
  <span class="d">{t("What each run did, kept on this computer (last 200 runs)")}</span>
  <span style="flex: 1"></span>
  <span class="seg">
    <button class:on={!problemsOnly} onclick={() => (problemsOnly = false)}>{t("All")}</button>
    <button class:on={problemsOnly} onclick={() => (problemsOnly = true)}>{t("With problems")}</button>
  </span>
  <button class="btn" onclick={() => api.openLogsFolder().catch((e) => (error = String(e)))}>{t("Open folder")}</button>
  {#if confirmClear}
    <span class="d">{t("Delete all logs?")}</span>
    <button class="btn danger" onclick={clearAll}>{t("Delete")}</button>
    <button class="btn" onclick={() => (confirmClear = false)}>{t("Keep")}</button>
  {:else}
    <button class="btn danger" onclick={() => (confirmClear = true)} disabled={!logs.length}>{t("Clear")}</button>
  {/if}
</div>

{#if error}
  <div class="msg err" role="alert">{error}<button class="lnk" onclick={() => (error = "")}>{t("Dismiss")}</button></div>
{/if}

{#if !shown.length}
  <div class="card empty">
    <div class="t">{logs.length ? t("No run with problems") : t("No run yet")}</div>
    <div class="d">{t("Each merge started from Batch, Folder, External tracks or the Queue is recorded here: files, results, mkvmerge warnings and the exact command.")}</div>
  </div>
{:else}
  <div class="split">
    <div class="card runs" role="listbox" aria-label={t("Runs")}>
      {#each shown as l (l.id)}
        {@const s = summary(l)}
        <button class="run" class:on={selected?.id === l.id} role="option" aria-selected={selected?.id === l.id} onclick={() => (selectedId = l.id)}>
          <span class="r1"><span class="pill">{sourceText(l.source)}</span><span class="d">{date(l.id)}</span></span>
          <span class="fold" title={l.folder}>{l.folder || "—"}</span>
          <span class="sm" style="color: {s.color}">{s.text}</span>
        </button>
      {/each}
    </div>

    {#if selected}
      {@const l = selected}
      <div class="card detail">
        <div class="dh">
          <div class="info">
            <div class="t">{sourceText(l.source)} · {date(l.id)}</div>
            <div class="d ell" title={l.folder}>{l.folder}</div>
            <div class="d">{optionsLine(l.options)}{l.finished ? ` · ${formatDuration(l.finished.elapsedSecs)}` : ""}{savedLine(l)}</div>
          </div>
          <button class="btn" onclick={() => copy(report(l), "report")}>{copied === "report" ? t("Copied") : t("Copy report")}</button>
        </div>
        {#if l.error}
          <div class="msg err">{t("Not run: {error}", { error: tm(l.error) })}</div>
        {:else if !l.finished}
          <div class="msg warnm">{t("The app was closed during this run; files after the last one listed were not merged.")}</div>
        {/if}
        <div class="files">
          {#each l.files as f (f.index)}
            {@const st = fileState(f)}
            <details class="file">
              <summary>
                <span class="ic" style="color: {st.color}">{st.icon}</span>
                <span class="fn" title={f.file}>{f.file}</span>
                <span class="d ell" title={f.output}>→ {base(f.output)}</span>
                <span class="msgtxt" style="color: {f.ok ? 'var(--tx2)' : st.color}" title={tm(f.message)}>{tm(f.message)}</span>
                <span class="d" title={t("Size before → after")}>{f.bytesIn && f.bytesOut ? `${formatBytes(f.bytesIn)} → ${formatBytes(f.bytesOut)}` : ""}</span>
                <span class="d">{formatDuration(f.secs ?? 0)}</span>
              </summary>
              <div class="more">
                {#each f.warnings ?? [] as w}<div class="w">⚠ {w}</div>{/each}
                <div class="d">{t("Output:")} {f.output}</div>
                <div class="cmd mono">{f.command}</div>
                <button class="lnk" onclick={() => copy(f.command, `cmd${f.index}`)}>{copied === `cmd${f.index}` ? t("Copied") : t("Copy command")}</button>
              </div>
            </details>
          {/each}
        </div>
      </div>
    {/if}
  </div>
{/if}

<style>
  .head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; flex-shrink: 0; }
  h1 { margin: 0 4px 0 0; font-size: 24px; font-weight: 600; }
  .d { color: var(--tx3); font-size: 13px; }
  .t { font-weight: 600; font-size: 14px; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .msg { padding: 8px 12px; border-radius: 8px; font-size: 13px; display: flex; gap: 12px; align-items: center; justify-content: space-between; flex-shrink: 0; }
  .msg.err { border: 1px solid var(--err); color: var(--err); }
  .msg.warnm { border: 1px solid var(--warn); color: var(--warn); }
  .empty { padding: 24px; display: flex; flex-direction: column; gap: 8px; }
  .split { flex: 1 1 0; min-height: 300px; display: grid; grid-template-columns: 300px minmax(0, 1fr); gap: 12px; }
  .runs { overflow: auto; display: flex; flex-direction: column; }
  .run { display: flex; flex-direction: column; gap: 3px; padding: 10px 12px; border: 0; border-bottom: 1px solid var(--line); background: transparent; color: var(--tx); text-align: left; cursor: pointer; font: inherit; }
  .run:hover { background: var(--card2); }
  .run.on { background: var(--card2); box-shadow: inset 3px 0 0 var(--acc); }
  .r1 { display: flex; gap: 8px; align-items: center; }
  .fold { font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sm { font-size: 12px; }
  .detail { display: flex; flex-direction: column; gap: 10px; padding: 14px; min-height: 0; }
  .dh { display: flex; gap: 12px; align-items: flex-start; }
  .info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .files { overflow: auto; flex: 1 1 0; min-height: 0; border-top: 1px solid var(--line); }
  .file { border-bottom: 1px solid var(--line); }
  .file summary { display: grid; grid-template-columns: 18px minmax(0, 1.2fr) minmax(0, 1fr) minmax(0, 1.2fr) 130px 60px; gap: 10px; align-items: center; padding: 7px 4px; cursor: pointer; list-style: none; font-size: 13px; }
  .file summary::-webkit-details-marker { display: none; }
  .file[open] summary { background: var(--card2); }
  .ic { font-weight: 700; text-align: center; }
  .fn { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .msgtxt { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .more { padding: 8px 4px 12px 32px; display: flex; flex-direction: column; gap: 6px; align-items: flex-start; }
  .w { color: var(--warn); font-size: 13px; }
  .cmd { font-size: 12px; color: var(--tx2); background: var(--bg); border-radius: 6px; padding: 8px; white-space: pre-wrap; word-break: break-all; width: 100%; box-sizing: border-box; user-select: text; }
</style>
