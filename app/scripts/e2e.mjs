import assert from "node:assert/strict";
import { launch, newPage, openMeeting, startServer } from "./lib.mjs";

const server = await startServer();
const browser = await launch();
const results = [];

async function test(name, fn, opts) {
  if (process.env.ONLY && !name.includes(process.env.ONLY)) return;
  const { page, context, errors } = await newPage(browser, opts);
  try {
    await fn(page);
    const real = errors.filter((e) => !e.includes("favicon"));
    assert.equal(real.length, 0, `콘솔 오류: ${real.join(" | ")}`);
    results.push([name, true]);
    console.log("통과:", name);
  } catch (e) {
    results.push([name, false]);
    console.log("실패:", name, "\n   ", String(e.message).split("\n").slice(0, 4).join("\n    "));
  } finally {
    await context.close();
  }
}

const row = (id) => `[data-utterance-id="${id}"]`;
const text = (page, sel) => page.locator(sel).first().innerText();

await test("문장 수정: 저장하면 수정됨 표시가 붙는다", async (p) => {
  await openMeeting(p, "mock-ready");
  assert.equal(await p.locator(`${row("u0004")} [data-testid=edited-mark]`).count(), 0);
  await p.click(`${row("u0004")} [data-testid=utterance-text]`);
  await p.fill("[data-testid=utterance-editor]", "수정한 문장입니다.");
  await p.keyboard.press("Enter");
  await p.waitForSelector(`${row("u0004")} [data-testid=edited-mark]`);
  assert.ok((await text(p, `${row("u0004")} [data-testid=utterance-text]`)).includes("수정한 문장입니다."));
});

await test("문장 수정: Esc로 취소한다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click(`${row("u0004")} [data-testid=utterance-text]`);
  await p.fill("[data-testid=utterance-editor]", "저장되면 안 됩니다");
  await p.keyboard.press("Escape");
  await p.waitForSelector("[data-testid=utterance-editor]", { state: "detached" });
  assert.ok(!(await text(p, row("u0004"))).includes("저장되면 안 됩니다"));
});

await test("화자 변경: 목록에서 이 회의의 다른 화자를 선택한다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click(`${row("u0007")} [data-testid=utterance-speaker]`);
  await p.click('[data-testid="speaker-option-s:s2"]');
  await p.waitForFunction(() => document.querySelector('[data-utterance-id="u0007"] [data-testid=utterance-speaker]')?.textContent === "이서연");
  assert.equal(await p.locator(`${row("u0007")} [data-testid=utterance-speaker]`).getAttribute("data-low"), "false");
});

await test("화자 변경: 새 이름으로 화자를 추가한다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click(`${row("u0010")} [data-testid=utterance-speaker]`);
  await p.fill("[data-testid=speaker-search]", "한도윤");
  await p.click("[data-testid=speaker-create]");
  await p.waitForFunction(() => document.querySelector('[data-utterance-id="u0010"] [data-testid=utterance-speaker]')?.textContent === "한도윤");
  const names = await p.locator("[data-testid=speaker-chip]").allInnerTexts();
  assert.ok(names.includes("한도윤"), names.join(","));
});

await test("화자 이름 변경: 같은 화자의 모든 발화에 반영된다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click('[data-testid=speaker-chip][data-speaker-id="s4"]');
  await p.fill("[data-testid=speaker-name-input]", "정하늘");
  await p.keyboard.press("Enter");
  for (const id of ["u0007", "u0017"]) {
    await p.waitForFunction((sel) => document.querySelector(sel)?.textContent === "정하늘", `${row(id)} [data-testid=utterance-speaker]`);
  }
  assert.equal(await p.locator('[data-testid=speaker-chip][data-speaker-id="s4"]').innerText(), "정하늘");
});

await test("화자 이름 변경: 빈 이름이면 연결을 해제한다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click('[data-testid=speaker-chip][data-speaker-id="s1"]');
  await p.fill("[data-testid=speaker-name-input]", "");
  await p.keyboard.press("Enter");
  await p.waitForFunction(() => document.querySelector('[data-testid=speaker-chip][data-speaker-id="s1"]')?.textContent === "화자 1");
});

