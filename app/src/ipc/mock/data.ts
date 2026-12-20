import {
  STEPS,
  type ConnectorStatus,
  type MeetingSummary,
  type Person,
  type Speaker,
  type Step,
  type StepInfo,
  type Transcript,
  type Utterance,
} from "../types";
import type { Correction } from "./ops";
import { speakerNamesUsed } from "./ops";
import { generateUtterances } from "./sentences";

export const DATA_ROOT = "/Users/me/Documents/Kiroku";

export interface MockMeeting {
  summary: MeetingSummary;
  folderPath: string;
  language: string;
  transcript: Transcript | null;
  provisional: boolean;
  hasWaveform: boolean;
  peaksPerSec: number;
  corrections: Correction[];
}

export interface Seed {
  meetings: MockMeeting[];
  projects: string[];
  people: Person[];
  connectors: ConnectorStatus[];
  terms: Record<string, string[]>;
}

export function stepsOf(partial: Partial<Record<Step, Partial<StepInfo>>>): Record<Step, StepInfo> {
  const out = {} as Record<Step, StepInfo>;
  for (const s of STEPS) out[s] = { state: "pending", error: null, fraction: null, ...partial[s] };
  return out;
}

export const ALL_DONE = stepsOf({
  transcription: { state: "done" },
  diarization: { state: "done" },
  embedding: { state: "done" },
  merge: { state: "done" },
});

export function folderName(startedAt: string, title: string): string {
  const base = `${startedAt.slice(0, 10)} ${startedAt.slice(11, 13)}${startedAt.slice(14, 16)}`;
  return title ? `${base} ${title}` : base;
}

export function folderPathOf(project: string, startedAt: string, title: string): string {
  return `${DATA_ROOT}/${project}/${folderName(startedAt, title)}`;
}

interface MeetingInit {
  id: string;
  project: string;
  title: string;
  startedAt: string;
  durationSec: number | null;
  status: MeetingSummary["status"];
  audioState?: MeetingSummary["audio_state"];
  reviewed?: boolean;
  steps?: Record<Step, StepInfo>;
  transcript?: Transcript | null;
  provisional?: boolean;
  error?: string | null;
  hasWaveform?: boolean;
  peaksPerSec?: number;
  folderTitle?: string;
}

function lastEnd(t: Transcript | null): number | null {
  const last = t?.utterances[t.utterances.length - 1];
  return last ? Math.ceil(last.end) + 5 : null;
}

export function makeMeeting(init: MeetingInit): MockMeeting {
  const transcript = init.transcript ?? null;
  const summary: MeetingSummary = {
    id: init.id,
    project: init.project,
    title: init.title,
    display_title: init.title || folderName(init.startedAt, ""),
    started_at: init.startedAt,
    duration_sec: init.durationSec ?? lastEnd(transcript),
    status: init.status,
    audio_state: init.audioState ?? "lossless",
    speakers_reviewed: init.reviewed ?? false,
    utterance_count: transcript?.utterances.length ?? 0,
    speaker_names: transcript && !init.provisional ? speakerNamesUsed(transcript) : [],
    steps: init.steps ?? ALL_DONE,
    error: init.error ?? null,
  };
  if (init.folderTitle) summary.display_title = init.folderTitle;
  return {
    summary,
    folderPath: folderPathOf(init.project, init.startedAt, init.title),
    language: "ko",
    transcript,
    provisional: init.provisional ?? false,
    hasWaveform: init.hasWaveform ?? init.status !== "unreadable",
    peaksPerSec: init.peaksPerSec ?? 50,
    corrections: [],
  };
}

export const PEOPLE: Person[] = [
  { id: "p_MOCK0001", name: "김민수" },
  { id: "p_MOCK0002", name: "박지훈" },
  { id: "p_MOCK0003", name: "이서연" },
  { id: "p_MOCK0004", name: "정하늘" },
  { id: "p_MOCK0005", name: "최유진" },
];

function speaker(n: number, person: Person | null, link: Speaker["link"] = "confirmed"): Speaker {
  const label = `화자 ${n}`;
  return {
    id: `s${n}`,
    label,
    person_id: person?.id ?? null,
    link: person ? link : "unassigned",
    name: person?.name ?? label,
  };
}

