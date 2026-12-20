import assert from "node:assert/strict";
import { BROWSER, launch, newPage, openMeeting, startServer } from "./lib.mjs";

const server = await startServer();
// 기본 엔진(KIROKU_BROWSER, 기본값 chrome)으로 모든 시험을 돌리고,
// opts.also 에 적힌 엔진(예: "webkit")으로도 그 시험을 한 번 더 돌린다.
// 실제 앱의 웹뷰는 macOS 의 WebKit 이라 재생처럼 엔진마다 다른 동작은 WebKit 으로도 확인해야 한다.
const browsers = { [BROWSER]: await launch(BROWSER) };
const engineOf = async (kind) => (browsers[kind] ??= await launch(kind));
const results = [];

async function test(name, fn, opts = {}) {
  if (process.env.ONLY && !name.includes(process.env.ONLY)) return;
  const engines = [BROWSER, ...(opts.also ?? []).filter((k) => k !== BROWSER)];
  for (const kind of engines) {
    const label = kind === "chrome" ? name : `${name} [${kind}]`;
    const { page, context, errors } = await newPage(await engineOf(kind), opts);
    try {
      await fn(page, kind);
      const real = errors.filter((e) => !e.includes("favicon"));
      if (!opts.allowErrors) assert.equal(real.length, 0, `콘솔 오류: ${real.join(" | ")}`);
      results.push([label, true]);
      console.log("통과:", label);
    } catch (e) {
      results.push([label, false]);
      console.log("실패:", label, "\n   ", String(e.message).split("\n").slice(0, 4).join("\n    "));
    } finally {
      await context.close();
    }
  }
}

const calls = (page) => page.evaluate(() => window.__kirokuMock.calls.map((c) => ({ name: c.name, args: c.args })));
const settingsOf = (page) => page.evaluate(() => window.__kirokuMock.getSettings());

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
}, { also: ["webkit"] });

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
}, { also: ["webkit"] });

await test("재생 버튼: 눌러도 화면이 비지 않고 재생 위치가 올라간다", async (p) => {
  await openMeeting(p, "mock-ready");
  await p.click("[data-testid=play-toggle]");
  await p.waitForSelector('[data-testid=play-toggle][data-playing="true"]', { timeout: 5000 });
  await p.waitForTimeout(1800);
  assert.ok((await p.locator("#root").innerHTML()).length > 0, "루트가 비었습니다");
  assert.equal(await p.locator("[data-testid=error-boundary]").count(), 0);
  const t = await text(p, "[data-testid=player-time]");
  assert.ok(!t.startsWith("00:00"), `재생 위치가 올라가지 않았습니다: ${t}`);
  await p.click("[data-testid=play-toggle]");
  await p.waitForSelector('[data-testid=play-toggle][data-playing="false"]');
}, { also: ["webkit"] });


// ---------- 시작 안내, 마이크 권한, 전사 언어, 곧바로 녹음, 커넥터 안내, 오류 경계 ----------

await test("시작 안내: 첫 실행에 뜨고, 권한 허용을 누르면 허용됨이 되며, 닫으면 안내를 마친 것으로 기록된다", async (p) => {
  await p.waitForSelector("[data-testid=onboarding]");
  assert.equal(await p.getAttribute("[data-testid=onboarding-mic-state]", "data-state"), "undetermined");
  assert.equal((await settingsOf(p)).onboarding_done, false);
  await p.click("[data-testid=onboarding-mic-request]");
  await p.waitForSelector('[data-testid=onboarding-mic-state][data-state="granted"]');
  assert.equal(await p.locator("[data-testid=onboarding-mic-request]").count(), 0);
  assert.equal((await calls(p)).filter((c) => c.name === "request_mic_permission").length, 1);
  assert.equal(await p.locator("[data-testid=notice-mic]").count(), 0);
  await p.click("[data-testid=onboarding-start]");
  await p.waitForSelector("[data-testid=onboarding]", { state: "detached" });
  assert.equal((await settingsOf(p)).onboarding_done, true);
}, { query: "mic=undetermined&onboarding=0" });