await test("문장 나누기: Cmd+Enter로 발화가 둘이 된다", async (p) => {
  await openMeeting(p, "mock-ready");
  const before = await p.evaluate(async () => (await window.__kirokuMock.getMeeting("mock-ready")).summary.utterance_count);
  await p.click(`${row("u0002")} [data-testid=utterance-text]`);
  await p.evaluate(() => document.querySelector("[data-testid=utterance-editor]").setSelectionRange(15, 15));
  await p.keyboard.press("Meta+Enter");
  await p.waitForSelector("[data-testid=utterance-editor]", { state: "detached" });
  await p.waitForSelector(row("u0019"));
  const after = await p.evaluate(async () => (await window.__kirokuMock.getMeeting("mock-ready")).summary.utterance_count);
  assert.equal(after, before + 1);
  assert.equal((await text(p, `${row("u0002")} [data-testid=utterance-text]`)).trim(), "먼저 지난주에 정리한 온보딩");
  assert.equal((await text(p, `${row("u0019")} [data-testid=utterance-text]`)).trim(), "개선 건부터 진행 상황을 확인해 보죠.");
});

await test("문장 나누기: 수정하던 내용을 먼저 저장하고 나눈다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click(`${row("u0002")} [data-testid=utterance-text]`);
  await p.fill("[data-testid=utterance-editor]", "가나다 라마바");
  await p.evaluate(() => document.querySelector("[data-testid=utterance-editor]").setSelectionRange(3, 3));
  await p.keyboard.press("Meta+Enter");
  await p.waitForSelector(row("u0019"));
  assert.equal((await text(p, `${row("u0002")} [data-testid=utterance-text]`)).trim(), "가나다");
  assert.equal((await text(p, `${row("u0019")} [data-testid=utterance-text]`)).trim(), "라마바");
});

await test("화자 확인 완료: 클릭하여 확인 완료로 바뀌고 취소할 수 있다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click("[data-testid=mark-reviewed]");
  await p.waitForSelector("[data-testid=reviewed-note]");
  await p.click("[data-testid=undo-review]");
  await p.waitForSelector("[data-testid=mark-reviewed]");
});

await test("재생: 시각을 클릭하면 재생·강조되고, 스페이스로 일시정지된다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click(`${row("u0006")} [data-testid=utterance-time]`);
  await p.waitForSelector('[data-testid=play-toggle][data-playing="true"]', { timeout: 5000 });
  await p.waitForSelector(`${row("u0006")}[data-active="true"]`, { timeout: 5000 });
  const t = await text(p, "[data-testid=player-time]");
  assert.ok(!t.startsWith("00:00"), t);
  await p.keyboard.press("Space");
  await p.waitForSelector('[data-testid=play-toggle][data-playing="false"]');
  await p.keyboard.press("Space");
  await p.waitForSelector('[data-testid=play-toggle][data-playing="true"]');
  await p.keyboard.press("Space");
});

await test("재생: 입력 중 스페이스는 재생을 건드리지 않는다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click(`${row("u0004")} [data-testid=utterance-text]`);
  await p.keyboard.type(" 띄어쓰기");
  assert.equal(await p.locator('[data-testid=play-toggle][data-playing="true"]').count(), 0);
});

await test("재생 따라가기와 '현재 위치로' 버튼", async (p) => {
  await openMeeting(p, "mock-long");
  const box = await p.locator("[data-testid=waveform]").boundingBox();
  await p.mouse.click(box.x + box.width * 0.5, box.y + 20);
  await p.keyboard.press("Space");
  await p.waitForSelector('[data-testid=play-toggle][data-playing="true"]', { timeout: 5000 });
  await p.waitForSelector('[data-active="true"]', { timeout: 5000 });
  await p.waitForTimeout(600);
  const visible = () =>
    p.evaluate(() => {
      const a = document.querySelector('[data-active="true"]');
      const s = document.querySelector("[data-testid=transcript-scroll]").getBoundingClientRect();
      if (!a) return false;
      const r = a.getBoundingClientRect();
      return r.top >= s.top - 1 && r.bottom <= s.bottom + 1;
    });
  assert.ok(await visible(), "따라가기 중 강조된 발화가 보이는 범위에 있어야 합니다");
  assert.equal(await p.locator("[data-testid=jump-to-current]").count(), 0);
  await p.hover("[data-testid=transcript-scroll]");
  await p.mouse.wheel(0, -6000);
  await p.waitForSelector("[data-testid=jump-to-current]");
  await p.click("[data-testid=jump-to-current]");
  await p.waitForSelector("[data-testid=jump-to-current]", { state: "detached" });
  await p.waitForTimeout(300);
  assert.ok(await visible(), "'현재 위치로'를 누른 뒤 강조된 발화가 표시되어야 합니다");
  await p.keyboard.press("Space");
});