type Row = [id: number, start: number, end: number, speaker: number, text: string, raw: string | null, conf: number | null];

function utterancesFromRows(rows: Row[]): Utterance[] {
  return rows.map(([id, start, end, spk, text, raw, conf]) => ({
    id: `u${String(id).padStart(4, "0")}`,
    track: "mic",
    start,
    end,
    speaker: `s${spk}`,
    text,
    raw_text: raw,
    speaker_confidence: conf,
  }));
}

function readyTranscript(): Transcript {
  const rows: Row[] = [
    [1, 0.0, 6.2, 1, "안녕하세요, 모두 모이셨으면 이번 주 제품 회의를 시작하겠습니다.", null, 0.96],
    [2, 6.8, 12.4, 1, "먼저 지난주에 정리한 온보딩 개선 건부터 진행 상황을 확인해 보죠.", null, 0.94],
    [3, 13.1, 21.0, 2, "네, 가입 단계를 다섯 단계에서 세 단계로 줄였고요. 내부 테스트에서는 이탈률이 눈에 띄게 줄었습니다.", "네, 가입 단계를 다섯 단계에서 세 단계로 줄였고요. 내부 테스트에서는 이탈율이 눈에 띄게 줄었습니다.", 0.91],
    [4, 21.4, 26.9, 2, "다만 이메일 인증 화면에서 아직 헷갈린다는 의견이 몇 건 있었습니다.", null, 0.88],
    [5, 27.5, 33.2, 3, "인증 메일이 스팸함으로 들어가는 경우도 있어서, 안내 문구를 화면에 같이 넣는 게 좋겠습니다.", null, 0.83],
    [6, 33.9, 38.0, 1, "좋습니다. 그 부분은 디자인 쪽에서 이번 주 안에 시안을 주실 수 있나요?", null, 0.92],
    [7, 38.6, 41.5, 4, "네, 수요일까지 공유드리겠습니다.", null, 0.31],
    [8, 42.0, 50.3, 1, "그럼 다음 안건으로 넘어가겠습니다. 카나리 배포 일정인데요, 지훈 님이 말씀해 주시겠어요?", null, 0.93],
    [9, 51.0, 58.8, 3, "백엔드 준비는 끝났고, 카나리 배포는 목요일 오전으로 하죠. 전체 사용자의 5퍼센트부터 시작하겠습니다.", "백엔드 준비는 끝났고, 카나리 배포는 목요일 오전으로 하조. 전체 사용자의 5퍼센트부터 시작하겠습니다", 0.9],
    [10, 59.4, 63.0, 5, "모니터링 대시보드는 누가 보나요?", null, 0.42],
    [11, 63.6, 70.2, 3, "제가 첫 두 시간은 직접 보고, 이상이 있으면 바로 채널에 공유하겠습니다.", null, 0.87],
    [12, 71.0, 77.5, 2, "롤백 기준도 미리 정해 두면 좋겠어요. 오류율이 얼마 이상이면 되돌릴지요.", null, 0.9],
    [13, 78.1, 86.4, 3, "오류율이 1퍼센트를 넘거나 응답 시간이 평소의 두 배가 되면 되돌리는 걸로 하겠습니다.", null, 0.89],
    [14, 87.0, 90.2, 6, "그 기준이면 괜찮을 것 같습니다.", null, 0.55],
    [15, 90.9, 98.0, 1, "마지막으로 다음 분기 로드맵 이야기인데, 우선순위를 다시 정리해야 할 것 같습니다.", null, null],
    [16, 98.6, 107.9, 2, "고객 인터뷰에서 가장 많이 나온 요청이 검색 기능 개선이었어요. 이걸 최우선으로 올리면 좋겠습니다.", null, 0.9],
    [17, 108.5, 114.0, 4, "동의합니다. 다만 일정이 빠듯해서 범위를 먼저 줄여야 합니다.", null, 0.47],
    [18, 114.6, 122.0, 1, "그럼 범위는 다음 회의에서 확정하고, 오늘 논의한 내용은 제가 정리해서 공유하겠습니다. 수고하셨습니다.", null, 0.95],
  ];
  const utterances = utterancesFromRows(rows).map((u, i) => ({
    ...u,
    raw_text: rows[i]![5] ?? u.text,
  }));
  return {
    speakers: [
      speaker(1, PEOPLE[0]!),
      speaker(2, PEOPLE[2]!),
      speaker(3, PEOPLE[1]!),
      speaker(4, null),
      speaker(5, null),
      speaker(6, null),
    ],
    utterances,
  };
}

