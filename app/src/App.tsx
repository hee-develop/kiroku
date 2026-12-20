import { useCallback, useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { MeetingList } from "./components/MeetingList";
import { MeetingView } from "./components/MeetingView";
import { OnboardingDialog } from "./components/OnboardingDialog";
import { SettingsPanel } from "./components/SettingsPanel";
import { Sidebar } from "./components/Sidebar";
import { StopRecordingDialog } from "./components/StopRecordingDialog";
import { useToast } from "./components/Toast";
import { useApi, useEvent, usePlayer } from "./context";
import { toCommandError } from "./ipc/types";
import { keys, useBackendEvents, useMeetings, useMicPermission, useRecording, useSettings } from "./queries";
import { S } from "./strings";
import styles from "./App.module.css";

// 앱을 실행한 뒤 처음 한 번만 곧바로 녹음을 시작하기 위한 표시(계약 7.9).
// sessionStorage 는 화면을 다시 불러와도 남고 앱을 새로 실행하면 사라진다.
const LAUNCH_KEY = "kiroku:record-on-launch-checked";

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
  const [guideOpen, setGuideOpen] = useState(false);

  useBackendEvents();
  const recording = useRecording();
  const settings = useSettings();
  const mic = useMicPermission({ watch: true });
  const query = { project: project ?? undefined, from: from || undefined, to: to || undefined };
  const meetings = useMeetings(query);

  useEvent("recording-stopped", (p) => {
    setProject(null);
    setFrom("");
    setTo("");
    setSelectedId(p.meeting_id);
    setStopFor(p.meeting_id);
  });

  useEvent("mic-permission-needed", () => {
    void qc.invalidateQueries({ queryKey: keys.mic });
    setGuideOpen(true);
  });

  // 처음 실행했을 때(onboarding_done 이 false)와 마이크 권한을 아직 묻지 않았을 때 시작 안내를 띄운다.
  const guideChecked = useRef(false);
  useEffect(() => {
    if (guideChecked.current || !settings.data || !mic.data) return;
    guideChecked.current = true;
    if (!settings.data.onboarding_done || mic.data === "undetermined") setGuideOpen(true);
  }, [settings.data, mic.data]);

  const startRecording = useCallback(async () => {
    try {
      qc.setQueryData(keys.recording, await api.startRecording());
    } catch (e) {
      if (toCommandError(e).code === "mic_permission") {
        void qc.invalidateQueries({ queryKey: keys.mic });
        setGuideOpen(true);
      } else {
        toast.error(e);
      }
    }
  }, [api, qc, toast]);

  // 실행 후 곧바로 녹음 시작(계약 7.9). 같은 실행 안에서 한 번만 따져 본다.
  useEffect(() => {
    if (sessionStorage.getItem(LAUNCH_KEY)) return;
    sessionStorage.setItem(LAUNCH_KEY, "1");
    void (async () => {
      try {
        const [s, permission, rec] = await Promise.all([api.getSettings(), api.getMicPermission(), api.getRecordingState()]);
        if (s.record_on_launch && s.onboarding_done && permission === "granted" && rec == null) {
          qc.setQueryData(keys.recording, await api.startRecording());
        }
      } catch (e) {
        toast.error(e);
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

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

  const selectedExists = selectedId != null && (meetings.data ?? []).some((m) => m.id === selectedId);
  const filtered = project !== null || from !== "" || to !== "";

  return (
    <div className={styles.app}>
      <Sidebar
        project={project}
        onProject={setProject}
        onSettings={() => setSettingsOpen(true)}
        onStart={startRecording}
        onMicNotice={() => setGuideOpen(true)}
      />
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
      {guideOpen && (
        <OnboardingDialog
          onClose={() => setGuideOpen(false)}
          onOpenSettings={() => setSettingsOpen(true)}
        />
      )}
      {stopFor && <StopRecordingDialog meetingId={stopFor} onClose={() => setStopFor(null)} />}
    </div>
  );
}
