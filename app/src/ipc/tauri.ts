import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { KirokuApi } from "./api";

export function createTauriApi(): KirokuApi {
  const call = <T>(command: string, args?: Record<string, unknown>) => invoke<T>(command, args);

  return {
    getSettings: () => call("get_settings"),
    updateSettings: (patch) => call("update_settings", { patch }),
    listInputDevices: () => call("list_input_devices"),
    getRecordingState: () => call("get_recording_state"),
    getMicPermission: () => call("get_mic_permission"),
    requestMicPermission: () => call("request_mic_permission"),
    openMicSettings: () => call("open_mic_settings"),
    startRecording: () => call("start_recording"),
    setRecordingLanguage: (language) => call("set_recording_language", { language }),
    stopRecording: () => call("stop_recording"),
    listProjects: () => call("list_projects"),
    createProject: (name) => call("create_project", { name }),
    listMeetings: (query) => call("list_meetings", { ...query }),
    getMeeting: (meeting_id) => call("get_meeting", { meeting_id }),
    getWaveform: (meeting_id, track) => call("get_waveform", { meeting_id, track }),
    setMeetingInfo: (meeting_id, info) => call("set_meeting_info", { meeting_id, ...info }),
    retryProcessing: (meeting_id, from_step) => call("retry_processing", { meeting_id, from_step }),
    editUtteranceText: (meeting_id, utterance_id, text) =>
      call("edit_utterance_text", { meeting_id, utterance_id, text }),
    editUtteranceSpeaker: (meeting_id, utterance_id, choice) =>
      call("edit_utterance_speaker", { meeting_id, utterance_id, ...choice }),
    renameSpeaker: (meeting_id, speaker_id, name) => call("rename_speaker", { meeting_id, speaker_id, name }),
    splitUtterance: (meeting_id, utterance_id, at_char) =>
      call("split_utterance", { meeting_id, utterance_id, at_char }),
    setReviewed: (meeting_id, value) => call("set_reviewed", { meeting_id, value }),
    listPeople: () => call("list_people"),
    getTerms: (project) => call("get_terms", { project }),
    setTerms: (terms, project) => call("set_terms", { project, terms }),
    exportText: (meeting_id, format) => call("export_text", { meeting_id, format }),
    copyExport: (meeting_id, format) => call("copy_export", { meeting_id, format }),
    saveExport: (meeting_id, format) => call("save_export", { meeting_id, format }),
    revealMeeting: (meeting_id) => call("reveal_meeting", { meeting_id }),
    deleteAudio: (meeting_id, delete_voice_samples) => call("delete_audio", { meeting_id, delete_voice_samples }),
    deleteMeeting: (meeting_id) => call("delete_meeting", { meeting_id }),
    checkConnectors: () => call("check_connectors"),
    installConnectorItems: (name, keys) => call("install_connector_items", { name, keys }),
    revealConnectorsFolder: () => call("reveal_connectors_folder"),

    on: (event, handler) => listen<never>(event, (e) => handler(e.payload as never)),
    audioUrl: (audioPath) => convertFileSrc(audioPath),
    pickFolder: async (current) => {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const picked = await open({ directory: true, multiple: false, defaultPath: current });
      return typeof picked === "string" ? picked : null;
    },
  };
}
