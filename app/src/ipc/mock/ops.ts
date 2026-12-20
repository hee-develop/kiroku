import type { CommandError, Person, Speaker, SpeakerChoice, Transcript, Utterance } from "../types";
import { splitText } from "../../lib/split";

export class MockCommandError extends Error implements CommandError {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

export interface Correction {
  at: string;
  kind: "text" | "speaker" | "split" | "speaker_link" | "speaker_new" | "review";
  by: "user" | "suggestion" | "button";
  [key: string]: unknown;
}

export interface OpResult {
  transcript: Transcript;
  people: Person[];
  corrections: Omit<Correction, "at">[];
  countsAsReview: boolean;
}

function findUtterance(t: Transcript, id: string): Utterance {
  const u = t.utterances.find((x) => x.id === id);
  if (!u) throw new MockCommandError("not_found", "발화를 찾을 수 없습니다.");
  return u;
}

function numberOf(id: string, prefix: string): number {
  const n = Number(id.slice(prefix.length));
  return Number.isFinite(n) ? n : 0;
}

export function nextSpeakerNumber(t: Transcript): number {
  return t.speakers.reduce((max, s) => Math.max(max, numberOf(s.id, "s")), 0) + 1;
}

export function nextUtteranceId(t: Transcript): string {
  const next = t.utterances.reduce((max, u) => Math.max(max, numberOf(u.id, "u")), 0) + 1;
  return `u${String(next).padStart(4, "0")}`;
}

function findOrCreatePerson(people: Person[], name: string): { people: Person[]; person: Person } {
  const found = people.find((p) => p.name === name);
  if (found) return { people, person: found };
  const person = { id: `p_MOCK${String(people.length + 1).padStart(4, "0")}`, name };
  return { people: [...people, person].sort((a, b) => a.name.localeCompare(b.name, "ko")), person };
}

export function editText(t: Transcript, utteranceId: string, text: string): OpResult {
  const u = findUtterance(t, utteranceId);
  const next = text.trim();
  if (next === "") throw new MockCommandError("invalid_input", "문장을 비울 수 없습니다.");
  if (next === u.text) return { transcript: t, people: [], corrections: [], countsAsReview: false };
  return {
    transcript: {
      ...t,
      utterances: t.utterances.map((x) => (x.id === utteranceId ? { ...x, text: next } : x)),
    },
    people: [],
    corrections: [{ kind: "text", utterance_id: utteranceId, from: u.text, to: next, by: "user" }],
    countsAsReview: false,
  };
}

export function editSpeaker(
  t: Transcript,
  people: Person[],
  utteranceId: string,
  choice: SpeakerChoice,
): OpResult {
  const u = findUtterance(t, utteranceId);
  const hasId = choice.speaker_id != null;
  const hasName = choice.new_speaker_name != null;
  if (hasId === hasName) {
    throw new MockCommandError("invalid_input", "화자와 새 이름 중 하나만 지정해야 합니다.");
  }

  let speakers: Speaker[] = t.speakers;
  let nextPeople = people;
  const corrections: OpResult["corrections"] = [];
  let targetId: string;

  if (hasId) {
    const target = t.speakers.find((s) => s.id === choice.speaker_id);
    if (!target) throw new MockCommandError("not_found", "화자를 찾을 수 없습니다.");
    targetId = target.id;
  } else {
    const name = choice.new_speaker_name!.trim();
    if (name === "") throw new MockCommandError("invalid_input", "화자 이름을 비울 수 없습니다.");
    const n = nextSpeakerNumber(t);
    const linked = findOrCreatePerson(people, name);
    nextPeople = linked.people;
    targetId = `s${n}`;
    speakers = [
      ...t.speakers,
      { id: targetId, label: `화자 ${n}`, person_id: linked.person.id, link: "confirmed", name: linked.person.name },
    ];
    corrections.push({ kind: "speaker_new", speaker_id: targetId, by: "user" });
    corrections.push({
      kind: "speaker_link",
      speaker_id: targetId,
      from_person: null,
      to_person: linked.person.id,
      by: "user",
    });
  }

  if (u.speaker === targetId) {
    return { transcript: t, people: nextPeople, corrections: [], countsAsReview: false };
  }
  corrections.push({
    kind: "speaker",
    utterance_id: utteranceId,
    from: u.speaker,
    to: targetId,
    start: u.start,
    end: u.end,
    by: "user",
  });
  return {
    transcript: {
      speakers,
      utterances: t.utterances.map((x) =>
        x.id === utteranceId ? { ...x, speaker: targetId, speaker_confidence: null } : x,
      ),
    },
    people: nextPeople,
    corrections,
    countsAsReview: true,
  };
}

export function renameSpeaker(t: Transcript, people: Person[], speakerId: string, rawName: string): OpResult {
  const speaker = t.speakers.find((s) => s.id === speakerId);
  if (!speaker) throw new MockCommandError("not_found", "화자를 찾을 수 없습니다.");
  const name = rawName.trim();
  let nextPeople = people;
  let updated: Speaker;
  if (name === "") {
    updated = { ...speaker, person_id: null, link: "unassigned", name: speaker.label };
  } else {
    const linked = findOrCreatePerson(people, name);
    nextPeople = linked.people;
    updated = { ...speaker, person_id: linked.person.id, link: "confirmed", name: linked.person.name };
  }
  return {
    transcript: { ...t, speakers: t.speakers.map((s) => (s.id === speakerId ? updated : s)) },
    people: nextPeople,
    corrections: [
      {
        kind: "speaker_link",
        speaker_id: speakerId,
        from_person: speaker.person_id,
        to_person: updated.person_id,
        by: "user",
      },
    ],
    countsAsReview: true,
  };
}

export interface SplitOptions {
  wordStartSec?: number;
}

export function computeSplitSec(u: Utterance, atChar: number, totalChars: number, opts: SplitOptions = {}): number {
  const middle = (u.start + u.end) / 2;
  const candidate = opts.wordStartSec ?? u.start + (u.end - u.start) * (atChar / totalChars);
  return candidate > u.start && candidate < u.end ? candidate : middle;
}

export function splitUtterance(t: Transcript, utteranceId: string, atChar: number, opts: SplitOptions = {}): OpResult {
  const u = findUtterance(t, utteranceId);
  const chars = Array.from(u.text);
  if (!Number.isInteger(atChar) || atChar <= 0 || atChar >= chars.length) {
    throw new MockCommandError("invalid_input", "나눌 위치가 올바르지 않습니다.");
  }
  const [headRaw, tailRaw] = splitText(u.text, atChar);
  const head = headRaw.trim();
  const tail = tailRaw.trim();
  if (head === "" || tail === "") {
    throw new MockCommandError("invalid_input", "나눈 앞뒤 문장이 모두 비어 있지 않아야 합니다.");
  }
  const sameAsRaw = u.raw_text != null && u.raw_text === u.text;
  const wordStart = sameAsRaw ? opts.wordStartSec : undefined;
  const atSec = computeSplitSec(u, atChar, chars.length, { wordStartSec: wordStart });
  const newId = nextUtteranceId(t);

  let headRawText: string | null = null;
  let tailRawText: string | null = null;
  if (sameAsRaw) {
    const [r1, r2] = splitText(u.raw_text!, atChar);
    headRawText = r1.trim();
    tailRawText = r2.trim();
  }

  const first: Utterance = { ...u, end: atSec, text: head, raw_text: headRawText, speaker_confidence: null };
  const second: Utterance = {
    ...u,
    id: newId,
    start: atSec,
    text: tail,
    raw_text: tailRawText,
    speaker_confidence: null,
  };
  const utterances = t.utterances.flatMap((x) => (x.id === utteranceId ? [first, second] : [x]));
  utterances.sort((a, b) => a.start - b.start || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  return {
    transcript: { ...t, utterances },
    people: [],
    corrections: [
      { kind: "split", utterance_id: utteranceId, at_char: atChar, at_sec: atSec, new_ids: [utteranceId, newId], by: "user" },
    ],
    countsAsReview: false,
  };
}

export function speakerNamesUsed(t: Transcript): string[] {
  const used = new Set(t.utterances.map((u) => u.speaker));
  return t.speakers.filter((s) => used.has(s.id)).map((s) => s.name);
}
