// Interface language. English text is the key; FR holds the French. Missing entries show the English.
import { FR } from "./i18n.fr";

export type Lang = "en" | "fr";
export const i18n = $state({ lang: "en" as Lang });

/** Language to use for a setting: "auto" follows the system. */
export function resolveLang(setting: string): Lang {
  if (setting === "fr" || setting === "en") return setting;
  return (navigator.language || "en").toLowerCase().startsWith("fr") ? "fr" : "en";
}

/** Translates `en`, then fills `{name}` placeholders. */
export function t(en: string, vars?: Record<string, string | number>): string {
  let s = i18n.lang === "fr" ? (FR[en] ?? en) : en;
  if (vars) s = s.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m));
  return s;
}

/** "1 file" / "3 files" */
export function plural(n: number, one: string, many: string): string {
  return t(n === 1 ? one : many, { n });
}

// Messages written by the Rust side, translated by pattern. Unknown ones are shown as they are.
// The third item lists the parts that are messages themselves.
const MESSAGES: [RegExp, string, number[]?][] = [
  [/^not enough space in (.+)$/, "not enough space in {1}"],
  [/^no file can be merged$/, "no file can be merged"],
  [/^no file could be read: (.+)$/, "no file could be read: {1}", [1]],
  [/^folder not found: (.+)$/, "folder not found: {1}"],
  [/^stopped when the app was closed$/, "stopped when the app was closed"],
  [/^the app closed unexpectedly during this entry: its last file may be incomplete$/, "the app closed unexpectedly during this entry: its last file may be incomplete"],
  [/^a merge is already running$/, "a merge is already running"],
  [/^missing: (.+)$/, "missing: {1}"],
  [/^cancelled$/, "cancelled"],
  [/^done$/, "done"],
  [/^edited in place \(mkvpropedit\)$/, "edited in place (mkvpropedit)"],
  [/^no season number in the name$/, "no season number in the name"],
  [/^cannot write in (.+)$/, "cannot write in {1}"],
  [/^cannot move the settings: (.+)$/, "cannot move the settings: {1}"],
  [/^already up to date$/, "already up to date"],
  [/^a merge is running$/, "a merge is running"],
  [/^download incomplete$/, "download incomplete"],
  [/^the downloaded file does not match the release \(SHA-256\)$/, "the downloaded file does not match the release (SHA-256)"],
  [/^download failed: (.+)$/, "download failed: {1}"],
  [/^cannot replace the app: (.+)$/, "cannot replace the app: {1}"],
  [/^mkvpropedit was not found next to mkvmerge \((.+)\)$/, "mkvpropedit was not found next to mkvmerge ({1})"],
  [/^edited, but not renamed: (.+)$/, "edited, but not renamed: {1}"],
  [/^replaced$/, "replaced"],
  [/^replaced \(original in the Recycle Bin\)$/, "replaced (original in the Recycle Bin)"],
  [/^new file has (\d+) tracks instead of (\d+)$/, "new file has {1} tracks instead of {2}"],
  [/^new file lasts (\d+) s instead of (\d+) s$/, "new file lasts {1} s instead of {2} s"],
  [/^new file unreadable: (.+)$/, "new file unreadable: {1}"],
  [/^(.+) already exists, original kept$/, "{1} already exists, original kept"],
  [/^cannot move the original to the Recycle Bin: (.+)$/, "cannot move the original to the Recycle Bin: {1}"],
  [/^cannot delete the original: (.+)$/, "cannot delete the original: {1}"],
  [/^original removed but the new file is still (.+?): (.+)$/, "original removed but the new file is still {1}: {2}"],
  [/^cannot start (mkvmerge|mkvextract): (.+)$/, "cannot start {1}: {2}"],
  [/^(mkvmerge|mkvextract) failed \(exit code (.+)\)$/, "{1} failed (exit code {2})"],
  [/^nothing to extract$/, "nothing to extract"],
  [/^a track is no longer in the file$/, "a track is no longer in the file"],
  [/^mkvextract was not found next to mkvmerge \((.+)\)$/, "mkvextract was not found next to mkvmerge ({1})"],
  [/^(.+) was not written$/, "{1} was not written"],
  [/^cannot create (.+?): (.+)$/, "cannot create {1}: {2}"],
  [/^cannot run mkvmerge: (.+)$/, "cannot run mkvmerge: {1}"],
  [/^unreadable mkvmerge output: (.+)$/, "unreadable mkvmerge output: {1}"],
  [/^not a recognized media file$/, "not a recognized media file"],
  [/^mkvmerge was not found: install MKVToolNix or set its path in Settings$/, "mkvmerge was not found: install MKVToolNix or set its path in Settings"],
  [/^no MKV file in this folder$/, "no MKV file in this folder"],
  [/^no track kept$/, "no track kept"],
  [/^cannot reach GitHub: (.+)$/, "cannot reach GitHub: {1}"],
  [/^GitHub answered (.+)$/, "GitHub answered {1}"],
  [/^unreadable answer from GitHub: (.+)$/, "unreadable answer from GitHub: {1}"],
  [/^already in the output folder, not overwritten$/, "already in the output folder, not overwritten"],
  [/^nothing to change$/, "nothing to change"],
  [/^Rename: (.+)$/, "Rename: {1}", [1]],
  [/^(.+) and (.+) would both be written as (.+)$/, "{1} and {2} would both be written as {3}"],
  [/^the name pattern is empty$/, "the name pattern is empty"],
  [/^the character (.+) is not allowed in a file name$/, "the character {1} is not allowed in a file name"],
  [/^the pattern needs XX where the episode number goes$/, "the pattern needs XX where the episode number goes"],
  // "file: message" from unreadable files: translate the message part
  [/^([^:]+\.(?:mkv|mka|mks)): (.+)$/, "{1}: {2}", [2]],
];

export function tm(message: string): string {
  if (i18n.lang === "en") return message;
  for (const [re, key, nested = []] of MESSAGES) {
    const m = message.match(re);
    if (m) return (FR[key] ?? key).replace(/\{(\d)\}/g, (_, i) => (nested.includes(Number(i)) ? tm(m[Number(i)]) : m[Number(i)]));
  }
  return message;
}

/** Name of a language code in the interface language: "fr-CA" → "French (Canada)" / "français (Canada)" */
export function languageName(code: string): string {
  if (code === "und") return t("Undetermined");
  try {
    const n = new Intl.DisplayNames([i18n.lang], { type: "language" }).of(code);
    return n ? n.charAt(0).toUpperCase() + n.slice(1) : code;
  } catch {
    return code;
  }
}
