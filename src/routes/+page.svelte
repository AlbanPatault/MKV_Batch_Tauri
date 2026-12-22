<script lang="ts">
  import "../app.css";
  import { onMount, tick } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { listen } from "@tauri-apps/api/event";
  import logo from "$lib/logo.svg";
  import BatchPage from "$lib/BatchPage.svelte";
  import FolderPage from "$lib/FolderPage.svelte";
  import ExternalPage from "$lib/ExternalPage.svelte";
  import ExtractPage from "$lib/ExtractPage.svelte";
  import QueuePage from "$lib/QueuePage.svelte";
  import LogsPage from "$lib/LogsPage.svelte";
  import { queue, listenToQueue, loadQueue, keepQueue } from "$lib/queue.svelte";
  import { ui, type Page } from "$lib/ui.svelte";
  import { listenToRuns } from "$lib/run.svelte";
  import { api, type Settings, type UpdateInfo } from "$lib/api";
  import { t, tm, i18n, resolveLang } from "$lib/i18n.svelte";

  let settings = $state<Settings | null>(null);
  let mkvmerge = $state<{ path: string; version: string } | null>(null);
  let mkvmergeError = $state("");

  listenToRuns();
  listenToQueue();
  $effect(keepQueue);
  let waiting = $derived(queue.items.filter((i) => i.state === "waiting").length);

  async function checkMkvmerge() {
    try {
      mkvmerge = await api.mkvmergeInfo();
      mkvmergeError = "";
    } catch (e) {
      mkvmerge = null;
      mkvmergeError = String(e);
    }
  }

  let update = $state<UpdateInfo | null>(null);
  let updateError = $state("");
  let checking = $state(false);
  let updateDismissed = $state(false);

  async function checkUpdate(manual: boolean) {
    checking = true;
    updateError = "";
    try {
      update = await api.checkUpdate();
      if (manual) updateDismissed = false;
    } catch (e) {
      // At startup a failure (offline…) stays silent
      if (manual) updateError = String(e);
    } finally {
      checking = false;
    }
  }

  // New version: downloaded, checked, put in place of the exe, then the app restarts
  let installing = $state(false);
  let installError = $state("");
  async function installUpdate() {
    installing = true;
    installError = "";
    try {
      await api.installUpdate();
    } catch (e) {
      installError = String(e);
      installing = false;
    }
  }

  // Portable mode: data next to the exe. Changing it moves the data and restarts the app
  let storage = $state<{ portable: boolean; folder: string } | null>(null);
  let switching = $state(false);
  let storageError = $state("");
  api.storageInfo().then((s) => (storage = s)).catch(() => {});
  async function setPortable(on: boolean) {
    switching = true;
    storageError = "";
    try {
      clearTimeout(saveTimer);
      await api.saveSettings($state.snapshot(settings!));
      await api.setPortable(on);
    } catch (e) {
      storageError = String(e);
      switching = false;
    }
  }

  // Files of the app that could not be read at startup: said once, they are kept under another name
  let unreadable = $state<{ what: "settings" | "queue"; kept: string }[]>([]);

  // Closing the window during a merge: Rust holds the window and asks here
  let confirmClose = $state(false);
  listen("close-requested", () => (confirmClose = true));

  onMount(async () => {
    settings = await api.getSettings();
    // Shown once the page with its theme is drawn
    await tick();
    requestAnimationFrame(() => api.windowReady());
    checkMkvmerge();
    await loadQueue();
    unreadable = await api.unreadableFiles();
    // At most once a day
    if (settings.checkUpdates && Date.now() / 1000 - settings.lastUpdateCheck > 86400) checkUpdate(false);
  });

  $effect(() => {
    if (!settings) return;
    i18n.lang = resolveLang(settings.language);
    document.documentElement.lang = i18n.lang;
    api.setUiLanguage(i18n.lang).catch(() => {});
  });

  // Settings are remembered: saved shortly after any change
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    if (!settings) return;
    const snapshot = $state.snapshot(settings);
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => api.saveSettings(snapshot), 400);
  });

  async function setMkvmergePath(path: string) {
    if (!settings) return;
    settings.mkvmergePath = path;
    await api.saveSettings($state.snapshot(settings));
    checkMkvmerge();
  }

  async function chooseMkvmerge() {
    const p = await open({ filters: [{ name: "mkvmerge", extensions: ["exe", ""] }] });
    if (typeof p === "string") setMkvmergePath(p);
  }

  const NAV: { id: Page; label: string; icon: string }[] = [
    { id: "batch", label: "Batch", icon: '<rect x="3" y="5" width="18" height="14" rx="2"></rect><path d="M10 9.5l5 2.5-5 2.5z"></path>' },
    { id: "folder", label: "Folder", icon: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"></path>' },
    { id: "external", label: "External", icon: '<rect x="3" y="5" width="18" height="14" rx="2"></rect><path d="M7 13h4M13 13h4M7 16h7"></path>' },
    { id: "extract", label: "Extract", icon: '<rect x="3" y="5" width="18" height="14" rx="2"></rect><path d="M12 8.5v6M9 11.5l3 3 3-3"></path>' },
  ];
  const NAV_BOTTOM: { id: Page; label: string; icon: string }[] = [
    { id: "queue", label: "Queue", icon: '<path d="M4 6h16M4 12h16M4 18h10"></path>' },
    { id: "logs", label: "Logs", icon: '<path d="M6 3h9l4 4v14H6z"></path><path d="M9 11h7M9 15h7"></path>' },
    { id: "settings", label: "Settings", icon: '<circle cx="12" cy="12" r="3"></circle><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1"></path>' },
  ];
</script>

<div class="app {settings?.theme ?? 'dark'}">
  <nav>
    <img class="logo" src={logo} alt="MKV Batch" title="MKV Batch" />
    {#each NAV as n (n.id)}
      <button class="nav" class:on={ui.page === n.id} onclick={() => (ui.page = n.id)} aria-current={ui.page === n.id}>
        <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">{@html n.icon}</svg>{t(n.label)}
      </button>
    {/each}
    <span style="flex: 1"></span>
    {#each NAV_BOTTOM as n (n.id)}
      <button class="nav" class:on={ui.page === n.id} onclick={() => (ui.page = n.id)} aria-current={ui.page === n.id}>
        <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">{@html n.icon}</svg>{t(n.label)}
        {#if n.id === "queue" && waiting}<span class="count" aria-label={t("{n} waiting", { n: waiting })}>{waiting}</span>{/if}
      </button>
    {/each}
  </nav>

  <main>
    {#if update?.newer && !updateDismissed}
      <div class="updatebar" role="status">
        <span style="flex: 1">{t("MKV Batch {v} is available (you have {cur}).", { v: update.latest ?? "", cur: update.current })}</span>
        {#if installError}<span style="color: var(--err)">{tm(installError)}</span>{/if}
        <button class="btn ghost" onclick={() => api.openReleasesPage()}>{t("What's new")}</button>
        <button class="btn pri" onclick={installUpdate} disabled={installing}>{installing ? t("Installing…") : t("Install and restart")}</button>
        <button class="btn ghost" onclick={() => (updateDismissed = true)} disabled={installing}>{t("Later")}</button>
      </div>
    {/if}
    {#each unreadable as u (u.what)}
      <div class="warnbar" role="alert">
        <span style="overflow-wrap: anywhere">{u.what === "settings" ? t("The settings could not be read: the default ones are used.") : t("The queue of last time could not be read in full.")}
          {u.kept ? t("The damaged file is kept: {file}", { file: u.kept }) : ""}</span>
        <button class="btn" onclick={() => (unreadable = unreadable.filter((x) => x !== u))}>{t("Dismiss")}</button>
      </div>
    {/each}
    {#if mkvmergeError && ui.page !== "settings"}
      <div class="warnbar" role="alert">
        {tm(mkvmergeError)}
        <button class="btn" onclick={() => (ui.page = "settings")}>{t("Settings")}</button>
      </div>
    {/if}

    {#if settings}
      <!-- Merge pages stay mounted so their files and a running merge survive switching pages -->
      <div class="page" class:hidden={ui.page !== "batch"}>
        <BatchPage bind:settings active={ui.page === "batch"} />
      </div>
      <div class="page" class:hidden={ui.page !== "folder"}>
        <FolderPage bind:settings active={ui.page === "folder"} />
      </div>
      <div class="page" class:hidden={ui.page !== "external"}>
        <ExternalPage bind:settings active={ui.page === "external"} />
      </div>
      <div class="page" class:hidden={ui.page !== "extract"}>
        <ExtractPage bind:settings active={ui.page === "extract"} />
      </div>
      <div class="page" class:hidden={ui.page !== "queue"}>
        <QueuePage />
      </div>
      <div class="page" class:hidden={ui.page !== "logs"}>
        <LogsPage active={ui.page === "logs"} />
      </div>
    {/if}

    {#if ui.page === "settings" && settings}
      <h1>{t("Settings")}</h1>
      <div class="sets">
        <div class="col">
        <section>
          <h2>MKVToolNix</h2>
          <div class="card grp">
            <div class="set">
              <div style="flex: 1; min-width: 0">
                <div class="t">mkvmerge</div>
                {#if mkvmerge}
                  <div class="d">{mkvmerge.version}<br /><span class="mono">{mkvmerge.path}</span></div>
                {:else}
                  <div class="d" style="color: var(--err)">{mkvmergeError ? tm(mkvmergeError) : t("checking…")}</div>
                {/if}
                <div class="d">{t("mkvextract, used by Extract, is taken from the same folder.")}</div>
              </div>
              {#if settings.mkvmergePath}
                <button class="btn ghost" onclick={() => setMkvmergePath("")}>{t("Find automatically")}</button>
              {/if}
              <button class="btn" onclick={chooseMkvmerge}>{t("Choose mkvmerge…")}</button>
            </div>
          </div>
        </section>

        <section>
          <h2>{t("Files")}</h2>
          <div class="card grp">
            <div class="set">
              <div style="flex: 1"><div class="t">{t("Send replaced originals to the Recycle Bin")}</div>
                <div class="d">{t("Safer, but they keep taking space on the drive until the Recycle Bin is emptied. Off: deleted for good once the new file is checked.")}</div></div>
              <button class="tog" class:on={settings.useRecycleBin} aria-label={t("Send replaced originals to the Recycle Bin")}
                onclick={() => (settings!.useRecycleBin = !settings!.useRecycleBin)}><span></span></button>
            </div>
            <div class="set">
              <div style="flex: 1"><div class="t">{t("Open folders with their subfolders")}</div>
                <div class="d">{t("For a whole series: the MKVs of Season 1, Season 2… are listed together. Each folder gets its own output subfolder; rename with \"Show - SXXEXX\" to keep the seasons apart.")}</div></div>
              <button class="tog" class:on={settings.subfolders} aria-label={t("Open folders with their subfolders")}
                onclick={() => (settings!.subfolders = !settings!.subfolders)}><span></span></button>
            </div>
            {#if storage}
              <div class="set">
                <div style="flex: 1; min-width: 0"><div class="t">{t("Portable mode")}</div>
                  <div class="d">{storage.portable
                    ? t("On: settings, queue and logs are kept next to the app. Turning it off moves them to your Windows profile and removes the folder.")
                    : t("Off: settings, queue and logs are kept in your Windows profile. Turning it on moves them to a \"MKV Batch data\" folder next to the app, to carry it on a USB drive.")}</div>
                  <div class="d" style="overflow-wrap: anywhere">{storage.folder}</div>
                  {#if storageError}<div class="d" style="color: var(--err)">{tm(storageError)}</div>{/if}</div>
                <button class="btn" onclick={() => setPortable(!storage!.portable)} disabled={switching}>{storage.portable ? t("Turn off and restart") : t("Turn on and restart")}</button>
              </div>
            {/if}
          </div>
        </section>

        <section>
          <h2>{t("Help")}</h2>
          <div class="card grp">
            <div class="set">
              <div style="flex: 1"><div class="t">{t("Batch tour")}</div><div class="d">{t("The short guide shown at first launch.")}</div></div>
              <button class="btn" onclick={() => { settings!.tourDone = false; ui.page = "batch"; }}>{t("Show it again")}</button>
            </div>
          </div>
        </section>
        </div>
        <div class="col">
        <section>
          <h2>{t("Appearance")}</h2>
          <div class="card grp">
            <div class="set">
              <span class="t" style="flex: 1">{t("Theme")}</span>
              <span class="seg">
                <button class:on={settings.theme === "dark"} onclick={() => (settings!.theme = "dark")}>{t("Dark")}</button>
                <button class:on={settings.theme === "light"} onclick={() => (settings!.theme = "light")}>{t("Light")}</button>
              </span>
            </div>
            <div class="set">
              <span class="t" style="flex: 1">{t("Language")}</span>
              <span class="seg">
                <button class:on={settings.language === "auto"} onclick={() => (settings!.language = "auto")}>{t("Same as Windows")}</button>
                <button class:on={settings.language === "en"} onclick={() => (settings!.language = "en")}>English</button>
                <button class:on={settings.language === "fr"} onclick={() => (settings!.language = "fr")}>Français</button>
              </span>
            </div>
          </div>
        </section>

        <section>
          <h2>{t("Notifications and updates")}</h2>
          <div class="card grp">
            <div class="set">
              <div style="flex: 1"><div class="t">{t("Notify when a batch ends")}</div><div class="d">{t("Windows notification, useful when the app is in the background.")}</div></div>
              <button class="tog" class:on={settings.notify} aria-label={t("Notify when a batch ends")}
                onclick={() => (settings!.notify = !settings!.notify)}><span></span></button>
            </div>
            <div class="set">
              <div style="flex: 1">
                <div class="t">{t("Check for updates at startup")}</div>
                <div class="d">
                  {#if checking}{t("checking…")}
                  {:else if installError}<span style="color: var(--err)">{tm(installError)}</span>
                  {:else if updateError}<span style="color: var(--err)">{tm(updateError)}</span>
                  {:else if update?.newer}<span style="color: var(--acc)">{t("Version {v} is available.", { v: update.latest ?? "" })}</span>
                  {:else if update}{t("Version {cur} is up to date.", { cur: update.current })}
                  {:else}{t("Once a day, on GitHub. Nothing is downloaded without you.")}{/if}
                </div>
              </div>
              {#if update?.newer}<button class="btn pri" onclick={installUpdate} disabled={installing}>{installing ? t("Installing…") : t("Install and restart")}</button>{/if}
              <button class="btn" onclick={() => checkUpdate(true)} disabled={checking}>{t("Check now")}</button>
              <button class="tog" class:on={settings.checkUpdates} aria-label={t("Check for updates at startup")}
                onclick={() => (settings!.checkUpdates = !settings!.checkUpdates)}><span></span></button>
            </div>
          </div>
        </section>
        </div>
      </div>
    {/if}
  </main>

  {#if confirmClose}
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="close-title">
      <div class="card box">
        <div class="t" id="close-title">{t("A merge is running")}</div>
        <div class="d">{t("Quitting stops it: the file being written is deleted, its original is kept. Files already done stay done.")}
          {waiting && queue.kept ? t("Entries waiting in the queue are kept for next time.") : ""}</div>
        <div style="display: flex; gap: 8px; justify-content: flex-end">
          <button class="btn" onclick={() => (confirmClose = false)}>{t("Keep running")}</button>
          <button class="btn danger" onclick={() => api.quitApp()}>{t("Stop and quit")}</button>
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .app { height: 100vh; display: flex; background: var(--win); color: var(--tx); }
  nav { width: 76px; flex: none; background: var(--rail); border-right: 1px solid var(--line); display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 8px 0; }
  main { flex: 1; min-width: 0; display: flex; flex-direction: column; padding: 18px 22px 14px; gap: 14px; overflow: auto; }
  /* Fills the window when it is tall enough; the page scrolls only below that */
  .page { flex: 1 1 0; min-height: 600px; display: flex; flex-direction: column; gap: 14px; }
  .page.hidden { display: none; }
  h1 { margin: 0; font-size: 24px; font-weight: 600; }
  .soon { padding: 20px; color: var(--tx2); line-height: 1.6; }
  /* Two columns on a wide window, one below */
  .sets { display: grid; grid-template-columns: 1fr 1fr; gap: 18px 22px; align-items: start; }
  @media (max-width: 1100px) { .sets { grid-template-columns: 1fr; } }
  .col { display: flex; flex-direction: column; gap: 18px; min-width: 0; }
  .sets h2 { margin: 0 0 6px 2px; font-size: 12px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.06em; color: var(--tx3); }
  .grp { padding: 0; overflow: hidden; }
  .set { padding: 12px 14px; display: flex; align-items: center; gap: 12px; }
  .set + .set { border-top: 1px solid var(--line); }
  .set .d { margin-top: 2px; }
  .t { font-weight: 600; font-size: 14px; }
  .d { color: var(--tx3); font-size: 13px; }
  .count { position: absolute; top: 6px; right: 10px; min-width: 18px; height: 18px; border-radius: 9px; background: var(--acc); color: var(--accTx); font-size: 11px; font-weight: 700; display: flex; align-items: center; justify-content: center; }
  .logo { width: 36px; height: 36px; margin: 4px 0 10px; }
  .modal { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.5); display: flex; align-items: center; justify-content: center; z-index: 10; }
  .box { width: 440px; padding: 18px; display: flex; flex-direction: column; gap: 12px; }
  .updatebar { display: flex; align-items: center; gap: 10px; padding: 8px 12px; border: 1px solid var(--acc); border-radius: 8px; font-size: 13px; flex-shrink: 0; }
  .warnbar { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 8px 12px; border: 1px solid var(--warn); color: var(--warn); border-radius: 8px; font-size: 13px; }
</style>
