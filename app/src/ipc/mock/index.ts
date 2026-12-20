import type { KirokuApi, Unlisten } from "../api";
import {
  STEPS,
  type ConnectorStatus,
  type EventMap,
  type EventName,
  type MeetingDetail,
  type MicPermission,
  type Person,
  type Project,
  type RecordingState,
  type Settings,
  type Step,
  type Transcript,
  type Waveform,
} from "../types";
import { now as clockNow } from "../../lib/clock";
import { toRfc3339Local, localDateKey } from "../../lib/time";
import { createToneWav } from "./audio";
import { DATA_ROOT, buildSeed, folderName, folderPathOf, stepsOf, type MockMeeting } from "./data";
import { buildExport } from "./exporter";
import {
  MockCommandError,
  editSpeaker,
  editText,
  renameSpeaker,
  speakerNamesUsed,
  splitUtterance,
  type Correction,
  type OpResult,
} from "./ops";
import { createRng } from "./random";
import { generateUtterances } from "./sentences";

export interface MockOptions {
  scenario?: "default" | "empty";
  latencyMs?: number;
  stepMs?: number;
  nowMs?: () => number;
  /** 시작할 때의 마이크 권한. 기본값 granted */
  micPermission?: MicPermission;
  /** request_mic_permission 에서 사용자가 선택하는 답. 기본값 granted */
  micRequestResult?: MicPermission;
  /** 첫 실행 안내를 마쳤는지. 기본값 true */
  onboardingDone?: boolean;
  /** 기본값 false */
  recordOnLaunch?: boolean;
  /** "missing" 이면 기능 셋 모두 커넥터를 찾을 수 없다. 기본값 "default" */
  connectors?: "default" | "missing";
  /** 오류 경계를 시험하기 위해 프로젝트 목록을 깨진 값으로 돌려준다 */
  crash?: boolean;
}

export interface MockCall {
  name: string;
  args: unknown[];
}

export interface MockApi extends KirokuApi {
  corrections(meetingId: string): Correction[];
  /** 시험용: 호출한 명령의 기록(마이크 권한, 전사 언어, 설정, 녹음 시작 등) */
  calls: MockCall[];
  /** 시험용: 사용자가 시스템 설정에서 권한을 바꾼 것처럼 상태를 바꾼다 */
  setMicPermission(p: MicPermission): void;
  /** 시험용: 메뉴바에서 녹음을 시작하려다 권한이 없을 때의 이벤트를 보낸다 */
  emitMicPermissionNeeded(): void;
  dispose(): void;
}

const INSTALL_TICKS = 6;
const PROCESS_TICKS = 8;

function fail(code: string, message: string): never {
  throw new MockCommandError(code, message);
}

