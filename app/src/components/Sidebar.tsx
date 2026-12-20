import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useApi, useEvent } from "../context";
import { useConnectors, useProjects, useRecording, keys } from "../queries";
import { now } from "../lib/clock";
import { formatElapsed } from "../lib/time";
import { S } from "../strings";
import { Icon } from "./Icon";
import { useToast } from "./Toast";
import { useTick } from "./useTick";
import styles from "./Sidebar.module.css";

interface Props {
  project: string | null;
  onProject: (p: string | null) => void;
  onSettings: () => void;
}

export function Sidebar({ project, onProject, onSettings }: Props) {
  const api = useApi();
  const qc = useQueryClient();
  const toast = useToast();
  const projects = useProjects();
  const recording = useRecording();
  const connectors = useConnectors();
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [level, setLevel] = useState(0);

  useEvent("recording-level", (l) => setLevel(l.rms));
  useTick(recording.data ? 500 : null);

  const total = (projects.data ?? []).reduce((n, p) => n + p.meeting_count, 0);
  const needsAttention = (connectors.data ?? []).some((c) => !c.ready);

  const start = async () => {
    setBusy(true);
    try {
      qc.setQueryData(keys.recording, await api.startRecording());
    } catch (e) {
      toast.error(e);
    } finally {
      setBusy(false);
    }
  };
  const stop = async () => {
    setBusy(true);
    try {
      await api.stopRecording();
    } catch (e) {
      toast.error(e);
    } finally {
      setBusy(false);
      setLevel(0);
    }
  };
  const addProject = async () => {
    const n = name.trim();
    if (!n) return;
    try {
      await api.createProject(n);
      await qc.invalidateQueries({ queryKey: keys.projects });
      setName("");
      setAdding(false);
      onProject(n);
    } catch (e) {
      toast.error(e);
    }
  };

  const rec = recording.data;
  return (
    <nav className={styles.sidebar} aria-label={S.sidebar.projects}>
      <div className={styles.recorder}>
        {rec ? (
          <div className={styles.active} data-testid="recording-active">
            <div className={styles.activeTop}>
              <span className={styles.dot} />
              <span className={styles.recLabel}>{S.sidebar.recording}</span>
              <span className={styles.elapsed} data-testid="elapsed">
                {formatElapsed(now() - Date.parse(rec.started_at))}
              </span>
            </div>
            <div className={styles.meter} role="meter" aria-label={S.sidebar.level} aria-valuemin={0} aria-valuemax={1} aria-valuenow={level}>
              <div className={styles.meterFill} style={{ width: `${Math.min(100, level * 260)}%` }} />
            </div>
            <button className={`btn ${styles.stopBtn}`} onClick={stop} disabled={busy} data-testid="stop-recording">
              <Icon name="stop" size={14} /> {S.sidebar.stopRecording}
            </button>
          </div>
        ) : (
          <button className={`btn ${styles.recordBtn}`} onClick={start} disabled={busy} data-testid="start-recording">
            <Icon name="record" size={14} /> {S.sidebar.startRecording}
          </button>
        )}
      </div>

      <div className={styles.sectionHead}>
        <span>{S.sidebar.projects}</span>
        <button className="btn ghost" style={{ width: 24, height: 24, padding: 0 }} aria-label={S.sidebar.newProject} onClick={() => setAdding((v) => !v)}>
          <Icon name="plus" size={14} />
        </button>
      </div>
      <ul className={styles.projects}>
        <li>
          <button className={`${styles.project} ${project === null ? styles.selected : ""}`} onClick={() => onProject(null)} data-testid="project-all">
            <span className={styles.pname}>{S.all}</span>
            <span className={styles.count}>{total}</span>
          </button>
        </li>
        {(projects.data ?? []).map((p) => (
          <li key={p.name}>
            <button
              className={`${styles.project} ${project === p.name ? styles.selected : ""}`}
              onClick={() => onProject(p.name)}
              data-testid={`project-${p.name}`}
            >
              <span className={styles.pname}>{p.name}</span>
              <span className={styles.count}>{p.meeting_count}</span>
            </button>
          </li>
        ))}
      </ul>
      {adding && (
        <form
          className={styles.addForm}
          onSubmit={(e) => {
            e.preventDefault();
            void addProject();
          }}
        >
          <input
            className="input"
            autoFocus
            value={name}
            placeholder={S.sidebar.newProjectPlaceholder}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setAdding(false)}
          />
          <button className="btn primary" type="submit" disabled={!name.trim()}>
            {S.sidebar.add}
          </button>
        </form>
      )}

      <div className={styles.spacer} />
      <button className={styles.settings} onClick={onSettings} data-testid="open-settings">
        <Icon name="settings" />
        <span>{S.sidebar.settings}</span>
        {needsAttention && <span className={styles.alert} role="img" aria-label={S.sidebar.settingsAlert} title={S.sidebar.settingsAlert} data-testid="settings-alert" />}
      </button>
    </nav>
  );
}
