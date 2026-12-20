import { describe, expect, it } from "vitest";
import type { Transcript } from "../types";
import { buildSeed } from "./data";
import { buildExport } from "./exporter";
import { createMockApi } from "./index";
import { editSpeaker, editText, renameSpeaker, splitUtterance } from "./ops";

const base = (): Transcript => ({
  speakers: [
    { id: "s1", label: "화자 1", person_id: null, link: "unassigned", name: "화자 1" },
    { id: "s2", label: "화자 2", person_id: "p1", link: "confirmed", name: "김민수" },
  ],
  utterances: [
    { id: "u0001", track: "mic", start: 0, end: 10, speaker: "s1", text: "안녕하세요 반갑습니다", raw_text: "안녕하세요 반갑습니다", speaker_confidence: 0.9 },
    { id: "u0002", track: "mic", start: 10, end: 14, speaker: "s2", text: "네 안녕하세요", raw_text: "네 안녕하세요.", speaker_confidence: 0.8 },
  ],
});
const people = [{ id: "p1", name: "김민수" }];

describe("editText", () => {
  it("changes text only and logs", () => {
    const r = editText(base(), "u0001", "  안녕하세요, 반갑습니다  ");
    const u = r.transcript.utterances[0]!;
    expect(u.text).toBe("안녕하세요, 반갑습니다");
    expect(u.raw_text).toBe("안녕하세요 반갑습니다");
    expect(r.corrections[0]).toMatchObject({ kind: "text", from: "안녕하세요 반갑습니다", to: "안녕하세요, 반갑습니다" });
    expect(r.countsAsReview).toBe(false);
  });
  it("rejects blank", () => {
    expect(() => editText(base(), "u0001", "   ")).toThrow();
  });
  it("is a no-op when unchanged", () => {
    expect(editText(base(), "u0001", "안녕하세요 반갑습니다").corrections).toEqual([]);
  });
});

describe("editSpeaker", () => {
  it("moves to another speaker and nulls confidence", () => {
    const r = editSpeaker(base(), people, "u0001", { speaker_id: "s2" });
    expect(r.transcript.utterances[0]).toMatchObject({ speaker: "s2", speaker_confidence: null });
    expect(r.countsAsReview).toBe(true);
    expect(r.corrections.map((c) => c.kind)).toEqual(["speaker"]);
  });
  it("creates a new linked speaker with next number", () => {
    const r = editSpeaker(base(), people, "u0001", { new_speaker_name: "이서연" });
    const added = r.transcript.speakers[2]!;
    expect(added).toMatchObject({ id: "s3", label: "화자 3", link: "confirmed", name: "이서연" });
    expect(r.people.map((p) => p.name)).toContain("이서연");
    expect(r.transcript.utterances[0]!.speaker).toBe("s3");
    expect(r.corrections.map((c) => c.kind)).toEqual(["speaker_new", "speaker_link", "speaker"]);
  });
  it("requires exactly one choice", () => {
    expect(() => editSpeaker(base(), people, "u0001", {})).toThrow();
    expect(() => editSpeaker(base(), people, "u0001", { speaker_id: "s1", new_speaker_name: "x" })).toThrow();
  });
});

describe("renameSpeaker", () => {
  it("links existing person by name", () => {
    const r = renameSpeaker(base(), people, "s1", " 김민수 ");
    expect(r.transcript.speakers[0]).toMatchObject({ person_id: "p1", link: "confirmed", name: "김민수" });
    expect(r.people).toHaveLength(1);
  });
  it("creates a person for a new name", () => {
    const r = renameSpeaker(base(), people, "s1", "박지훈");
    expect(r.people).toHaveLength(2);
    expect(r.transcript.speakers[0]!.name).toBe("박지훈");
  });
  it("blank disconnects", () => {
    const r = renameSpeaker(base(), people, "s2", "");
    expect(r.transcript.speakers[1]).toMatchObject({ person_id: null, link: "unassigned", name: "화자 2" });
  });
});