function twoSpeakerTranscript(seed: number, count: number, fit: number, people: [Person, Person]): Transcript {
  const speakers = [speaker(1, people[0]), speaker(2, people[1])];
  return { speakers, utterances: generateUtterances({ seed, count, speakers, fitDurationSec: fit, editedRate: 0.1 }) };
}

function longTranscript(): Transcript {
  const speakers = [
    speaker(1, PEOPLE[0]!),
    speaker(2, PEOPLE[2]!),
    speaker(3, PEOPLE[1]!),
    speaker(4, PEOPLE[4]!),
    speaker(5, null),
  ];
  return { speakers, utterances: generateUtterances({ seed: 7, count: 3000, speakers, charsPerSec: 14, gapScale: 0.25 }) };
}

function singleSpeakerTranscript(): Transcript {
  const speakers = [speaker(1, null)];
  const utterances = generateUtterances({ seed: 33, count: 14, speakers, fitDurationSec: 300 }).map((u) => ({
    ...u,
    speaker_confidence: null,
  }));
  return { speakers, utterances };
}

function provisionalTranscript(): Transcript {
  return { speakers: [], utterances: generateUtterances({ seed: 21, count: 12, speakers: null, fitDurationSec: 1800, editedRate: 0 }) };
}

function connectors(): ConnectorStatus[] {
  return [
    {
      capability: "transcription",
      name: "local-transcriber",
      found: true,
      ready: true,
      model_id: "stt-base-ko",
      items: [
        { key: "runtime", label: "실행 파일", ok: true, detail: "설치되어 있습니다", installable: false, size_bytes: null, source: null },
        { key: "model", label: "전사 모델", ok: true, detail: "stt-base-ko (142 MB)", installable: false, size_bytes: null, source: null },
      ],
      error: null,
    },
    {
      capability: "diarization",
      name: "local-diarizer",
      found: true,
      ready: true,
      model_id: "diar-seg-v1",
      items: [
        { key: "runtime", label: "실행 파일", ok: true, detail: "설치되어 있습니다", installable: false, size_bytes: null, source: null },
        { key: "segmentation", label: "구간 분할 모델", ok: true, detail: "diar-seg-v1 (6 MB)", installable: false, size_bytes: null, source: null },
      ],
      error: null,
    },
    {
      capability: "speaker_embedding",
      name: "local-embedder",
      found: true,
      ready: false,
      model_id: null,
      items: [
        { key: "runtime", label: "실행 파일", ok: true, detail: "설치되어 있습니다", installable: false, size_bytes: null, source: null },
        {
          key: "embedding_model",
          label: "화자 특징 모델",
          ok: false,
          detail: "모델 파일이 없습니다",
          installable: true,
          size_bytes: 38_000_000,
          source: "https://models.example.com/speaker-embedding-v1.onnx",
        },
        {
          key: "label_table",
          label: "보조 사전",
          ok: false,
          detail: "파일이 없습니다",
          installable: true,
          size_bytes: 1_200_000,
          source: "https://models.example.com/speaker-embedding-labels.json",
        },
      ],
      error: "모델이 없어 화자 특징을 추출할 수 없습니다.",
    },
  ];
}

function missingConnectors(): ConnectorStatus[] {
  return connectors().map((c) => ({
    ...c,
    found: false,
    ready: false,
    model_id: null,
    items: [],
    error: "커넥터를 찾을 수 없습니다.",
  }));
}

