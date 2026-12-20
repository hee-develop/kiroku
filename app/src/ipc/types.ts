export type Step = "transcription" | "diarization" | "embedding" | "merge";
export type StepState = "pending" | "running" | "done" | "failed" | "skipped";
export type MeetingStatus = "recording" | "processing" | "ready" | "failed" | "unreadable";
export type AudioState = "lossless" | "compressed" | "deleted";
export type SpeakerLink = "unassigned" | "confirmed" | "auto" | "guess";
export type MicPermission = "granted" | "denied" | "undetermined";

export const STEPS: readonly Step[] = ["transcription", "diarization", "embedding", "merge"];

export interface StepInfo {
  state: StepState;
  error: string | null;
  fraction: number | null;
}

export interface MeetingSummary {
  id: string;
  project: string;
  title: string;
  display_title: string;
  started_at: string;
  duration_sec: number | null;
  status: MeetingStatus;
  audio_state: AudioState;
  speakers_reviewed: boolean;
  utterance_count: number;
  speaker_names: string[];
  steps: Record<Step, StepInfo>;
  error: string | null;
}

export interface Speaker {
  id: string;
  label: string;
  person_id: string | null;
  link: SpeakerLink;
  name: string;
}

export interface Utterance {
  id: string;
  track: string;
  start: number;
  end: number;
  speaker: string | null;
  text: string;
  raw_text: string | null;
  speaker_confidence: number | null;
}

export interface Transcript {
  speakers: Speaker[];
  utterances: Utterance[];
}

export interface MeetingDetail {
  summary: MeetingSummary;
  folder_path: string;
  language: string;
  audio_path: string | null;
  transcript: Transcript | null;
  provisional: boolean;
}

export interface Waveform {
  peaks_per_sec: number;
  duration_sec: number;
  peaks: number[];
}

export interface Person {
  id: string;
  name: string;
}

export interface Project {
  name: string;
  meeting_count: number;
}

export interface RecordingState {
  meeting_id: string;
  started_at: string;
  device_name: string;
  language: string;
}

export interface InputDevice {
  id: string;
  name: string;
  is_default: boolean;
}

export interface CheckItem {
  key: string;
  label: string;
  ok: boolean;
  detail: string;
  installable: boolean;
  size_bytes: number | null;
  source: string | null;
}

export type Capability = "transcription" | "diarization" | "speaker_embedding";

export interface ConnectorStatus {
  capability: Capability;
  name: string | null;
  found: boolean;
  ready: boolean;
  model_id: string | null;
  items: CheckItem[];
  error: string | null;
}

export interface Settings {
  data_root: string;
  language: string;
  input_device: string | null;
  last_project: string;
  record_on_launch: boolean;
  onboarding_done: boolean;
}

export interface CommandError {
  code: string;
  message: string;
}

export type ExportFormat = "md" | "txt";

export interface MeetingQuery {
  project?: string;
  from?: string;
  to?: string;
}

export interface SpeakerChoice {
  speaker_id?: string;
  new_speaker_name?: string;
}

export interface EventMap {
  "recording-state": RecordingState | null;
  "mic-permission-needed": null;
  "recording-level": { rms: number; peak: number };
  "recording-stopped": { meeting_id: string };
  "meeting-changed": { meeting_id: string };
  "meetings-changed": null;
  "processing-progress": {
    meeting_id: string;
    step: Step;
    state: StepState;
    fraction: number | null;
  };
  "connector-install": {
    name: string;
    key: string;
    fraction: number | null;
    message: string;
    done: boolean;
    error: string | null;
  };
}

export type EventName = keyof EventMap;

export function toCommandError(e: unknown): CommandError {
  if (e && typeof e === "object" && "message" in e) {
    const o = e as { code?: unknown; message?: unknown };
    return {
      code: typeof o.code === "string" ? o.code : "unknown",
      message: String(o.message),
    };
  }
  return { code: "unknown", message: typeof e === "string" ? e : "알 수 없는 오류가 발생했습니다." };
}