await test("시작 안내: 권한이 거절돼 있으면 시스템 설정 열기 버튼이 표시되고, 창이 다시 앞으로 나오면 상태를 다시 읽는다", async (p) => {
  await p.waitForSelector("[data-testid=onboarding]");
  assert.equal(await p.getAttribute("[data-testid=onboarding-mic-state]", "data-state"), "denied");
  assert.equal(await p.locator("[data-testid=onboarding-mic-request]").count(), 0);
  await p.click("[data-testid=onboarding-mic-open-settings]");
  assert.equal((await calls(p)).filter((c) => c.name === "open_mic_settings").length, 1);
  await p.evaluate(() => {
    window.__kirokuMock.setMicPermission("granted");
    window.dispatchEvent(new Event("focus"));
  });
  await p.waitForSelector('[data-testid=onboarding-mic-state][data-state="granted"]');
  await p.click("[data-testid=onboarding-start]");
  await p.waitForSelector("[data-testid=onboarding]", { state: "detached" });
  assert.equal((await settingsOf(p)).onboarding_done, true);
}, { query: "mic=denied&onboarding=0" });

await test("시작 안내: 허용 창에서 거절하면 시스템 설정 열기 버튼으로 바뀐다", async (p) => {
  await p.click("[data-testid=onboarding-mic-request]");
  await p.waitForSelector('[data-testid=onboarding-mic-state][data-state="denied"]');
  await p.waitForSelector("[data-testid=onboarding-mic-open-settings]");
}, { query: "mic=undetermined&mic_request=denied" });

await test("시작 안내: 마이크 권한을 아직 묻지 않았으면 안내를 마친 뒤에도 뜬다. 권한이 있고 안내를 마쳤으면 뜨지 않는다", async (p) => {
  await p.waitForSelector("[data-testid=onboarding]");
  assert.equal((await settingsOf(p)).onboarding_done, true);
  await p.keyboard.press("Escape");
  await p.waitForSelector("[data-testid=onboarding]", { state: "detached" });
  const q = await p.evaluate(() => window.__kirokuMock.calls.filter((c) => c.name === "update_settings").length);
  assert.equal(q, 0, "이미 안내를 마쳤으면 설정을 다시 쓰지 않습니다");
}, { query: "mic=undetermined" });

await test("시작 안내: 권한과 안내가 모두 갖춰지면 뜨지 않고 알림도 없다", async (p) => {
  await p.waitForTimeout(500);
  assert.equal(await p.locator("[data-testid=onboarding]").count(), 0);
  assert.equal(await p.locator("[data-testid=notice-mic]").count(), 0);
});

await test("마이크 알림: 권한이 없으면 왼쪽 칸에 알림이 표시되고, 누르면 시작 안내가 뜬다", async (p) => {
  await p.waitForSelector("[data-testid=notice-mic]");
  assert.equal(await p.locator("[data-testid=onboarding]").count(), 0, "안내를 마쳤고 거절 상태이면 저절로 뜨지 않습니다");
  await p.click("[data-testid=notice-mic]");
  await p.waitForSelector("[data-testid=onboarding]");
  assert.equal(await p.getAttribute("[data-testid=onboarding-mic-state]", "data-state"), "denied");
}, { query: "mic=denied" });

await test("녹음 시작이 mic_permission 으로 거절되면 오류 알림 대신 시작 안내가 뜬다", async (p) => {
  await p.click("[data-testid=start-recording]");
  await p.waitForSelector("[data-testid=onboarding]");
  assert.equal(await p.locator("[data-testid=recording-active]").count(), 0);
  assert.equal(await p.locator('[role=status] >> text=마이크 권한이 필요합니다.').count(), 0, "오류 알림이 떴습니다");
  assert.equal((await calls(p)).filter((c) => c.name === "start_recording").length, 1);
}, { query: "mic=denied" });

await test("녹음 시작이 거절되면 빈 목록의 녹음 시작 버튼에서도 시작 안내가 뜬다", async (p) => {
  await p.waitForSelector("[data-testid=list-empty]");
  await p.click("[data-testid=list-empty] button");
  await p.waitForSelector("[data-testid=onboarding]");
}, { query: "scenario=empty&mic=denied" });

