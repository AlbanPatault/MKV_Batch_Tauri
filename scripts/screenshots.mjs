// README screenshots from the dev server with its fake data (devmock): run `npm run dev`, then `node scripts/screenshots.mjs`.
// Uses the installed Microsoft Edge through playwright-core (no browser download).
import { chromium } from "playwright-core";

const url = process.env.URL ?? "http://127.0.0.1:1420";
const out = "docs/screenshots";
const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1600, height: 960 }, locale: "en-US" });
const nav = (name) => page.locator("nav button", { hasText: name }).first().click();
const lastFolder = () => page.locator(".page:not(.hidden) .cap + button").first().click();
const shot = async (name) => {
  await page.waitForTimeout(500);
  await page.screenshot({ path: `${out}/${name}.png` });
  console.log(`${out}/${name}.png`);
};

await page.goto(url);

// Batch: first launch shows the tour; skip it once a file is open
await lastFolder();
await page.getByText("Skip the tour").click();
await shot("batch");

await nav("Folder");
await lastFolder();
await page.locator(".page:not(.hidden) .fhead").first().click();
await shot("folder");

await nav("External");
await lastFolder();
await shot("external");

await nav("Extract");
await lastFolder();
// Tick French audio, both French subtitles and the chapters
const ticks = page.locator(".page:not(.hidden) button.chk");
for (const i of [1, 4, 5, 10]) await ticks.nth(i).click();
await shot("extract");

await nav("Settings");
await shot("settings");

await browser.close();
