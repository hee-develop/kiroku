import { useMemo } from "react";
import type { MeetingSummary } from "../ipc/types";
import { groupByDate } from "../lib/dates";
import { now } from "../lib/clock";
import { processingProgress } from "../lib/progress";
import { formatDuration, formatTimeOfDay } from "../lib/time";
import { S } from "../strings";
import { Icon } from "./Icon";
import styles from "./MeetingList.module.css";

interface Props {
  meetings: MeetingSummary[] | undefined;
  loading: boolean;
  error: boolean;
  selectedId: string | null;
  onSelect: (id: string) => void;
  from: string;
  to: string;
  onRange: (from: string, to: string) => void;
  filtered: boolean;
  onStartRecording: () => void;
  recordingActive: boolean;
}

export function MeetingList(p: Props) {
  const groups = useMemo(() => groupByDate(p.meetings ?? [], now()), [p.meetings]);
  const hasRange = p.from !== "" || p.to !== "";

  return (
    <section className={styles.list} aria-label="회의 목록">
      <div className={styles.range}>
        <label className={styles.rangeField}>
          <span>{S.list.from}</span>
          <input type="date" className="input" value={p.from} max={p.to || undefined} onChange={(e) => p.onRange(e.target.value, p.to)} data-testid="range-from" />
        </label>
        <label className={styles.rangeField}>
          <span>{S.list.to}</span>
          <input type="date" className="input" value={p.to} min={p.from || undefined} onChange={(e) => p.onRange(p.from, e.target.value)} data-testid="range-to" />
        </label>
        {hasRange && (
          <button className="btn ghost" style={{ width: 28, padding: 0 }} aria-label={S.list.clearRange} title={S.list.clearRange} onClick={() => p.onRange("", "")} data-testid="range-clear">
            <Icon name="close" size={14} />
          </button>
        )}
      </div>

      <div className={styles.scroll}>
        {p.error && <p className={styles.note}>{S.list.loadFailed}</p>}
        {!p.error && p.meetings && p.meetings.length === 0 && !p.loading && (
          <div className={styles.empty} data-testid="list-empty">
            <p className={styles.emptyTitle}>{p.filtered ? S.list.emptyFiltered : S.list.emptyTitle}</p>
            {!p.filtered && <p className={styles.emptyBody}>{S.list.emptyBody}</p>}
            {!p.filtered && !p.recordingActive && (
              <button className="btn primary" onClick={p.onStartRecording}>
                <Icon name="record" size={13} /> {S.list.emptyAction}
              </button>
            )}
          </div>
        )}
        {groups.map((g) => (
          <div key={g.key} className={styles.group}>
            <h3 className={styles.groupLabel}>{g.label}</h3>
            <ul>
              {g.items.map((m) => (
                <li key={m.id}>
                  <Row meeting={m} selected={m.id === p.selectedId} onSelect={() => p.onSelect(m.id)} />
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </section>
  );
}

function Row({ meeting: m, selected, onSelect }: { meeting: MeetingSummary; selected: boolean; onSelect: () => void }) {
  return (
    <button className={`${styles.row} ${selected ? styles.selected : ""}`} onClick={onSelect} data-meeting-id={m.id} aria-current={selected}>
      <div className={styles.line1}>
        <span className={`${styles.title} ${m.title === "" ? styles.untitled : ""}`}>{m.display_title}</span>
        <StatusBadge m={m} />
      </div>
      <div className={styles.line2}>
        <span>{formatTimeOfDay(m.started_at)}</span>
        {m.duration_sec != null && <span>{formatDuration(m.duration_sec)}</span>}
        {m.audio_state === "deleted" && (
          <span className={styles.muted} title={S.list.audioDeleted}>
            <Icon name="volumeOff" size={13} /> {S.list.audioDeleted}
          </span>
        )}
        {m.audio_state === "compressed" && <span className={styles.muted}>{S.list.audioCompressed}</span>}
      </div>
      {m.speaker_names.length > 0 && <div className={styles.speakers}>{m.speaker_names.join(", ")}</div>}
      {m.status === "processing" && (
        <div className={styles.bar} aria-hidden="true">
          <div style={{ width: `${Math.round(processingProgress(m.steps) * 100)}%` }} />
        </div>
      )}
    </button>
  );
}

function StatusBadge({ m }: { m: MeetingSummary }) {
  switch (m.status) {
    case "recording":
      return <span className={`${styles.badge} ${styles.rec}`}>{S.list.recordingBadge}</span>;
    case "processing":
      return <span className={`${styles.badge} ${styles.proc}`}>{S.list.processingBadge(Math.round(processingProgress(m.steps) * 100))}</span>;
    case "failed":
      return <span className={`${styles.badge} ${styles.bad}`}>{S.list.failedBadge}</span>;
    case "unreadable":
      return <span className={`${styles.badge} ${styles.bad}`}>{S.list.unreadableBadge}</span>;
    default:
      if (m.steps.diarization.state === "failed") {
        return <span className={`${styles.badge} ${styles.warn}`} data-testid="no-diarization-badge">{S.list.noDiarizationBadge}</span>;
      }
      return m.speakers_reviewed ? (
        <span className={styles.reviewed} title={S.speakers.reviewed}>
          <Icon name="check" size={14} />
        </span>
      ) : null;
  }
}