export function buildSeed(scenario: "default" | "empty", connectorMode: "default" | "missing" = "default"): Seed {
  const common = {
    people: PEOPLE.map((p) => ({ ...p })),
    connectors: connectorMode === "missing" ? missingConnectors() : connectors(),
    terms: { "": ["카나리 배포", "OKR"], "제품 기획": ["온보딩", "로드맵"] } as Record<string, string[]>,
  };
  if (scenario === "empty") {
    return { meetings: [], projects: ["미분류"], ...common };
  }

  const meetings: MockMeeting[] = [
    makeMeeting({
      id: "mock-ready",
      project: "제품 기획",
      title: "주간 제품 회의",
      startedAt: "2026-12-18T14:30:05+09:00",
      durationSec: 126.4,
      status: "ready",
      transcript: readyTranscript(),
    }),
    makeMeeting({
      id: "mock-processing",
      project: "디자인 리뷰",
      title: "신규 온보딩 디자인 리뷰",
      startedAt: "2026-12-18T16:05:00+09:00",
      durationSec: 2412,
      status: "processing",
      steps: stepsOf({ transcription: { state: "running", fraction: 0.42 } }),
    }),
    makeMeeting({
      id: "mock-provisional",
      project: "고객 인터뷰",
      title: "고객 인터뷰 3",
      startedAt: "2026-12-18T11:00:12+09:00",
      durationSec: 1810,
      status: "processing",
      steps: stepsOf({
        transcription: { state: "done" },
        diarization: { state: "running", fraction: 0.6 },
      }),
      transcript: provisionalTranscript(),
      provisional: true,
    }),
    makeMeeting({
      id: "mock-long",
      project: "제품 기획",
      title: "분기 전체 회의 (긴 회의)",
      startedAt: "2026-12-17T10:00:00+09:00",
      durationSec: null,
      status: "ready",
      transcript: longTranscript(),
      peaksPerSec: 10,
    }),
    makeMeeting({
      id: "mock-diar-failed",
      project: "제품 기획",
      title: "스프린트 계획",
      startedAt: "2026-12-15T15:00:00+09:00",
      durationSec: 300,
      status: "ready",
      steps: stepsOf({
        transcription: { state: "done" },
        diarization: { state: "failed", error: "화자 구분 프로그램이 제한 시간 안에 응답하지 않았습니다." },
        embedding: { state: "skipped" },
        merge: { state: "done" },
      }),
      transcript: singleSpeakerTranscript(),
    }),
    makeMeeting({
      id: "mock-stt-failed",
      project: "미분류",
      title: "",
      startedAt: "2026-12-14T09:30:00+09:00",
      durationSec: 905,
      status: "failed",
      steps: stepsOf({
        transcription: { state: "failed", error: "전사 모델을 불러오지 못했습니다. 설정의 커넥터 상태를 확인해 주세요." },
      }),
    }),
    makeMeeting({
      id: "mock-audio-deleted",
      project: "디자인 리뷰",
      title: "디자인 시스템 점검",
      startedAt: "2026-12-10T13:00:00+09:00",
      durationSec: 240,
      status: "ready",
      audioState: "deleted",
      reviewed: true,
      transcript: twoSpeakerTranscript(41, 10, 240, [PEOPLE[3]!, PEOPLE[0]!]),
    }),
    makeMeeting({
      id: "mock-unreadable",
      project: "미분류",
      title: "",
      folderTitle: "2026-12-01 1000 손상된 회의",
      startedAt: "2026-12-01T10:00:00+09:00",
      durationSec: null,
      status: "unreadable",
      error: "meeting.json의 형식이 올바르지 않습니다. (4번째 줄: 쉼표가 빠져 있습니다)",
    }),
    makeMeeting({
      id: "mock-compressed",
      project: "고객 인터뷰",
      title: "고객 인터뷰 1",
      startedAt: "2026-11-28T16:20:00+09:00",
      durationSec: 420,
      status: "ready",
      audioState: "compressed",
      reviewed: true,
      transcript: twoSpeakerTranscript(52, 14, 420, [PEOPLE[4]!, PEOPLE[1]!]),
    }),
  ];
  return { meetings, projects: ["미분류", "제품 기획", "디자인 리뷰", "고객 인터뷰"], ...common };
}