describe("splitUtterance", () => {
  it("splits proportionally and keeps ids", () => {
    const r = splitUtterance(base(), "u0001", 5);
    const [a, b] = r.transcript.utterances;
    expect(a).toMatchObject({ id: "u0001", text: "안녕하세요", raw_text: "안녕하세요", speaker: "s1", speaker_confidence: null });
    expect(b).toMatchObject({ id: "u0003", text: "반갑습니다", raw_text: "반갑습니다", speaker: "s1" });
    expect(a!.end).toBeCloseTo(10 * (5 / 11));
    expect(b!.start).toBe(a!.end);
    expect(b!.end).toBe(10);
    expect(r.transcript.utterances.map((x) => x.id)).toEqual(["u0001", "u0003", "u0002"]);
  });
  it("nulls raw_text when text differs from raw", () => {
    const r = splitUtterance(base(), "u0002", 2);
    expect(r.transcript.utterances.slice(1, 3).map((x) => x.raw_text)).toEqual([null, null]);
  });
  it("rejects bad positions and blank halves", () => {
    expect(() => splitUtterance(base(), "u0001", 0)).toThrow();
    expect(() => splitUtterance(base(), "u0001", 11)).toThrow();
    const t = base();
    t.utterances[0]!.text = "가 ";
    t.utterances[0]!.raw_text = null;
    expect(() => splitUtterance(t, "u0001", 1)).toThrow();
  });
  it("uses middle when computed time falls outside the range", () => {
    const t = base();
    const r = splitUtterance(t, "u0001", 3, { wordStartSec: 99 });
    expect(r.transcript.utterances[0]!.end).toBeCloseTo(5);
  });
  it("uses word start only when text equals raw", () => {
    const same = splitUtterance(base(), "u0001", 5, { wordStartSec: 4 });
    expect(same.transcript.utterances[0]!.end).toBe(4);
    const diff = splitUtterance(base(), "u0002", 2, { wordStartSec: 11 });
    expect(diff.transcript.utterances[1]!.end).toBeCloseTo(10 + 4 * (2 / 7));
  });
});

describe("mock api", () => {
  const make = () => createMockApi({ latencyMs: 0, stepMs: 16 });

  it("seeds the required scenarios", async () => {
    const api = make();
    const list = await api.listMeetings({});
    const by = (id: string) => list.find((m) => m.id === id)!;
    expect(by("mock-ready").utterance_count).toBe(18);
    expect(by("mock-ready").speaker_names.length).toBe(6);
    expect(by("mock-long").utterance_count).toBe(3000);
    expect(by("mock-processing").status).toBe("processing");
    expect(by("mock-provisional").status).toBe("processing");
    expect(by("mock-diar-failed").steps.diarization.state).toBe("failed");
    expect(by("mock-stt-failed").steps.transcription.state).toBe("failed");
    expect(by("mock-audio-deleted").audio_state).toBe("deleted");
    expect(by("mock-unreadable").status).toBe("unreadable");
    expect((await api.listProjects()).length).toBeGreaterThanOrEqual(3);
    const conns = await api.checkConnectors();
    expect(conns.some((c) => !c.ready && c.items.some((i) => i.installable))).toBe(true);
    api.dispose();
  });

  it("filters by project and local date range inclusively", async () => {
    const api = make();
    expect((await api.listMeetings({ project: "고객 인터뷰" })).every((m) => m.project === "고객 인터뷰")).toBe(true);
    const r = await api.listMeetings({ from: "2026-12-14", to: "2026-12-15" });
    expect(r.map((m) => m.id)).toEqual(["mock-diar-failed", "mock-stt-failed"]);
    api.dispose();
  });

  it("edits flow through to detail and summary", async () => {
    const api = make();
    const id = "mock-ready";
    await api.editUtteranceText(id, "u0001", "고친 문장입니다.");
    await api.renameSpeaker(id, "s4", "최유진");
    const d = await api.getMeeting(id);
    expect(d.transcript!.utterances[0]!.text).toBe("고친 문장입니다.");
    expect(d.transcript!.utterances[0]!.raw_text).not.toBe("고친 문장입니다.");
    expect(d.transcript!.speakers.find((s) => s.id === "s4")!.name).toBe("최유진");
    expect(d.summary.speakers_reviewed).toBe(true);
    expect(api.corrections(id).map((c) => c.kind)).toEqual(["text", "speaker_link"]);
    const before = d.transcript!.utterances.length;
    const t = await api.splitUtterance(id, "u0002", 10);
    expect(t.utterances.length).toBe(before + 1);
    expect((await api.getMeeting(id)).summary.utterance_count).toBe(before + 1);
    api.dispose();
  });

  it("refuses edits on a provisional view", async () => {
    const api = make();
    await expect(api.editUtteranceText("mock-provisional", "u0001", "x")).rejects.toMatchObject({ code: "provisional" });
    api.dispose();
  });

  it("deletes audio and drops the play path", async () => {
    const api = make();
    expect((await api.getMeeting("mock-ready")).audio_path).not.toBeNull();
    await api.deleteAudio("mock-ready", false);
    const d = await api.getMeeting("mock-ready");
    expect(d.audio_path).toBeNull();
    expect(d.summary.audio_state).toBe("deleted");
    expect(await api.getWaveform("mock-ready", "mic")).not.toBeNull();
    api.dispose();
  });

  it("records, stops, emits and processes", async () => {
    const api = make();
    const events: string[] = [];
    for (const e of ["recording-state", "recording-stopped", "processing-progress", "meetings-changed"] as const) {
      await api.on(e, () => events.push(e));
    }
    await api.startRecording();
    await expect(api.startRecording()).rejects.toMatchObject({ code: "already_recording" });
    const summary = await api.stopRecording();
    expect(events).toContain("recording-stopped");
    expect(summary.status).toBe("processing");
    await new Promise((r) => setTimeout(r, 1000));
    const d = await api.getMeeting(summary.id);
    expect(d.summary.status).toBe("ready");
    expect(d.transcript!.utterances.length).toBeGreaterThan(0);
    expect(events).toContain("processing-progress");
    api.dispose();
  });

  it("installs connector items", async () => {
    const api = make();
    await api.installConnectorItems("local-embedder", ["embedding_model", "label_table"]);
    expect((await api.checkConnectors()).every((c) => c.ready)).toBe(true);
    api.dispose();
  });

  it("changes info and moves the meeting", async () => {
    const api = make();
    const s = await api.setMeetingInfo("mock-stt-failed", { title: "새 제목", project: "제품 기획" });
    expect(s).toMatchObject({ title: "새 제목", display_title: "새 제목", project: "제품 기획" });
    expect((await api.getSettings()).last_project).toBe("제품 기획");
    api.dispose();
  });
});

