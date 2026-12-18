// Lists the texts passed to t() that have no French translation. Run: node check-i18n.mjs
import { readFileSync, readdirSync } from "node:fs";
const files = ["src/lib", "src/routes"].flatMap((d) => readdirSync(d).map((f) => `${d}/${f}`)).filter((f) => /\.(svelte|ts)$/.test(f));
const fr = readFileSync("src/lib/i18n.fr.ts", "utf8");
const has = new Set([...fr.matchAll(/^\s*"((?:[^"\\]|\\.)*)":/gm)].map((m) => m[1]));
const missing = new Set();
for (const f of files) {
  const s = readFileSync(f, "utf8");
  for (const m of s.matchAll(/\bt\(\s*"((?:[^"\\]|\\.)*)"/g)) if (!has.has(m[1])) missing.add(m[1]);
  if (f.endsWith("i18n.svelte.ts")) for (const m of s.matchAll(/\/, "((?:[^"\\]|\\.)*)"/g)) if (!has.has(m[1])) missing.add(m[1]);
}
// Texts translated through a variable
for (const k of ["Video", "Audio", "Subtitles", "Batch", "Folder", "External", "Queue", "Logs", "Settings",
  "Going to sleep in {n} s — the queue is finished", "Shutting down in {n} s — the queue is finished",
  "replace originals (Recycle Bin)", "replace originals (deleted)", "output subfolder"]) if (!has.has(k)) missing.add(k);
if (missing.size) {
  console.log(`Missing French for ${missing.size} text(s):\n` + [...missing].join("\n"));
  process.exit(1);
}
console.log(`French covers all ${has.size} texts.`);
