import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { MeetingList } from "./components/MeetingList";
import { MeetingView } from "./components/MeetingView";
import { SettingsPanel } from "./components/SettingsPanel";
import { Sidebar } from "./components/Sidebar";
import { StopRecordingDialog } from "./components/StopRecordingDialog";
import { useToast } from "./components/Toast";
import { useApi, useEvent, usePlayer } from "./context";
import { keys, useBackendEvents, useMeetings, useRecording } from "./queries";
import { S } from "./strings";
import styles from "./App.module.css";

function isTextInput(el: EventTarget | null): boolean {
  if (!(el instanceof HTMLElement)) return false;
  return el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName);
}

export function App() {
  const api = useApi();
  const qc = useQueryClient();
  const toast = useToast();
  const player = usePlayer();
  const [project, setProject] = useState<string | null>(null);
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [stopFor, setStopFor] = useState<string | null>(null);

  useBackendEvents();
  const recording = useRecording();
  const query = { project: project ?? undefined, from: from || undefined, to: to || undefined };
  const meetings = useMeetings(query);

  useEvent("recording-stopped", (p) => {
    setProject(null);
    setFrom("");
    setTo("");
    setSelectedId(p.meeting_id);
    setStopFor(p.meeting_id);
  });

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.code !== "Space" || e.metaKey || e.ctrlKey || e.altKey) return;
      if (isTextInput(e.target) || document.querySelector("[data-modal]")) return;
      if (e.target instanceof HTMLElement && e.target.closest("[role=menu], [role=listbox], [role=dialog]")) return;
      if (!player.getState().src) return;
      e.preventDefault();
      if (e.type === "keydown" && !e.repeat) player.toggle();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keyup", onKey);
    };
  }, [player]);

  const startRecording = async () => {
    try {
      qc.setQueryData(keys.recording, await api.startRecording());
    } catch (e) {
      toast.error(e);
    }
  };

  const selectedExists = selectedId != null && (meetings.data ?? []).some((m) => m.id === selectedId);
  const filtered = project !== null || from !== "" || to !== "";

  return (
    <div className={styles.app}>
      <Sidebar project={project} onProject={setProject} onSettings={() => setSettingsOpen(true)} />
      <MeetingList
        meetings={meetings.data}
        loading={meetings.isLoading}
        error={meetings.isError}
        selectedId={selectedId}
        onSelect={setSelectedId}
        from={from}
        to={to}
        onRange={(f, t) => {
          setFrom(f);
          setTo(t);
        }}
        filtered={filtered}
        onStartRecording={startRecording}
        recordingActive={recording.data != null}
      />
      <main className={styles.main}>
        {selectedId && (selectedExists || !meetings.data) ? (
          <MeetingView key={selectedId} meetingId={selectedId} onDeleted={() => setSelectedId(null)} />
        ) : (
          <div className={styles.placeholder}>{S.list.noSelection}</div>
        )}
      </main>
      {settingsOpen && <SettingsPanel onClose={() => setSettingsOpen(false)} />}
      {stopFor && <StopRecordingDialog meetingId={stopFor} onClose={() => setStopFor(null)} />}
    </div>
  );
}