await test("메뉴바에서 녹음하려다 권한이 없으면(mic-permission-needed) 시작 안내가 뜬다", async (p) => {
  await p.waitForTimeout(300);
  assert.equal(await p.locator("[data-testid=onboarding]").count(), 0);
  await p.evaluate(() => window.__kirokuMock.emitMicPermissionNeeded());
  await p.waitForSelector("[data-testid=onboarding]");
}, { query: "mic=denied" });

await test("전사 언어: 녹음 전에는 update_settings, 녹음 중에는 set_recording_language 가 호출된다", async (p) => {
  const sel = "[data-testid=record-language]";
  assert.equal(await p.inputValue(sel), "ko");
  assert.deepEqual(await p.locator(`${sel} option`).evaluateAll((os) => os.map((o) => o.value)), ["ko", "en", "ja", "auto"]);
  await p.selectOption(sel, "en");
  await p.waitForFunction(() => window.__kirokuMock.calls.some((c) => c.name === "update_settings"));
  await p.waitForFunction(async () => (await window.__kirokuMock.getSettings()).language === "en");
  assert.equal((await settingsOf(p)).language, "en");
  assert.equal((await calls(p)).filter((c) => c.name === "set_recording_language").length, 0);

  await p.click("[data-testid=start-recording]");
  await p.waitForSelector("[data-testid=recording-active]");
  assert.equal(await p.inputValue(sel), "en", "녹음 중에는 이 녹음의 언어를 표시합니다");
  const before = (await calls(p)).filter((c) => c.name === "update_settings").length;
  await p.selectOption(sel, "ja");
  await p.waitForFunction(() => document.querySelector("[data-testid=record-language]").value === "ja" && window.__kirokuMock.calls.some((c) => c.name === "set_recording_language"));
  const after = await calls(p);
  assert.deepEqual(after.find((c) => c.name === "set_recording_language").args, ["ja"]);
  assert.equal(after.filter((c) => c.name === "update_settings").length, before, "녹음 중에는 update_settings 를 호출하지 않습니다");
  assert.equal(await p.inputValue(sel), "ja");
  assert.equal((await settingsOf(p)).language, "ja");
  await p.click("[data-testid=stop-recording]");
  await p.waitForSelector("[data-testid=stop-dialog]");
  assert.equal(await p.inputValue(sel), "ja", "마지막으로 선택한 언어가 다음 녹음의 기본값입니다");
});

await test("설정: 전사 언어는 없고, 실행 후 곧바로 녹음 시작을 켜고 끌 수 있다", async (p) => {
  await p.click("[data-testid=open-settings]");
  await p.waitForSelector("[data-testid=device-select]");
  assert.equal(await p.locator("[data-testid=language-select]").count(), 0);
  const box = "[data-testid=record-on-launch]";
  assert.equal(await p.isChecked(box), false);
  await p.click(box);
  await p.waitForFunction(() => document.querySelector("[data-testid=record-on-launch]").checked === true);
  assert.equal((await settingsOf(p)).record_on_launch, true);
  await p.click(box);
  await p.waitForFunction(() => document.querySelector("[data-testid=record-on-launch]").checked === false);
  assert.equal((await settingsOf(p)).record_on_launch, false);
});

await test("실행 후 곧바로 녹음: 조건이 맞으면 한 번 시작하고, 화면을 다시 불러와도 다시 시작하지 않는다", async (p) => {
  await p.waitForSelector("[data-testid=recording-active]");
  assert.equal((await calls(p)).filter((c) => c.name === "start_recording").length, 1);
  assert.equal(await p.inputValue("[data-testid=record-language]"), "ko");
  await p.reload();
  await p.waitForSelector("[data-testid=start-recording]");
  await p.waitForTimeout(800);
  assert.equal(await p.locator("[data-testid=recording-active]").count(), 0, "다시 불러온 뒤에 녹음이 시작되었습니다");
  assert.equal((await calls(p)).filter((c) => c.name === "start_recording").length, 0);
}, { query: "record_on_launch=1" });

await test("실행 후 곧바로 녹음: 마이크 권한이 없으면 시작하지 않는다", async (p) => {
  await p.waitForSelector("[data-testid=notice-mic]");
  await p.waitForTimeout(800);
  assert.equal(await p.locator("[data-testid=recording-active]").count(), 0);
  assert.equal((await calls(p)).filter((c) => c.name === "start_recording").length, 0);
}, { query: "record_on_launch=1&mic=denied" });