await test("날짜 범위 필터링", async (p) => {
  await p.fill("[data-testid=range-from]", "2026-12-14");
  await p.fill("[data-testid=range-to]", "2026-12-15");
  await p.waitForFunction(() => document.querySelectorAll("[data-meeting-id]").length === 2);
  const ids = await p.locator("[data-meeting-id]").evaluateAll((els) => els.map((e) => e.getAttribute("data-meeting-id")));
  assert.deepEqual(ids, ["mock-diar-failed", "mock-stt-failed"]);
  await p.click("[data-testid=range-clear]");
  await p.waitForFunction(() => document.querySelectorAll("[data-meeting-id]").length === 9);
});

await test("프로젝트 필터링", async (p) => {
  await p.click("[data-testid='project-고객 인터뷰']");
  await p.waitForFunction(() => document.querySelectorAll("[data-meeting-id]").length === 2);
});

await test("녹음 시작과 종료, 대화상자, 처리 진행", async (p) => {
  await p.click("[data-testid=start-recording]");
  await p.waitForSelector("[data-testid=recording-active]");
  await p.waitForTimeout(1300);
  const elapsed = await text(p, "[data-testid=elapsed]");
  assert.notEqual(elapsed, "00:00:00");
  await p.click("[data-testid=stop-recording]");
  await p.waitForSelector("[data-testid=stop-dialog]");
  assert.equal(await p.locator("[data-testid=recording-active]").count(), 0);
  await p.selectOption("[data-testid=stop-project]", "디자인 리뷰");
  await p.fill("[data-testid=stop-title]", "새 녹음 제목");
  await p.click("[data-testid=stop-save]");
  await p.waitForSelector("[data-testid=stop-dialog]", { state: "detached" });
  await p.waitForSelector('[data-meeting-id^="mock-rec-"]:has-text("새 녹음 제목")');
  await p.waitForSelector('[data-testid=meeting-status]:has-text("완료")', { timeout: 15000 });
  assert.equal(await p.locator("[data-testid=project-select]").inputValue(), "디자인 리뷰");
}, { query: "stepMs=200" });

await test("녹음 종료 대화상자: '나중에'는 아무것도 변경하지 않는다", async (p) => {
  await p.click("[data-testid=start-recording]");
  await p.waitForSelector("[data-testid=recording-active]");
  await p.click("[data-testid=stop-recording]");
  await p.waitForSelector("[data-testid=stop-dialog]");
  await p.click("[data-testid=stop-later]");
  await p.waitForSelector("[data-testid=stop-dialog]", { state: "detached" });
  assert.ok((await text(p, "[data-testid=meeting-title]")).startsWith("2026-12-18"));
});

await test("음원 삭제: 확인 후 재생 버튼이 비활성화된다", async (p) => {
  await openMeeting(p, "mock-ready");
  assert.equal(await p.locator("[data-testid=play-toggle]").isDisabled(), false);
  await p.click("[data-testid=meeting-menu]");
  await p.click("[data-testid=menu-delete-audio]");
  await p.waitForSelector("[data-testid=unreviewed-warning]");
  await p.click("[data-testid=confirm-ok]");
  await p.waitForSelector("[data-testid=audio-deleted-note]");
  assert.equal(await p.locator("[data-testid=play-toggle]").isDisabled(), true);
  assert.ok(await p.locator("[data-testid=waveform]").isVisible());
  await p.waitForSelector("[data-meeting-id=mock-ready]:has-text('음원 없음')");
});

await test("회의 삭제: 확인 후 목록에서 사라진다", async (p) => {
  await openMeeting(p, "mock-compressed");
  await p.click("[data-testid=meeting-menu]");
  await p.click("[data-testid=menu-delete-meeting]");
  await p.click("[data-testid=confirm-ok]");
  await p.waitForFunction(() => !document.querySelector('[data-meeting-id="mock-compressed"]'));
});

