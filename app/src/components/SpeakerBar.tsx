import { useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useApi } from "../context";
import { keys, usePeople } from "../queries";
import type { MeetingDetail, MeetingSummary, Speaker, Transcript } from "../ipc/types";
import { speakerColorIndex, speakerColorVar } from "../lib/speakers";
import { S } from "../strings";
import { Icon } from "./Icon";
import { useToast } from "./Toast";
import styles from "./SpeakerBar.module.css";

interface Props {
  meetingId: string;
  transcript: Transcript;
  summary: MeetingSummary;
  canEdit: boolean;
}

export function SpeakerBar({ meetingId, transcript, summary, canEdit }: Props) {
  const api = useApi();
  const qc = useQueryClient();
  const toast = useToast();
  const [editing, setEditing] = useState<string | null>(null);

  const used = useMemo(() => new Set(transcript.utterances.map((u) => u.speaker)), [transcript]);
  const speakers = transcript.speakers.filter((s) => used.has(s.id));

  const refresh = () => {
    void qc.invalidateQueries({ queryKey: keys.meetingsAll });
    void qc.invalidateQueries({ queryKey: keys.meeting(meetingId) });
    void qc.invalidateQueries({ queryKey: keys.people });
  };

  const rename = async (speakerId: string, name: string) => {
    try {
      const t = await api.renameSpeaker(meetingId, speakerId, name);
      qc.setQueryData<MeetingDetail>(keys.meeting(meetingId), (d) => (d ? { ...d, transcript: t } : d));
      setEditing(null);
      refresh();
    } catch (e) {
      toast.error(e);
    }
  };

  const setReviewed = async (value: boolean) => {
    try {
      await api.setReviewed(meetingId, value);
      refresh();
    } catch (e) {
      toast.error(e);
    }
  };

  return (
    <div className={styles.bar} data-testid="speaker-bar">
      <div className={styles.chips}>
        {speakers.map((s) =>
          editing === s.id ? (
            <NameEditor key={s.id} speaker={s} color={speakerColorVar(speakerColorIndex(transcript.speakers, s.id))} onSave={(n) => rename(s.id, n)} onCancel={() => setEditing(null)} />
          ) : (
            <button
              key={s.id}
              className={`${styles.chip} ${s.link === "unassigned" ? styles.unlinked : ""}`}
              style={{ ["--c" as string]: speakerColorVar(speakerColorIndex(transcript.speakers, s.id)) }}
              disabled={!canEdit}
              onClick={() => setEditing(s.id)}
              title={s.link === "unassigned" ? S.speakers.unlinked : S.speakers.rename}
              data-testid="speaker-chip"
              data-speaker-id={s.id}
            >
              <span className={styles.dot} />
              {s.name}
            </button>
          ),
        )}
      </div>
      {canEdit && (
        <div className={styles.review}>
          {summary.speakers_reviewed ? (
            <>
              <span className={styles.reviewed} data-testid="reviewed-note">
                <Icon name="check" size={14} /> {S.speakers.reviewed}
              </span>
              <button className="btn ghost" onClick={() => setReviewed(false)} data-testid="undo-review">
                {S.speakers.undoReview}
              </button>
            </>
          ) : (
            <button className="btn" onClick={() => setReviewed(true)} data-testid="mark-reviewed">
              {S.speakers.markReviewed}
            </button>
          )}
        </div>
      )}
    </div>
  );
}

function NameEditor({ speaker, color, onSave, onCancel }: { speaker: Speaker; color: string; onSave: (name: string) => void; onCancel: () => void }) {
  const people = usePeople();
  const [value, setValue] = useState(speaker.link === "unassigned" ? "" : speaker.name);
  const [touched, setTouched] = useState(false);
  const suggestions = (people.data ?? []).filter((p) => p.name !== value.trim() && (!touched || p.name.includes(value.trim()))).slice(0, 6);
  const doneRef = useState({ done: false })[0];
  const finish = (name: string) => {
    if (doneRef.done) return;
    doneRef.done = true;
    onSave(name);
  };

  return (
    <div className={styles.editor} style={{ ["--c" as string]: color }}>
      <input
        className={`input ${styles.nameInput}`}
        autoFocus
        value={value}
        placeholder={S.speakers.renamePlaceholder}
        aria-label={S.speakers.rename}
        data-testid="speaker-name-input"
        onChange={(e) => {
          setValue(e.target.value);
          setTouched(true);
        }}
        onFocus={(e) => e.currentTarget.select()}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Enter") {
            e.preventDefault();
            finish(value);
          } else if (e.key === "Escape") {
            e.preventDefault();
            doneRef.done = true;
            onCancel();
          }
        }}
        onBlur={() => setTimeout(() => !doneRef.done && (doneRef.done = true, onCancel()), 120)}
      />
      {suggestions.length > 0 && (
        <ul className={styles.suggest} role="listbox">
          {suggestions.map((p) => (
            <li key={p.id}>
              <button role="option" aria-selected={false} onMouseDown={(e) => e.preventDefault()} onClick={() => finish(p.name)} data-testid="name-suggestion">
                {p.name}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
