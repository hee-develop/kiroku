import fs from "node:fs";
import path from "node:path";
import { appDir, launch, newPage, openMeeting, startServer } from "./lib.mjs";

const outDir = process.env.KIROKU_SHOTS_DIR ?? path.resolve(appDir, "../.local/screenshots");
fs.mkdirSync(outDir, { recursive: true });

const server = await startServer();
const browser = await launch();
const failures = [];

async function shot(name, setup, opts = {}, selector = null) {
  const { page, context, errors } = await newPage(browser, opts);
  try {
    await setup(page);
    await page.waitForTimeout(250);
    const target = path.join(outDir, `${name}.png`);
    if (selector) await page.locator(selector).first().screenshot({ path: target });
    else await page.screenshot({ path: target });
    console.log("저장:", name);
    if (errors.length && !opts.allowErrors) failures.push(`${name}: ${errors.join(" | ")}`);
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

// ---- 첫 실행, 마이크 권한, 커넥터 안내, 오류 경계 ----
for (const scheme of ["light", "dark"]) {
  const o = (query = "", extra = {}) => ({ scheme, query, ...extra });
  const side = "nav";
  await shot(`20-sidebar-idle-${scheme}`, async () => {}, o(), side);
  await shot(`21-sidebar-recording-${scheme}`, async (p) => {
    await p.click("[data-testid=start-recording]");
    await p.waitForSelector("[data-testid=recording-active]");
    await p.waitForTimeout(1500);
  }, o(), side);
  await shot(`22-sidebar-notices-${scheme}`, async () => {}, o("mic=denied"), side);
  await shot(`23-onboarding-undetermined-${scheme}`, (p) => p.waitForSelector("[data-testid=onboarding]"), o("mic=undetermined&onboarding=0"));
  await shot(`24-onboarding-denied-${scheme}`, (p) => p.waitForSelector("[data-testid=onboarding-mic-open-settings]"), o("mic=denied&onboarding=0"));
  await shot(`25-onboarding-connectors-missing-${scheme}`, (p) => p.waitForSelector("[data-testid=onboarding-prepare]"), o("connectors=missing&onboarding=0"));
  await shot(`26-settings-${scheme}`, async (p) => {
    await p.click("[data-testid=open-settings]");
    await p.waitForSelector("[data-testid=record-on-launch]");
    await p.waitForSelector("[data-testid=connector-speaker_embedding]");
  }, o());
  await shot(`27-settings-connectors-missing-${scheme}`, async (p) => {
    await p.click("[data-testid=open-settings]");
    await p.waitForSelector("[data-testid=connector-missing-transcription]");
  }, o("connectors=missing"));
  await shot(`28-error-boundary-${scheme}`, (p) => p.waitForSelector("[data-testid=error-boundary]"), o("crash=1", { allowErrors: true }));
  // 설정 아이콘: 실제 크기(16px)와 4배 확대
  await shot(`29-settings-icon-1x-${scheme}`, async () => {}, o(), "[data-testid=open-settings]");
  await shot(`30-settings-icon-4x-${scheme}`, async () => {}, o("", { scale: 4 }), "[data-testid=open-settings]");
}

await browser.close();
server.stop();
if (failures.length) {
  console.error("문제:\n" + failures.join("\n"));
  process.exit(1);
}
