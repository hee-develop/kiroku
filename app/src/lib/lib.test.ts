import { describe, expect, it } from "vitest";
import type { MeetingSummary, Utterance } from "../ipc/types";
import { stepsOf, ALL_DONE } from "../ipc/mock/data";
import { findActiveIndex } from "./active";
import { dateGroupLabel, groupByDate } from "./dates";
import { failedSteps, processingProgress } from "./progress";
import { speakerRunStarts } from "./runs";
import { scalarLength, splitPoint, splitText, utf16ToScalarIndex } from "./split";
import { formatBytes, formatClock, formatDuration, formatElapsed, formatTimeOfDay, localDateKey, toRfc3339Local } from "./time";

const u = (id: string, start: number, end: number, speaker: string | null): Utterance => ({
  id, track: "mic", start, end, speaker, text: id, raw_text: id, speaker_confidence: null,
});

describe("time", () => {
  it("formats clock", () => {
    expect(formatClock(5)).toBe("00:05");
    expect(formatClock(125.9)).toBe("02:05");
    expect(formatClock(3725)).toBe("1:02:05");
    expect(formatClock(5, true)).toBe("0:00:05");
    expect(formatClock(-3)).toBe("00:00");
  });
  it("formats elapsed and duration", () => {
    expect(formatElapsed(3_725_000)).toBe("01:02:05");
    expect(formatDuration(null)).toBe("-");
    expect(formatDuration(45)).toBe("45초");
    expect(formatDuration(126.4)).toBe("2분");
    expect(formatDuration(3665)).toBe("1시간 1분");
    expect(formatDuration(7200)).toBe("2시간");
  });
  it("formats local time and keys", () => {
    expect(formatTimeOfDay("2026-12-18T14:30:05+09:00")).toBe("14:30");
    expect(localDateKey("2026-12-18T23:59:00+09:00")).toBe("2026-12-18");
    expect(localDateKey("2026-12-18T00:00:00+09:00")).toBe("2026-12-18");
  });
  it("round-trips rfc3339 local", () => {
    const iso = "2026-12-18T14:30:05+09:00";
    expect(toRfc3339Local(Date.parse(iso))).toBe(iso);
  });
  it("formats bytes", () => {
    expect(formatBytes(38_000_000)).toBe("36.2 MB");
    expect(formatBytes(500)).toBe("1 KB");
  });
});

describe("date grouping", () => {
  const now = Date.parse("2026-12-18T16:30:00+09:00");
  const m = (id: string, at: string) => ({ id, started_at: at }) as MeetingSummary;
  it("labels", () => {
    expect(dateGroupLabel("2026-12-18", now)).toBe("오늘");
    expect(dateGroupLabel("2026-12-17", now)).toBe("어제");
    expect(dateGroupLabel("2026-12-15", now)).toBe("12월 15일 화요일");
    expect(dateGroupLabel("2025-12-15", now)).toBe("2025년 12월 15일 월요일");
  });
  it("groups newest first", () => {
    const groups = groupByDate(
      [m("a", "2026-12-17T10:00:00+09:00"), m("b", "2026-12-18T09:00:00+09:00"), m("c", "2026-12-18T15:00:00+09:00")],
      now,
    );
    expect(groups.map((g) => g.key)).toEqual(["2026-12-18", "2026-12-17"]);
    expect(groups[0]!.items.map((x) => x.id)).toEqual(["c", "b"]);
  });
});

describe("split position", () => {
  it("counts unicode scalars", () => {
    expect(scalarLength("a😀b")).toBe(3);
    expect(utf16ToScalarIndex("a😀b", 3)).toBe(2);
    expect(utf16ToScalarIndex("가나다", 2)).toBe(2);
  });
  it("validates", () => {
    expect(splitPoint("안녕 하세요", 2)).toEqual({ atChar: 2, valid: true });
    expect(splitPoint("안녕", 0).valid).toBe(false);
    expect(splitPoint("안녕", 2).valid).toBe(false);
    expect(splitPoint("안녕   하", 2).atChar).toBe(2);
    expect(splitPoint("안   ", 1).valid).toBe(false);
  });
  it("splits text", () => {
    expect(splitText("a😀bc", 2)).toEqual(["a😀", "bc"]);
  });
});

describe("speaker runs", () => {
  it("marks run starts", () => {
    const list = [u("1", 0, 1, "s1"), u("2", 1, 2, "s1"), u("3", 2, 3, "s2"), u("4", 3, 4, "s1")];
    expect(speakerRunStarts(list)).toEqual([true, false, true, true]);
  });
  it("never marks provisional", () => {
    expect(speakerRunStarts([u("1", 0, 1, null), u("2", 1, 2, null)])).toEqual([false, false]);
  });
});

describe("active utterance", () => {
  const list = [u("1", 0, 2, "s1"), u("2", 3, 5, "s1"), u("3", 10, 12, "s1")];
  it("finds by time", () => {
    expect(findActiveIndex(list, 1)).toBe(0);
    expect(findActiveIndex(list, 3)).toBe(1);
    expect(findActiveIndex(list, 11)).toBe(2);
  });
  it("keeps briefly in gaps, then none", () => {
    expect(findActiveIndex(list, 6)).toBe(1);
    expect(findActiveIndex(list, 8.5)).toBe(-1);
    expect(findActiveIndex(list, 20)).toBe(-1);
  });
  it("empty and before first", () => {
    expect(findActiveIndex([], 1)).toBe(-1);
    expect(findActiveIndex([u("1", 5, 6, null)], 1)).toBe(-1);
  });
});

describe("progress", () => {
  it("averages steps", () => {
    expect(processingProgress(ALL_DONE)).toBe(1);
    expect(processingProgress(stepsOf({ transcription: { state: "running", fraction: 0.5 } }))).toBeCloseTo(0.125);
    expect(processingProgress(stepsOf({ transcription: { state: "done" }, diarization: { state: "skipped" } }))).toBe(0.5);
  });
  it("lists failures", () => {
    expect(failedSteps(stepsOf({ diarization: { state: "failed" } }))).toEqual(["diarization"]);
  });
});