describe("export", () => {
  it("builds md and txt", () => {
    const seed = buildSeed("default").meetings[0]!;
    const md = buildExport(seed.summary, seed.transcript!, "md");
    expect(md.startsWith("# 주간 제품 회의")).toBe(true);
    expect(md).toContain("**김민수** (00:00)");
    const txt = buildExport(seed.summary, seed.transcript!, "txt");
    expect(txt).toContain("[00:00] 김민수: 안녕하세요");
  });
});

describe("mic permission, recording language and first run", () => {
  const make = (o: Parameters<typeof createMockApi>[0] = {}) => createMockApi({ latencyMs: 0, ...o });

  it("defaults keep the existing flows working", async () => {
    const api = make();
    expect(await api.getMicPermission()).toBe("granted");
    const s = await api.getSettings();
    expect(s).toMatchObject({ record_on_launch: false, onboarding_done: true, language: "ko" });
    api.dispose();
  });

  it("refuses to start without permission and does not create a meeting", async () => {
    const api = make({ micPermission: "denied" });
    const before = (await api.listMeetings({})).length;
    await expect(api.startRecording()).rejects.toMatchObject({ code: "mic_permission" });
    expect((await api.listMeetings({})).length).toBe(before);
    api.dispose();
  });

  it("asks only when undetermined and returns the answer", async () => {
    const api = make({ micPermission: "undetermined", micRequestResult: "denied" });
    expect(await api.requestMicPermission()).toBe("denied");
    expect(await api.getMicPermission()).toBe("denied");
    expect(await api.requestMicPermission()).toBe("denied");
    api.dispose();
  });

  it("starts with Settings.language and changes it while recording", async () => {
    const api = make();
    await api.updateSettings({ language: "en" });
    const rec = await api.startRecording();
    expect(rec.language).toBe("en");
    const events: unknown[] = [];
    await api.on("recording-state", (p) => void events.push(p));
    const changed = await api.setRecordingLanguage("ja");
    expect(changed.language).toBe("ja");
    expect((await api.getRecordingState())?.language).toBe("ja");
    expect((await api.getSettings()).language).toBe("ja");
    expect(events).toHaveLength(1);
    await expect(api.setRecordingLanguage("  ")).rejects.toMatchObject({ code: "invalid_input" });
    await api.stopRecording();
    await expect(api.setRecordingLanguage("ko")).rejects.toMatchObject({ code: "invalid_state" });
    api.dispose();
  });

  it("can start with connectors missing", async () => {
    const api = make({ connectors: "missing" });
    const c = await api.checkConnectors();
    expect(c.every((x) => !x.found && !x.ready && x.name != null)).toBe(true);
    api.dispose();
  });
});
