import type {
  ConnectorStatus,
  EventMap,
  EventName,
  ExportFormat,
  InputDevice,
  MeetingDetail,
  MeetingQuery,
  MeetingSummary,
  MicPermission,
  Person,
  Project,
  RecordingState,
  Settings,
  SpeakerChoice,
  Step,
  Transcript,
  Waveform,
} from "./types";

export type Unlisten = () => void;

export interface KirokuApi {
  getSettings(): Promise<Settings>;
  updateSettings(patch: Partial<Settings>): Promise<Settings>;
  listInputDevices(): Promise<InputDevice[]>;
  getRecordingState(): Promise<RecordingState | null>;
  getMicPermission(): Promise<MicPermission>;
  requestMicPermission(): Promise<MicPermission>;
  openMicSettings(): Promise<void>;
  startRecording(): Promise<RecordingState>;
  setRecordingLanguage(language: string): Promise<RecordingState>;
  stopRecording(): Promise<MeetingSummary>;
  listProjects(): Promise<Project[]>;
  createProject(name: string): Promise<Project>;
  listMeetings(query: MeetingQuery): Promise<MeetingSummary[]>;
  getMeeting(meetingId: string): Promise<MeetingDetail>;
  getWaveform(meetingId: string, track: string): Promise<Waveform | null>;
  setMeetingInfo(meetingId: string, info: { title?: string; project?: string }): Promise<MeetingSummary>;
  retryProcessing(meetingId: string, fromStep?: Step): Promise<MeetingSummary>;
  editUtteranceText(meetingId: string, utteranceId: string, text: string): Promise<Transcript>;
  editUtteranceSpeaker(meetingId: string, utteranceId: string, choice: SpeakerChoice): Promise<Transcript>;
  renameSpeaker(meetingId: string, speakerId: string, name: string): Promise<Transcript>;
  splitUtterance(meetingId: string, utteranceId: string, atChar: number): Promise<Transcript>;
  setReviewed(meetingId: string, value: boolean): Promise<MeetingSummary>;
  listPeople(): Promise<Person[]>;
  getTerms(project?: string): Promise<string[]>;
  setTerms(terms: string[], project?: string): Promise<string[]>;
  exportText(meetingId: string, format: ExportFormat): Promise<string>;
  copyExport(meetingId: string, format: ExportFormat): Promise<void>;
  saveExport(meetingId: string, format: ExportFormat): Promise<string | null>;
  revealMeeting(meetingId: string): Promise<void>;
  deleteAudio(meetingId: string, deleteVoiceSamples: boolean): Promise<MeetingSummary>;
  deleteMeeting(meetingId: string): Promise<void>;
  checkConnectors(): Promise<ConnectorStatus[]>;
  installConnectorItems(name: string, keys: string[]): Promise<void>;
  revealConnectorsFolder(): Promise<void>;

  on<E extends EventName>(event: E, handler: (payload: EventMap[E]) => void): Promise<Unlisten>;
  audioUrl(audioPath: string): string;
  pickFolder(current: string): Promise<string | null>;
}