export function createMockApi(options: MockOptions = {}): MockApi {
  const latencyMs = options.latencyMs ?? 60;
  const stepMs = options.stepMs ?? 2400;
  const nowMs = options.nowMs ?? clockNow;
  const seed = buildSeed(options.scenario ?? "default", options.connectors ?? "default");
  let micPermission: MicPermission = options.micPermission ?? "granted";
  const calls: MockCall[] = [];
  const log = (name: string, ...args: unknown[]) => void calls.push({ name, args });

  const meetings = new Map(seed.meetings.map((m) => [m.summary.id, m]));
  const projects = [...seed.projects];
  let people: Person[] = seed.people;
  let connectors: ConnectorStatus[] = seed.connectors;
  const terms = seed.terms;
  let settings: Settings = {
    data_root: DATA_ROOT,
    language: "ko",
    input_device: null,
    last_project: projects.includes("제품 기획") ? "제품 기획" : "미분류",
    record_on_launch: options.recordOnLaunch ?? false,
    onboarding_done: options.onboardingDone ?? true,
  };

  const listeners = new Map<EventName, Set<(payload: never) => void>>();
  const emit = <E extends EventName>(event: E, payload: EventMap[E]) => {
    listeners.get(event)?.forEach((h) => h(payload as never));
  };

  let disposed = false;
  let recording: { state: RecordingState; timer: ReturnType<typeof setInterval> } | null = null;
  let recordingCounter = 0;
  const runTokens = new Map<string, number>();
  const audioUrls = new Map<string, string>();

  const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
  const wait = () => (latencyMs > 0 ? sleep(latencyMs) : Promise.resolve());

  const getMeeting = (id: string): MockMeeting => {
    const m = meetings.get(id);
    if (!m) fail("not_found", "회의를 찾을 수 없습니다.");
    return m;
  };

  const refreshSummary = (m: MockMeeting) => {
    const t = m.transcript;
    m.summary = {
      ...m.summary,
      utterance_count: t?.utterances.length ?? 0,
      speaker_names: t && !m.provisional ? speakerNamesUsed(t) : [],
    };
  };

  const durationOf = (m: MockMeeting): number => {
    if (m.summary.duration_sec != null) return m.summary.duration_sec;
    const last = m.transcript?.utterances[m.transcript.utterances.length - 1];
    return last ? last.end + 5 : 60;
  };

  const touch = (m: MockMeeting) => {
    refreshSummary(m);
    emit("meeting-changed", { meeting_id: m.summary.id });
  };

  const applyOp = (id: string, op: (t: Transcript) => OpResult): Transcript => {
    const m = getMeeting(id);
    if (m.summary.status === "unreadable") fail("unreadable", "읽을 수 없는 회의는 수정할 수 없습니다.");
    if (m.provisional || !m.transcript) fail("provisional", "화자 구분이 완료되기 전에는 수정할 수 없습니다.");
    const result = op(m.transcript);
    if (result.corrections.length === 0) return m.transcript;
    m.transcript = result.transcript;
    people = result.people.length > 0 ? result.people : people;
    const at = toRfc3339Local(nowMs());
    for (const c of result.corrections) m.corrections.push({ at, ...c } as Correction);
    if (result.countsAsReview && !m.summary.speakers_reviewed) {
      m.summary = { ...m.summary, speakers_reviewed: true };
    }
    touch(m);
    return m.transcript;
  };

  const generatedTranscript = (m: MockMeeting): Transcript => {
    const duration = durationOf(m);
    const speakers = [1, 2].map((n) => ({
      id: `s${n}`,
      label: `화자 ${n}`,
      person_id: null,
      link: "unassigned" as const,
      name: `화자 ${n}`,
    }));
    const count = Math.min(30, Math.max(3, Math.round(duration / 5)));
    const seedNum = [...m.summary.id].reduce((a, c) => a + c.charCodeAt(0), 0);
    return { speakers, utterances: generateUtterances({ seed: seedNum, count, speakers, fitDurationSec: duration }) };
  };

  const runProcessing = async (id: string, from?: Step) => {
    const token = (runTokens.get(id) ?? 0) + 1;
    runTokens.set(id, token);
    const alive = () => !disposed && meetings.has(id) && runTokens.get(id) === token;
    const m = getMeeting(id);
    const firstPending = STEPS.find((s) => m.summary.steps[s].state !== "done" && m.summary.steps[s].state !== "skipped");
    const startAt = from ?? firstPending ?? "transcription";
    const pipeline = STEPS.slice(STEPS.indexOf(startAt));

    const setStep = (step: Step, state: MockMeeting["summary"]["steps"][Step]["state"], fraction: number | null) => {
      m.summary = {
        ...m.summary,
        steps: { ...m.summary.steps, [step]: { state, error: null, fraction } },
      };
      emit("processing-progress", { meeting_id: id, step, state, fraction });
    };

    for (const s of STEPS) {
      if (pipeline.includes(s)) {
        m.summary = { ...m.summary, steps: { ...m.summary.steps, [s]: { state: "pending", error: null, fraction: null } } };
      }
    }
    m.summary = { ...m.summary, status: "processing", error: null };
    emit("meetings-changed", null);
    emit("meeting-changed", { meeting_id: id });

    const finalTranscript = generatedTranscript(m);
    for (const step of pipeline) {
      for (let k = 0; k <= PROCESS_TICKS; k++) {
        if (!alive()) return;
        setStep(step, k === 0 ? "running" : "running", k / PROCESS_TICKS);
        if (k === 0) emit("meeting-changed", { meeting_id: id });
        await sleep(stepMs / PROCESS_TICKS);
      }
      if (!alive()) return;
      setStep(step, "done", 1);
      if (step === "transcription") {
        m.transcript = {
          speakers: [],
          utterances: finalTranscript.utterances.map((u) => ({ ...u, speaker: null, speaker_confidence: null })),
        };
        m.provisional = true;
      }
      if (step === "merge") {
        m.transcript = finalTranscript;
        m.provisional = false;
        m.summary = { ...m.summary, status: "ready" };
        emit("meetings-changed", null);
      }
      touch(m);
    }
  };

  const projectList = (): Project[] =>
    projects.map((name) => ({
      name,
      meeting_count: [...meetings.values()].filter((m) => m.summary.project === name).length,
    }));

  const peaksFor = (m: MockMeeting): Waveform => {
    const duration = durationOf(m);
    const pps = m.peaksPerSec;
    const rng = createRng(m.summary.id.length * 977 + Math.floor(duration));
    const n = Math.ceil(duration * pps);
    const peaks = new Array<number>(n);
    const utts = m.transcript?.utterances ?? [];
    let ui = 0;
    let level = 20;
    for (let i = 0; i < n; i++) {
      const t = i / pps;
      while (ui < utts.length && utts[ui]!.end < t) ui++;
      const speaking = utts.length > 0 ? ui < utts.length && utts[ui]!.start <= t : rng() > 0.35;
      const target = speaking ? 70 + rng() * 150 : 4 + rng() * 22;
      level += (target - level) * 0.5;
      peaks[i] = Math.max(0, Math.min(255, Math.round(level)));
    }
    return { peaks_per_sec: pps, duration_sec: duration, peaks };
  };

  const startConnectorInstall = async (name: string, keys: string[]) => {
    const target = connectors.find((c) => c.name === name);
    if (!target) fail("not_found", "커넥터를 찾을 수 없습니다.");
    for (const key of keys) {
      const item = target.items.find((i) => i.key === key);
      if (!item || !item.installable) fail("invalid_input", "설치할 수 없는 항목입니다.");
    }
    for (const key of keys) {
      for (let k = 0; k <= INSTALL_TICKS; k++) {
        emit("connector-install", { name, key, fraction: k / INSTALL_TICKS, message: "다운로드 중", done: false, error: null });
        await sleep(latencyMs === 0 ? 0 : 220);
      }
      connectors = connectors.map((c) =>
        c.name !== name
          ? c
          : {
              ...c,
              items: c.items.map((i) => (i.key === key ? { ...i, ok: true, detail: "설치되었습니다", installable: false } : i)),
            },
      );
      emit("connector-install", { name, key, fraction: 1, message: "설치 완료", done: true, error: null });
    }
    connectors = connectors.map((c) =>
      c.name === name && c.items.every((i) => i.ok) ? { ...c, ready: true, error: null, model_id: "speaker-embedding-v1" } : c,
    );
  };

  const api: MockApi = {
    corrections: (id) => [...getMeeting(id).corrections],
    calls,
    setMicPermission(p) {
      micPermission = p;
    },
    emitMicPermissionNeeded() {
      emit("mic-permission-needed", null);
    },
    dispose() {
      disposed = true;
      if (recording) clearInterval(recording.timer);
      for (const url of audioUrls.values()) URL.revokeObjectURL(url);
    },

    async getSettings() {
      await wait();
      return { ...settings };
    },
    async updateSettings(patch) {
      log("update_settings", patch);
      await wait();
      settings = { ...settings, ...patch };
      if (patch.data_root) emit("meetings-changed", null);
      return { ...settings };
    },
    async listInputDevices() {
      await wait();
      return [
        { id: "builtin", name: "내장 마이크", is_default: true },
        { id: "usb", name: "외장 USB 마이크", is_default: false },
        { id: "headset", name: "헤드셋 마이크", is_default: false },
      ];
    },
    async getRecordingState() {
      await wait();
      return recording ? { ...recording.state } : null;
    },
    async getMicPermission() {
      await wait();
      return micPermission;
    },
    async requestMicPermission() {
      log("request_mic_permission");
      await wait();
      if (micPermission === "undetermined") micPermission = options.micRequestResult ?? "granted";
      return micPermission;
    },
    async openMicSettings() {
      log("open_mic_settings");
      await wait();
    },
    async revealConnectorsFolder() {
      log("reveal_connectors_folder");
      await wait();
    },
    async setRecordingLanguage(language) {
      log("set_recording_language", language);
      await wait();
      if (!recording) fail("invalid_state", "녹음 중이 아닙니다.");
      if (language.trim() === "") fail("invalid_input", "전사 언어를 선택해 주세요.");
      settings = { ...settings, language };
      recording.state = { ...recording.state, language };
      getMeeting(recording.state.meeting_id).language = language;
      emit("recording-state", { ...recording.state });
      return { ...recording.state };
    },
    async startRecording() {
      log("start_recording");
      await wait();
      if (recording) fail("already_recording", "이미 녹음 중입니다.");
      if (micPermission !== "granted") fail("mic_permission", "마이크 권한이 필요합니다. 시스템 설정에서 허용해 주세요.");
      recordingCounter += 1;
      const startedAt = toRfc3339Local(nowMs());
      const id = `mock-rec-${recordingCounter}`;
      const project = settings.last_project;
      const record: MockMeeting = {
        summary: {
          id,
          project,
          title: "",
          display_title: folderName(startedAt, ""),
          started_at: startedAt,
          duration_sec: null,
          status: "recording",
          audio_state: "lossless",
          speakers_reviewed: false,
          utterance_count: 0,
          speaker_names: [],
          steps: stepsOf({}),
          error: null,
        },
        folderPath: folderPathOf(project, startedAt, ""),
        language: settings.language,
        transcript: null,
        provisional: false,
        hasWaveform: false,
        peaksPerSec: 50,
        corrections: [],
      };
      meetings.set(id, record);
      const state: RecordingState = { meeting_id: id, started_at: startedAt, device_name: "내장 마이크", language: settings.language };
      const t0 = nowMs();
      const timer = setInterval(() => {
        const t = (nowMs() - t0) / 1000;
        const envelope = 0.5 + 0.5 * Math.sin(t * 2.3) * Math.sin(t * 0.7 + 1);
        const rms = Math.min(1, Math.max(0.02, 0.08 + envelope * 0.22 + Math.random() * 0.06));
        emit("recording-level", { rms, peak: Math.min(1, rms * 1.8 + Math.random() * 0.1) });
      }, 100);
      recording = { state, timer };
      emit("recording-state", state);
      emit("meetings-changed", null);
      return { ...state };
    },
    async stopRecording() {
      await wait();
      if (!recording) fail("not_recording", "녹음 중이 아닙니다.");
      const { state, timer } = recording;
      clearInterval(timer);
      recording = null;
      const m = getMeeting(state.meeting_id);
      const duration = Math.max(1, (nowMs() - Date.parse(state.started_at)) / 1000);
      m.summary = { ...m.summary, status: "processing", duration_sec: Math.round(duration * 10) / 10 };
      m.hasWaveform = true;
      emit("recording-state", null);
      emit("meetings-changed", null);
      emit("recording-stopped", { meeting_id: m.summary.id });
      void runProcessing(m.summary.id);
      return m.summary;
    },

    async listProjects() {
      await wait();
      if (options.crash) return {} as unknown as Project[];
      return projectList();
    },
    async createProject(name) {
      await wait();
      const trimmed = name.trim();
      if (trimmed === "") fail("invalid_input", "프로젝트 이름을 입력해 주세요.");
      if (projects.includes(trimmed)) fail("already_exists", "이미 존재하는 프로젝트입니다.");
      projects.push(trimmed);
      emit("meetings-changed", null);
      return { name: trimmed, meeting_count: 0 };
    },
    async listMeetings(query) {
      await wait();
      return [...meetings.values()]
        .map((m) => m.summary)
        .filter((s) => (query.project ? s.project === query.project : true))
        .filter((s) => {
          const key = localDateKey(s.started_at);
          return (!query.from || key >= query.from) && (!query.to || key <= query.to);
        })
        .sort((a, b) => Date.parse(b.started_at) - Date.parse(a.started_at));
    },
    async getMeeting(id): Promise<MeetingDetail> {
      await wait();
      const m = getMeeting(id);
      const hasAudio = m.summary.audio_state !== "deleted" && m.summary.status !== "unreadable" && m.summary.status !== "recording";
      return {
        summary: m.summary,
        folder_path: m.folderPath,
        language: m.language,
        audio_path: hasAudio ? `mock://audio/${id}` : null,
        transcript: m.transcript,
        provisional: m.provisional,
      };
    },
    async getWaveform(id) {
      await wait();
      const m = getMeeting(id);
      return m.hasWaveform ? peaksFor(m) : null;
    },
    async setMeetingInfo(id, info) {
      await wait();
      const m = getMeeting(id);
      if (m.summary.status === "unreadable") fail("unreadable", "읽을 수 없는 회의는 수정할 수 없습니다.");
      const title = info.title !== undefined ? info.title.trim() : m.summary.title;
      let project = m.summary.project;
      if (info.project !== undefined) {
        project = info.project.trim();
        if (project === "") fail("invalid_input", "프로젝트 이름을 입력해 주세요.");
        if (!projects.includes(project)) projects.push(project);
        settings = { ...settings, last_project: project };
      }
      m.summary = {
        ...m.summary,
        title,
        project,
        display_title: title || folderName(m.summary.started_at, ""),
      };
      m.folderPath = folderPathOf(project, m.summary.started_at, title);
      emit("meetings-changed", null);
      emit("meeting-changed", { meeting_id: id });
      return m.summary;
    },
    async retryProcessing(id, fromStep) {
      await wait();
      const m = getMeeting(id);
      if (m.summary.status === "unreadable" || m.summary.status === "recording") {
        fail("invalid_state", "지금은 다시 처리할 수 없습니다.");
      }
      if (m.summary.audio_state === "deleted" && (fromStep ?? "merge") !== "merge") {
        fail("audio_deleted", "음원이 삭제된 회의는 회의록 생성 단계만 다시 처리할 수 있습니다.");
      }
      void runProcessing(id, fromStep);
      return m.summary;
    },

    async editUtteranceText(id, uid, text) {
      await wait();
      return applyOp(id, (t) => editText(t, uid, text));
    },
    async editUtteranceSpeaker(id, uid, choice) {
      await wait();
      return applyOp(id, (t) => editSpeaker(t, people, uid, choice));
    },
    async renameSpeaker(id, speakerId, name) {
      await wait();
      return applyOp(id, (t) => renameSpeaker(t, people, speakerId, name));
    },
    async splitUtterance(id, uid, atChar) {
      await wait();
      return applyOp(id, (t) => splitUtterance(t, uid, atChar));
    },
    async setReviewed(id, value) {
      await wait();
      const m = getMeeting(id);
      m.summary = { ...m.summary, speakers_reviewed: value };
      m.corrections.push({ at: toRfc3339Local(nowMs()), kind: "review", value, by: "button" });
      emit("meeting-changed", { meeting_id: id });
      emit("meetings-changed", null);
      return m.summary;
    },

    async listPeople() {
      await wait();
      return people.map((p) => ({ ...p }));
    },
    async getTerms(project) {
      await wait();
      return [...(terms[project ?? ""] ?? [])];
    },
    async setTerms(list, project) {
      await wait();
      const cleaned: string[] = [];
      for (const raw of list) {
        const t = raw.trim();
        if (t !== "" && !cleaned.includes(t)) cleaned.push(t);
      }
      terms[project ?? ""] = cleaned;
      return [...cleaned];
    },

    async exportText(id, format) {
      await wait();
      const m = getMeeting(id);
      if (!m.transcript) fail("no_transcript", "내보낼 회의록이 없습니다.");
      return buildExport(m.summary, m.transcript, format);
    },
    async copyExport(id, format) {
      const text = await api.exportText(id, format);
      try {
        await navigator.clipboard?.writeText(text);
      } catch {
        // 클립보드 권한이 없는 브라우저에서는 복사를 건너뛴다.
      }
    },
    async saveExport(id, format) {
      const text = await api.exportText(id, format);
      const m = getMeeting(id);
      if (typeof document !== "undefined") {
        const url = URL.createObjectURL(new Blob([text], { type: "text/plain;charset=utf-8" }));
        const a = document.createElement("a");
        a.href = url;
        a.download = `${m.summary.display_title}.${format}`;
        a.click();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
      }
      return `${m.folderPath}/${m.summary.display_title}.${format}`;
    },
    async revealMeeting(id) {
      await wait();
      getMeeting(id);
    },
    async deleteAudio(id) {
      await wait();
      const m = getMeeting(id);
      if (m.summary.audio_state === "deleted") fail("invalid_state", "이미 음원이 삭제된 회의입니다.");
      m.summary = { ...m.summary, audio_state: "deleted" };
      touch(m);
      emit("meetings-changed", null);
      return m.summary;
    },
    async deleteMeeting(id) {
      await wait();
      getMeeting(id);
      meetings.delete(id);
      emit("meetings-changed", null);
    },

    async checkConnectors() {
      await wait();
      return connectors.map((c) => ({ ...c, items: c.items.map((i) => ({ ...i })) }));
    },
    async installConnectorItems(name, keys) {
      await wait();
      await startConnectorInstall(name, keys);
    },

    async on<E extends EventName>(event: E, handler: (payload: EventMap[E]) => void): Promise<Unlisten> {
      let set = listeners.get(event);
      if (!set) listeners.set(event, (set = new Set()));
      const entry = (payload: never) => handler(payload as EventMap[E]);
      const target = set;
      target.add(entry);
      return () => {
        target.delete(entry);
      };
    },
    audioUrl(path) {
      const id = path.replace("mock://audio/", "");
      const cached = audioUrls.get(id);
      if (cached) return cached;
      const m = meetings.get(id);
      if (!m || typeof Blob === "undefined") return path;
      const url = URL.createObjectURL(new Blob([createToneWav(durationOf(m))], { type: "audio/wav" }));
      audioUrls.set(id, url);
      return url;
    },
    async pickFolder(current) {
      if (typeof window === "undefined") return null;
      return window.prompt("저장 위치로 사용할 폴더 경로 (모의 구현)", current);
    },
  };
  return api;
}