await test("실패한 회의: 다시 시도하면 처리가 끝나 회의록이 표시된다", async (p) => {
  await openMeeting(p, "mock-stt-failed");
  await p.click("[data-testid=retry]");
  await p.waitForSelector("[data-testid=utterance-text]", { timeout: 15000 });
}, { query: "stepMs=200" });

await test("커넥터 설치: 확인 후 진행되고 준비됨으로 바뀐다", async (p) => {
  await p.click("[data-testid=open-settings]");
  await p.click("[data-testid=install-all]");
  await p.waitForSelector("[data-testid=install-confirm]");
  assert.ok((await text(p, "[data-testid=install-confirm]")).includes("models.example.com"));
  await p.click("[data-testid=confirm-ok]");
  await p.waitForSelector('[data-testid=connector-speaker_embedding][data-ready="true"]', { timeout: 15000 });
  await p.keyboard.press("Escape");
  await p.waitForFunction(() => !document.querySelector("[data-testid=settings-alert]"));
});

await test("설정: 첫 버전에는 고유명사 목록이 보이지 않는다", async (p) => {
  await p.click("[data-testid=open-settings]");
  await p.waitForSelector("[data-testid=connector-transcription]");
  assert.equal(await p.locator("[data-testid=terms-text]").count(), 0);
});

await test("화자 구분만 실패한 회의: 수정할 수 있고, 안내와 다시 시도가 표시된다", async (p) => {
  assert.ok(await p.locator('[data-meeting-id="mock-diar-failed"] [data-testid=no-diarization-badge]').isVisible());
  await openMeeting(p, "mock-diar-failed");
  await p.waitForSelector("[data-testid=diarization-failed-banner]");
  assert.equal(await text(p, "[data-testid=meeting-status]"), "완료");
  assert.equal(await p.locator("[data-testid=speaker-chip]").count(), 1);
  await p.click("[data-utterance-id] [data-testid=utterance-text]");
  await p.fill("[data-testid=utterance-editor]", "고친 문장");
  await p.keyboard.press("Enter");
  await p.waitForSelector("[data-testid=edited-mark]");
  await p.click("[data-testid=retry-diarization]");
  await p.waitForSelector("[data-testid=diarization-failed-banner]", { state: "detached", timeout: 15000 });
}, { query: "stepMs=200" });

await test("긴 회의: 3,000개 발화 중 그려지는 DOM은 보이는 범위로 제한된다", async (p) => {
  await openMeeting(p, "mock-long");
  const count = () => p.locator("[data-utterance-id]").count();
  const info = await p.evaluate(async () => (await window.__kirokuMock.getMeeting("mock-long")).summary.utterance_count);
  assert.equal(info, 3000);
  const top = await count();
  assert.ok(top > 0 && top < 60, `맨 위 DOM 행 수 ${top}`);
  const timing = await p.evaluate(async () => {
    const el = document.querySelector("[data-testid=transcript-scroll]");
    const max = el.scrollHeight - el.clientHeight;
    const frames = [];
    let worst = 0;
    let maxRows = 0;
    let last = performance.now();
    for (let i = 1; i <= 120; i++) {
      el.scrollTop = (max * i) / 120;
      await new Promise((r) => requestAnimationFrame(r));
      const n = performance.now();
      worst = Math.max(worst, n - last);
      frames.push(n - last);
      last = n;
      maxRows = Math.max(maxRows, document.querySelectorAll("[data-utterance-id]").length);
    }
    return { worst, avg: frames.reduce((a, b) => a + b, 0) / frames.length, maxRows, scrollHeight: el.scrollHeight };
  });
  console.log("    긴 회의 스크롤:", JSON.stringify(timing));
  assert.ok(timing.maxRows < 60, `스크롤 중 최대 DOM 행 수 ${timing.maxRows}`);
  assert.ok(timing.worst < 100, `가장 느린 프레임 ${timing.worst}ms`);
});

await browser.close();
server.stop();
const failed = results.filter(([, ok]) => !ok);
console.log(`\n${results.length - failed.length}/${results.length} 통과`);
process.exit(failed.length ? 1 : 0);
