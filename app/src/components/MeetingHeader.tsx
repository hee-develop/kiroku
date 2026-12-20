import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useApi } from "../context";
import { keys, useProjects } from "../queries";
import type { MeetingDetail, ExportFormat } from "../ipc/types";
import { formatDuration, formatFullDate, formatTimeOfDay } from "../lib/time";
import { S } from "../strings";
import { ConfirmDialog } from "./ConfirmDialog";
import { MenuButton, type MenuItem } from "./Menu";
import { useToast } from "./Toast";
import styles from "./MeetingHeader.module.css";

interface Props {
  detail: MeetingDetail;
  onDeleted: () => void;
}

export function MeetingHeader({ detail, onDeleted }: Props) {
  const api = useApi();
  const qc = useQueryClient();
  const toast = useToast();
  const projects = useProjects();
  const m = detail.summary;
  const [editing, setEditing] = useState(false);
  const [confirm, setConfirm] = useState<"audio" | "meeting" | null>(null);
  const [busy, setBusy] = useState(false);

  const refresh = () => {
    void qc.invalidateQueries({ queryKey: keys.meetingsAll });
    void qc.invalidateQueries({ queryKey: keys.projects });
    void qc.invalidateQueries({ queryKey: keys.meeting(m.id) });
  };

  const run = async (fn: () => Promise<unknown>, ok?: string) => {
    try {
      await fn();
      if (ok) toast.info(ok);
    } catch (e) {
      toast.error(e);
    }
  };

  const saveTitle = async (title: string) => {
    setEditing(false);
    if (title.trim() === m.title) return;
    await run(async () => {
      await api.setMeetingInfo(m.id, { title });
      refresh();
    });
  };
  const changeProject = (project: string) =>
    run(async () => {
      await api.setMeetingInfo(m.id, { project });
      refresh();
      void qc.invalidateQueries({ queryKey: keys.settings });
    });
  const copy = (format: ExportFormat) => run(() => api.copyExport(m.id, format), S.header.copied);
  const save = (format: ExportFormat) =>
    run(async () => {
      const path = await api.saveExport(m.id, format);
      if (path) toast.info(S.header.saved(path));
    });

  const hasTranscript = detail.transcript != null;
  const canRetry = m.status === "ready" || m.status === "failed";
  const items: MenuItem[] = [
    { key: "copy-md", label: S.header.copyMd, onSelect: () => void copy("md"), disabled: !hasTranscript },
    { key: "copy-txt", label: S.header.copyTxt, onSelect: () => void copy("txt"), disabled: !hasTranscript },
    { key: "save", label: S.header.save, onSelect: () => void save("md"), disabled: !hasTranscript },
    { key: "reveal", label: S.header.reveal, onSelect: () => void run(() => api.revealMeeting(m.id)), separatorBefore: true },
    {
      key: "retry",
      label: S.header.retry,
      onSelect: () => void run(async () => {
        await api.retryProcessing(m.id);
        refresh();
      }, S.header.retryStarted),
      disabled: !canRetry,
    },
    { key: "delete-audio", label: S.header.deleteAudio, onSelect: () => setConfirm("audio"), disabled: m.audio_state === "deleted" || m.status === "unreadable" || m.status === "recording", separatorBefore: true },
    { key: "delete-meeting", label: S.header.deleteMeeting, onSelect: () => setConfirm("meeting"), danger: true, disabled: m.status === "recording" },
  ];

  const doConfirm = async () => {
    setBusy(true);
    try {
      if (confirm === "audio") {
        await api.deleteAudio(m.id, false);
        refresh();
      } else {
        await api.deleteMeeting(m.id);
        onDeleted();
        refresh();
      }
      setConfirm(null);
    } catch (e) {
      toast.error(e);
    } finally {
      setBusy(false);
    }
  };

  const projectNames = (projects.data ?? []).map((p) => p.name);
  if (!projectNames.includes(m.project)) projectNames.push(m.project);

  return (
    <header className={styles.header}>
      <div className={styles.top}>
        {editing ? (
          <input
            className={`input ${styles.titleInput}`}
            autoFocus
            defaultValue={m.title}
            placeholder={S.header.titlePlaceholder}
            aria-label={S.header.editTitle}
            data-testid="title-input"
            onFocus={(e) => e.currentTarget.select()}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing) return;
              if (e.key === "Enter") void saveTitle(e.currentTarget.value);
              if (e.key === "Escape") setEditing(false);
            }}
            onBlur={(e) => void saveTitle(e.currentTarget.value)}
          />
        ) : (
          <h1 className={styles.title}>
            <button
              className={`${styles.titleBtn} ${m.title === "" ? styles.untitled : ""}`}
              onClick={() => m.status !== "unreadable" && setEditing(true)}
              title={S.header.editTitle}
              data-testid="meeting-title"
            >
              {m.display_title}
            </button>
          </h1>
        )}
        <MenuButton items={items} />
      </div>
      <div className={styles.meta}>
        <select
          className={styles.project}
          value={m.project}
          disabled={m.status === "unreadable"}
          onChange={(e) => void changeProject(e.target.value)}
          aria-label={S.header.project}
          data-testid="project-select"
        >
          {projectNames.map((n) => (
            <option key={n} value={n}>
              {n}
            </option>
          ))}
        </select>
        <span>{formatFullDate(m.started_at)}</span>
        <span>{formatTimeOfDay(m.started_at)}</span>
        {m.duration_sec != null && <span>{formatDuration(m.duration_sec)}</span>}
        <span className={`${styles.status} ${styles[m.status]}`} data-testid="meeting-status">
          {S.status[m.status]}
        </span>
      </div>

      {confirm === "audio" && (
        <ConfirmDialog title={S.confirm.deleteAudioTitle} confirmLabel={S.confirm.deleteAudioAction} danger busy={busy} onConfirm={doConfirm} onCancel={() => setConfirm(null)} testId="confirm-delete-audio">
          <p style={{ margin: "0 0 8px" }}>{S.confirm.deleteAudioBody}</p>
          <ul style={{ margin: "0 0 10px", paddingLeft: 20 }}>
            {S.confirm.deleteAudioLosses.map((l) => (
              <li key={l}>{l}</li>
            ))}
          </ul>
          {!m.speakers_reviewed && (
            <p className={styles.warn} data-testid="unreviewed-warning">
              {S.confirm.deleteAudioUnreviewed}
            </p>
          )}
        </ConfirmDialog>
      )}
      {confirm === "meeting" && (
        <ConfirmDialog title={S.confirm.deleteMeetingTitle} confirmLabel={S.confirm.deleteMeetingAction} danger busy={busy} onConfirm={doConfirm} onCancel={() => setConfirm(null)} testId="confirm-delete-meeting">
          <p style={{ margin: 0 }}>{S.confirm.deleteMeetingBody}</p>
        </ConfirmDialog>
      )}
    </header>
  );
}