await test("실행 후 곧바로 녹음: 첫 실행 안내를 마치기 전에는 시작하지 않는다", async (p) => {
  await p.waitForSelector("[data-testid=onboarding]");
  await p.click("[data-testid=onboarding-start]");
  await p.waitForTimeout(800);
  assert.equal(await p.locator("[data-testid=recording-active]").count(), 0);
  assert.equal((await calls(p)).filter((c) => c.name === "start_recording").length, 0);
}, { query: "record_on_launch=1&onboarding=0" });

await test("커넥터를 찾을 수 없으면: 왼쪽 칸 알림, 설정의 안내와 커넥터 폴더 열기", async (p) => {
  await p.waitForSelector("[data-testid=notice-connectors]");
  assert.ok(await p.locator("[data-testid=settings-alert]").isVisible());
  assert.equal(await p.locator("[data-testid=notice-mic]").count(), 0);
  await p.click("[data-testid=notice-connectors]");
  await p.waitForSelector("[data-testid=settings]");
  for (const cap of ["transcription", "diarization", "speaker_embedding"]) {
    await p.waitForSelector(`[data-testid=connector-missing-${cap}]`);
  }
  const body = await text(p, "[data-testid=connector-missing-transcription]");
  assert.ok(body.includes("local-transcriber"), body);
  assert.ok(body.includes("install-connectors.sh"), body);
  await p.click("[data-testid=reveal-connectors-transcription]");
  assert.equal((await calls(p)).filter((c) => c.name === "reveal_connectors_folder").length, 1);
}, { query: "connectors=missing" });

await test("커넥터를 찾을 수 없으면: 시작 안내에 기능별 상태와 설정에서 준비하기가 표시된다", async (p) => {
  await p.waitForSelector("[data-testid=onboarding]");
  const states = await p.locator("[data-testid^=onboarding-connector-]").evaluateAll((els) => els.map((e) => e.getAttribute("data-state")));
  assert.deepEqual(states, ["missing", "missing", "missing"]);
  assert.ok((await text(p, "[data-testid=onboarding-connectors]")).includes("회의록은 만들어지지 않으며"));
  await p.click("[data-testid=onboarding-prepare]");
  await p.waitForSelector("[data-testid=onboarding]", { state: "detached" });
  await p.waitForSelector("[data-testid=settings]");
  assert.equal((await settingsOf(p)).onboarding_done, true);
}, { query: "connectors=missing&onboarding=0" });

await test("시작 안내: 설치할 항목이 있는 커넥터는 그렇게 표시된다", async (p) => {
  await p.waitForSelector("[data-testid=onboarding]");
  const states = await p.locator("[data-testid^=onboarding-connector-]").evaluateAll((els) => els.map((e) => e.getAttribute("data-state")));
  assert.deepEqual(states, ["ready", "ready", "installable"]);
}, { query: "onboarding=0" });

await test("오류 경계: 화면이 죽으면 안내와 오류 내용과 다시 불러오기가 표시된다", async (p) => {
  await p.waitForSelector("[data-testid=error-boundary]");
  assert.ok((await text(p, "[data-testid=error-boundary]")).includes("녹음과 처리는 앱 안에서 계속 진행"));
  assert.ok((await text(p, "[data-testid=error-detail]")).trim().length > 0);
  assert.equal(await p.locator("[data-testid=start-recording]").count(), 0);
  const loaded = p.waitForEvent("load");
  await p.click("[data-testid=error-reload]");
  await loaded;
  await p.waitForSelector("[data-testid=error-boundary]");
}, { query: "crash=1", allowErrors: true, also: ["webkit"] });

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
  await p.waitForSelector('[data-meeting-id="mock-diar-failed"] [data-testid=no-diarization-badge]');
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

for (const b of Object.values(browsers)) await b.close();
server.stop();
const failed = results.filter(([, ok]) => !ok);
console.log(`\n${results.length - failed.length}/${results.length} 통과`);
process.exit(failed.length ? 1 : 0);
