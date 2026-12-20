import fs from "node:fs";
import path from "node:path";
import { appDir, launch, newPage, openMeeting, startServer } from "./lib.mjs";

const outDir = path.resolve(appDir, "../.local/screenshots");
fs.mkdirSync(outDir, { recursive: true });

const server = await startServer();
const browser = await launch();
const failures = [];

async function shot(name, setup, opts = {}) {
  const { page, context, errors } = await newPage(browser, opts);
  try {
    await setup(page);
    await page.waitForTimeout(250);
    await page.screenshot({ path: path.join(outDir, `${name}.png`) });
    console.log("저장:", name);
    if (errors.length) failures.push(`${name}: ${errors.join(" | ")}`);
  } catch (e) {
    failures.push(`${name}: ${e.message}`);
  } finally {
    await context.close();
  }
}

await shot("01-ready-light", (p) => openMeeting(p, "mock-ready"));
await shot("02-ready-dark", (p) => openMeeting(p, "mock-ready"), { scheme: "dark" });
await shot("03-editing", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click('[data-utterance-id="u0004"] [data-testid=utterance-text]');
  await p.waitForSelector("[data-testid=utterance-editor]");
});
await shot("04-speaker-picker", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click('[data-utterance-id="u0007"] [data-testid=utterance-speaker]');
  await p.waitForSelector("[data-testid=speaker-picker]");
});
await shot("05-speaker-rename", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click('[data-testid=speaker-chip][data-speaker-id="s4"]');
  await p.waitForSelector("[data-testid=speaker-name-input]");
});
await shot("06-long-scrolled", async (p) => {
  await openMeeting(p, "mock-long");
  await p.evaluate(() => {
    const el = document.querySelector("[data-testid=transcript-scroll]");
    el.scrollTop = (el.scrollHeight - el.clientHeight) / 2;
  });
  await p.waitForTimeout(400);
});
await shot("07-processing", (p) => openMeeting(p, "mock-processing"));
await shot("08-provisional", (p) => openMeeting(p, "mock-provisional"));
await shot("09-transcription-failed", (p) => openMeeting(p, "mock-stt-failed"));
await shot("10-diarization-failed", (p) => openMeeting(p, "mock-diar-failed"));
await shot("11-audio-deleted", (p) => openMeeting(p, "mock-audio-deleted"));
await shot("12-recording", async (p) => {
  await p.click("[data-testid=start-recording]");
  await p.waitForSelector("[data-testid=recording-active]");
  await p.waitForTimeout(2200);
});
await shot("13-stop-dialog", async (p) => {
  await p.click("[data-testid=start-recording]");
  await p.waitForSelector("[data-testid=recording-active]");
  await p.waitForTimeout(1200);
  await p.click("[data-testid=stop-recording]");
  await p.waitForSelector("[data-testid=stop-dialog]");
  await p.fill("[data-testid=stop-title]", "디자인 싱크");
});
await shot("14-delete-audio-confirm", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click("[data-testid=meeting-menu]");
  await p.click("[data-testid=menu-delete-audio]");
  await p.waitForSelector("[data-testid=confirm-delete-audio]");
});
await shot("15-settings", async (p) => {
  await p.click("[data-testid=open-settings]");
  await p.waitForSelector("[data-testid=connector-speaker_embedding]");
    await p.waitForTimeout(200);
});
await shot("16-empty", async () => {}, { query: "scenario=empty" });
await shot("17-ready-900x600", (p) => openMeeting(p, "mock-ready"), { width: 900, height: 600 });

await browser.close();
server.stop();
if (failures.length) {
  console.error("문제:\n" + failures.join("\n"));
  process.exit(1);
}
