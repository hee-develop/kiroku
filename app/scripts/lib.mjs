import { spawn } from "node:child_process";
import { chromium, webkit } from "playwright";
import { fileURLToPath } from "node:url";
import path from "node:path";

export const appDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const PORT = Number(process.env.KIROKU_MOCK_PORT ?? 14210);
export const BASE = `http://localhost:${PORT}`;
export const NOW = "2026-12-18T16:30:00+09:00";

export async function startServer() {
  const proc = spawn("pnpm", ["exec", "vite", "--port", String(PORT), "--strictPort"], {
    cwd: appDir,
    env: { ...process.env, VITE_MOCK: "1" },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let log = "";
  proc.stdout.on("data", (d) => (log += d));
  proc.stderr.on("data", (d) => (log += d));
  const deadline = Date.now() + 30000;
  for (;;) {
    try {
      const res = await fetch(BASE);
      if (res.ok) break;
    } catch {}
    if (Date.now() > deadline) {
      proc.kill();
      throw new Error(`개발 서버가 시작되지 않았습니다.\n${log}`);
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  return { stop: () => proc.kill() };
}

// 브라우저 엔진: "chrome"(설치된 Chrome, 기본값) 또는 "webkit"(macOS 웹뷰와 같은 엔진).
// 환경 변수 KIROKU_BROWSER 로 선택한다.
export const BROWSER = process.env.KIROKU_BROWSER ?? "chrome";

export async function launch(kind = BROWSER) {
  if (kind === "webkit") {
    try {
      return await webkit.launch();
    } catch (e) {
      throw new Error(`Playwright WebKit을 열지 못했습니다(pnpm exec playwright install webkit): ${e.message}`);
    }
  }
  try {
    return await chromium.launch({ channel: "chrome", args: ["--autoplay-policy=no-user-gesture-required"] });
  } catch (e) {
    throw new Error(`설치된 Chrome을 열지 못했습니다: ${e.message}`);
  }
}

export async function newPage(browser, { width = 1280, height = 800, scheme = "light", query = "", wait = true, scale = 1 } = {}) {
  const context = await browser.newContext({
    viewport: { width, height },
    colorScheme: scheme,
    timezoneId: "Asia/Seoul",
    locale: "ko-KR",
    deviceScaleFactor: scale,
  });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  const q = new URLSearchParams({ now: NOW, latency: "10", ...Object.fromEntries(new URLSearchParams(query)) });
  await page.goto(`${BASE}/?${q}`);
  if (wait) await page.waitForSelector("[data-testid=start-recording], [data-testid=recording-active], [data-testid=error-boundary]");
  return { page, context, errors };
}

export async function openMeeting(page, id) {
  await page.click(`[data-meeting-id="${id}"]`);
  await page.waitForSelector(`[data-testid=meeting-view][data-meeting-id="${id}"]`);
  await page.waitForTimeout(250);
}
