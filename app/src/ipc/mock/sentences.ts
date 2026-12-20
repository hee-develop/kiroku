import type { Speaker, Utterance } from "../types";
import { createRng, pick } from "./random";

const OPENERS = ["", "", "", "그러면 ", "일단 ", "제가 보기에는 ", "참고로 ", "혹시 ", "그리고 ", "아까 이야기한 것처럼 ", "우선 "];
const SUBJECTS = [
  "검색 결과 화면", "알림 설정", "결제 흐름", "온보딩 가이드", "관리자 페이지", "모바일 앱 첫 화면",
  "데이터 내보내기 기능", "권한 관리", "배포 파이프라인", "고객 문의 대응", "릴리스 노트", "로그인 오류",
  "성능 지표", "다음 스프린트 범위", "디자인 시스템 토큰",
];
const PREDICATES: readonly [pair: [string, string] | null, rest: string][] = [
  [["은", "는"], " 이번 주 안에 정리해서 공유하겠습니다."],
  [null, "에 대한 사용자 반응을 한 번 더 확인해 보면 좋겠습니다."],
  [["은", "는"], " 우선순위를 조금 낮춰도 될 것 같습니다."],
  [null, "에서 발견된 문제는 담당자를 정해서 처리하죠."],
  [["은", "는"], " 현재 일정으로는 빠듯해 보입니다."],
  [["을", "를"], " 먼저 살펴보고 필요하면 범위를 줄이겠습니다."],
  [["은", "는"], " 지난 회의에서 정한 방향대로 진행하면 됩니다."],
  [["과", "와"], " 관련해서 추가로 필요한 자료가 있는지 확인해 주세요."],
  [["은", "는"], " 담당 팀과 한 번 더 이야기해 보겠습니다."],
  [null, "에 대한 결정은 다음 회의로 미루는 게 좋겠습니다."],
];
const SHORT = ["네, 알겠습니다.", "맞습니다.", "좋습니다.", "그렇게 하시죠.", "동의합니다.", "잠시만요, 확인해 보겠습니다.", "네, 그렇습니다."];

function hasBatchim(word: string): boolean {
  const code = word.charCodeAt(word.length - 1);
  return code >= 0xac00 && code <= 0xd7a3 && (code - 0xac00) % 28 !== 0;
}

export function randomSentence(rng: () => number): string {
  if (rng() < 0.18) return pick(rng, SHORT);
  const subject = pick(rng, SUBJECTS);
  const [pair, rest] = pick(rng, PREDICATES);
  const particle = pair ? (hasBatchim(subject) ? pair[0] : pair[1]) : "";
  return `${pick(rng, OPENERS)}${subject}${particle}${rest}`.replace(/^\s+/, "");
}

export interface GenOptions {
  seed: number;
  count: number;
  speakers: readonly Speaker[] | null;
  idStart?: number;
  startAt?: number;
  fitDurationSec?: number;
  editedRate?: number;
  charsPerSec?: number;
  gapScale?: number;
}

export function generateUtterances(opts: GenOptions): Utterance[] {
  const rng = createRng(opts.seed);
  const out: Utterance[] = [];
  let t = opts.startAt ?? 0;
  let speakerIdx = 0;
  let runLeft = 0;
  for (let i = 0; i < opts.count; i++) {
    if (opts.speakers && runLeft <= 0) {
      speakerIdx = Math.floor(rng() * opts.speakers.length);
      runLeft = 1 + Math.floor(rng() * 4);
    }
    runLeft--;
    const text = randomSentence(rng);
    const dur = Math.max(1.0, Array.from(text).length / (opts.charsPerSec ?? 6.5));
    const start = t;
    const end = start + dur;
    t = end + (0.3 + rng() * 0.9) * (opts.gapScale ?? 1);
    const edited = rng() < (opts.editedRate ?? 0.03);
    const confidence = opts.speakers ? (rng() < 0.07 ? 0.25 + rng() * 0.25 : 0.6 + rng() * 0.39) : null;
    out.push({
      id: `u${String((opts.idStart ?? 1) + i).padStart(4, "0")}`,
      track: "mic",
      start: round2(start),
      end: round2(end),
      speaker: opts.speakers ? opts.speakers[speakerIdx]!.id : null,
      text,
      raw_text: edited ? text.replace("습니다", "슴니다").replace("하죠", "하조") : text,
      speaker_confidence: confidence == null ? null : round2(confidence),
    });
  }
  if (opts.fitDurationSec && out.length > 0) {
    const last = out[out.length - 1]!;
    const scale = (opts.fitDurationSec - 0.5) / last.end;
    for (const u of out) {
      u.start = round2(u.start * scale);
      u.end = round2(u.end * scale);
    }
  }
  return out;
}

export function round2(n: number): number {
  return Math.round(n * 100) / 100;
}
