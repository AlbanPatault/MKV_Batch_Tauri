<p align="center"><img src="assets/logo.svg" width="96" alt="MKV Batch logo"></p>

<h1 align="center">MKV Batch</h1>

<p align="center">Batch remuxing for MKV files: pick the tracks to keep once, apply it to a whole season.</p>

<p align="center">
  <a href="https://github.com/AlbanPatault/MKV_Batch_Tauri/releases/latest"><b>Download for Windows</b></a>
  · Portable, single exe, no install
</p>

---

MKV Batch is a desktop front end for [mkvmerge and mkvextract](https://mkvtoolnix.download/) (MKVToolNix). It is built for the common chore of cleaning a folder of episodes. You drop the audio tracks and subtitles you don't want, fix languages, names and default flags, add external subtitle or audio files, and rename the files, all in one pass over every file.

> **About this version.** MKV Batch started as a C# / WPF app. This is a complete rewrite in **Rust** ([Tauri 2](https://tauri.app/) + Svelte), done with [Claude](https://claude.ai) (Anthropic's AI). The goal was a small, fast, portable exe with no .NET runtime to install.

![Batch page](docs/screenshots/batch.png)

## Features

- **Batch**: open one file, choose which tracks to keep, then reorder, rename and relabel them and set their default and forced flags. Apply the choice to every MKV in its folder. Each file's tracks are matched by language, or by name when languages repeat, or by number otherwise, so episodes with a different track order still come out right.
- **Folder**: every file of a folder with its own track table, for seasons where the files differ. Files that don't match the others are flagged, and you can apply one file's choices to all the files with the same tracks.
- **External tracks**: add `.srt`, `.ass`, `.sup`, `.ac3`… files that sit next to the videos (`Ep01.fr.srt`, `Ep01.en.forced.srt` → `Ep01.mkv`). Added tracks appear in the video's track table, marked *Added*, and can be ordered among its own tracks. Videos that lack a file are listed and skipped.
- **Extract**: take tracks, chapters (XML) and attachments (fonts, covers) out of one file or a whole folder with mkvextract.
- **Rename** the output files with a pattern: `Show - S01EXX` turns `show.s01e05.1080p.mkv` into `Show - S01E05.mkv`, and `Show - SXXEXX` takes the season from each name too.
- **Whole series**: with *Open folders with their subfolders* in Settings, the MKVs of `Season 1`, `Season 2`… are opened together; each season folder gets its own output.
- **Queue** several jobs and run them in a row. The queue is kept when the app is closed; nothing starts by itself at the next start. **Logs** keep the last 200 runs, with the exact command for every file.
- **Command preview** shows the mkvmerge command that will run.

### Safe by default

- Output goes to an `output` subfolder: originals are untouched, and an existing file is never overwritten.
- When **Replace the originals** is on, each new file is checked first (same tracks, same duration) before the original goes to the Recycle Bin.
- A file the merge would not change is skipped instead of being rewritten.
- Free disk space is checked before starting. Stopping a run removes the half-written file.
- When originals are replaced and only names, languages or flags change, the file is edited in place with **mkvpropedit**: a second per file instead of a full copy.
- Each run ends with a summary of the space saved (also in Logs).

### And also

- Dark and light themes, English and French.
- Taskbar progress and a Windows notification when a long batch ends.
- The computer does not go to sleep by itself during a run. The screen can still turn off.
- Optional daily check for a new release on GitHub. **Install and restart** downloads it (size and SHA-256 checked) and replaces the exe; nothing is downloaded without you.
- A short guided tour of the Batch page at first launch.

## Screenshots

| Folder | External tracks |
|---|---|
| ![Folder page](docs/screenshots/folder.png) | ![External tracks page](docs/screenshots/external.png) |
| **Extract** | **Settings** |
| ![Extract page](docs/screenshots/extract.png) | ![Settings page](docs/screenshots/settings.png) |

## Requirements

- Windows 10 or 11, 64-bit. WebView2 is already part of Windows 11 and of up-to-date Windows 10.
- [MKVToolNix](https://mkvtoolnix.download/downloads.html). MKV Batch looks for `mkvmerge.exe` next to itself, in the usual install folders, then on the `PATH`; you can also pick it in Settings. `mkvextract.exe` and `mkvpropedit.exe` are taken from the same folder.

Download `MKV-Batch.exe` from the [releases](https://github.com/AlbanPatault/MKV_Batch_Tauri/releases/latest) and run it.

### Portable by design

MKV Batch is portable out of the box: a single exe, no installer, nothing to set up. Put it anywhere and run it.

The *Portable mode* option is only about where your **preferences** (theme, language, last folder, window size and position…), queue and logs are kept. By default they are in your Windows profile, `%APPDATA%\app.mkvbatch`, so that no extra folder appears next to the exe.

*Settings › Files › Portable mode* moves preferences, queue, logs and WebView2 files to a `MKV Batch data` folder next to the exe, so they travel with the app on a USB drive. Turning it off moves them back and removes the folder.

To leave nothing in the user profile from the very first start, create an empty `MKV Batch data` folder next to the exe before running it. If you already used the app without it, `%LOCALAPPDATA%\app.mkvbatch` (WebView2 cache) remains and can be deleted.

If `settings.json` or `queue.json` is ever damaged, the app starts without it, tells you, and keeps the damaged file beside it as `settings.unreadable.json` or `queue.unreadable.json`.

If the folder cannot be written, the profile is used. On a network drive, WebView2 files stay in the profile, because WebView2 does not support network drives.

## Building from source

Prerequisites: [Rust](https://rustup.rs/), [Node.js](https://nodejs.org/) and, on Windows, the MSVC C++ build tools.

```
npm install
npm run tauri dev                                  # run the app
npm run dev                                        # UI only, in a browser, with fake data
cargo test --manifest-path src-tauri/Cargo.toml    # Rust tests (some need MKVToolNix)
npm run check && npm run check:i18n                # type check, missing French texts
npm run tauri build -- --no-bundle                 # src-tauri/target/release/mkv-batch.exe
```

Pushing a `v*` tag builds the exe on GitHub Actions and attaches it to the release; every push runs the checks and tests.

`node scripts/screenshots.mjs` retakes the screenshots above from `npm run dev`, using Microsoft Edge.

## License

[MIT](LICENSE)
