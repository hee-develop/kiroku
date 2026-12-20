import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useApi, useActiveIndex, usePlayer, usePlayerState } from "../context";
import { keys, usePeople } from "../queries";
import type { MeetingDetail, Speaker, SpeakerChoice, Transcript, Utterance } from "../ipc/types";
import { speakerRunStarts } from "../lib/runs";
import { speakerColorIndex, speakerColorVar } from "../lib/speakers";
import { formatClock } from "../lib/time";
import { S } from "../strings";
import { Icon } from "./Icon";
import { Popover } from "./Popover";
import { SpeakerPicker } from "./SpeakerPicker";
import { useToast } from "./Toast";
import { UtteranceEditor } from "./UtteranceEditor";
import styles from "./TranscriptList.module.css";

interface Props {
  meetingId: string;
  transcript: Transcript;
  canEdit: boolean;
  duration: number;
}

export function TranscriptList({ meetingId, transcript, canEdit, duration }: Props) {
  const api = useApi();
  const qc = useQueryClient();
  const toast = useToast();
  const player = usePlayer();
  const playerState = usePlayerState();
  const people = usePeople();
  const scrollRef = useRef<HTMLDivElement>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [picker, setPicker] = useState<{ utteranceId: string; anchor: HTMLElement } | null>(null);
  const [follow, setFollow] = useState(true);

  const { utterances, speakers } = transcript;
  const starts = useMemo(() => speakerRunStarts(utterances), [utterances]);
  const speakerById = useMemo(() => new Map(speakers.map((s) => [s.id, s])), [speakers]);
  const activeIdx = useActiveIndex(utterances);
  const forceHours = duration >= 3600;

  const virtualizer = useVirtualizer({
    count: utterances.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 76,
    overscan: 8,
    getItemKey: (i) => utterances[i]!.id,
  });

  useEffect(() => {
    if (!follow || activeIdx < 0) return;
    const el = scrollRef.current;
    const item = virtualizer.measurementsCache[activeIdx];
    if (!el || !item) {
      virtualizer.scrollToIndex(activeIdx, { align: "center" });
      return;
    }
    const top = item.start - el.scrollTop;
    if (top < el.clientHeight * 0.15 || top + item.size > el.clientHeight * 0.75) {
      virtualizer.scrollToIndex(activeIdx, { align: "center" });
    }
  }, [activeIdx, follow, virtualizer]);

  const stopFollow = useCallback(() => setFollow(false), []);

  const put = useCallback(
    (t: Transcript) => {
      qc.setQueryData<MeetingDetail>(keys.meeting(meetingId), (d) => (d ? { ...d, transcript: t } : d));
      void qc.invalidateQueries({ queryKey: keys.meetingsAll });
      void qc.invalidateQueries({ queryKey: keys.people });
      void qc.invalidateQueries({ queryKey: keys.meeting(meetingId) });
    },
    [qc, meetingId],
  );

  const saveText = useCallback(
    async (uid: string, text: string) => put(await api.editUtteranceText(meetingId, uid, text)),
    [api, meetingId, put],
  );
  const splitAt = useCallback(
    async (u: Utterance, text: string, atChar: number) => {
      if (text !== u.text) put(await api.editUtteranceText(meetingId, u.id, text));
      put(await api.splitUtterance(meetingId, u.id, atChar));
    },
    [api, meetingId, put],
  );
  const pickSpeaker = async (choice: SpeakerChoice) => {
    const target = picker;
    setPicker(null);
    if (!target) return;
    try {
      put(await api.editUtteranceSpeaker(meetingId, target.utteranceId, choice));
    } catch (e) {
      toast.error(e);
    }
  };

  const playFrom = useCallback(
    (u: Utterance) => {
      setFollow(true);
      player.seek(u.start, true);
    },
    [player],
  );
  const openPicker = useCallback((uid: string, anchor: HTMLElement) => setPicker({ utteranceId: uid, anchor }), []);
  const jump = () => {
    setFollow(true);
    if (activeIdx >= 0) virtualizer.scrollToIndex(activeIdx, { align: "center" });
  };

  const pickerUtterance = picker ? utterances.find((u) => u.id === picker.utteranceId) : null;
  const showJump = !follow && activeIdx >= 0;

  if (utterances.length === 0) return <p className={styles.empty}>{S.transcript.empty}</p>;

  return (
    <div className={styles.wrap}>
      <div
        ref={scrollRef}
        className={styles.scroll}
        data-testid="transcript-scroll"
        onWheel={stopFollow}
        onTouchMove={stopFollow}
        onPointerDown={(e) => e.target === e.currentTarget && stopFollow()}
        onKeyDown={(e) => ["PageUp", "PageDown", "Home", "End", "ArrowUp", "ArrowDown"].includes(e.key) && !(e.target instanceof HTMLTextAreaElement) && stopFollow()}
      >
        <div className={styles.inner} style={{ height: virtualizer.getTotalSize() }}>
          {virtualizer.getVirtualItems().map((v) => {
            const u = utterances[v.index]!;
            return (
              <div
                key={v.key}
                data-index={v.index}
                ref={virtualizer.measureElement}
                className={styles.item}
                style={{ transform: `translateY(${v.start}px)` }}
              >
                <Row
                  u={u}
                  speaker={u.speaker ? speakerById.get(u.speaker) : undefined}
                  colorIndex={speakerColorIndex(speakers, u.speaker)}
                  first={starts[v.index]!}
                  active={v.index === activeIdx}
                  editing={editingId === u.id}
                  canEdit={canEdit}
                  playable={playerState.src != null}
                  forceHours={forceHours}
                  onPlay={playFrom}
                  onEdit={setEditingId}
                  onSaveText={saveText}
                  onSplit={splitAt}
                  onPicker={openPicker}
                />
              </div>
            );
          })}
        </div>
      </div>
      {showJump && (
        <button className={styles.jump} onClick={jump} data-testid="jump-to-current">
          <Icon name="arrowDown" size={14} /> {S.transcript.jumpToCurrent}
        </button>
      )}
      {picker && pickerUtterance && (
        <Popover anchor={picker.anchor} onClose={() => setPicker(null)} width={264} label={S.transcript.changeSpeaker}>
          <SpeakerPicker speakers={speakers} people={people.data ?? []} currentId={pickerUtterance.speaker} onPick={pickSpeaker} />
        </Popover>
      )}
    </div>
  );
}

interface RowProps {
  u: Utterance;
  speaker: Speaker | undefined;
  colorIndex: number;
  first: boolean;
  active: boolean;
  editing: boolean;
  canEdit: boolean;
  playable: boolean;
  forceHours: boolean;
  onPlay: (u: Utterance) => void;
  onEdit: (id: string | null) => void;
  onSaveText: (id: string, text: string) => Promise<void>;
  onSplit: (u: Utterance, text: string, atChar: number) => Promise<void>;
  onPicker: (id: string, anchor: HTMLElement) => void;
}

const Row = memo(function Row(p: RowProps) {
  const { u, speaker } = p;
  const edited = u.raw_text != null && u.raw_text !== u.text;
  const low = u.speaker_confidence != null && u.speaker_confidence < 0.5;
  const color = speakerColorVar(p.colorIndex);

  return (
    <div
      className={`${styles.row} ${p.first ? styles.first : ""} ${p.active ? styles.active : ""}`}
      data-utterance-id={u.id}
      data-active={p.active}
      style={{ ["--c" as string]: color }}
    >
      <button className={styles.time} onClick={() => p.onPlay(u)} disabled={!p.playable} title={p.playable ? S.transcript.playFrom : undefined} data-testid="utterance-time">
        {formatClock(u.start, p.forceHours)}
      </button>
      <div className={styles.content}>
        {p.first && speaker && (
          <button
            className={`${styles.chip} ${low ? styles.low : ""}`}
            disabled={!p.canEdit}
            onClick={(e) => p.onPicker(u.id, e.currentTarget)}
            title={low ? S.transcript.lowConfidence : S.transcript.changeSpeaker}
            data-testid="utterance-speaker"
            data-low={low}
          >
            {speaker.name}
          </button>
        )}
        {!p.first && speaker && low && (
          <button className={`${styles.chip} ${styles.low} ${styles.inline}`} disabled={!p.canEdit} onClick={(e) => p.onPicker(u.id, e.currentTarget)} title={S.transcript.lowConfidence} data-testid="utterance-speaker" data-low="true">
            {speaker.name}
          </button>
        )}
        {p.editing ? (
          <UtteranceEditor
            initial={u.text}
            onSave={(t) => p.onSaveText(u.id, t)}
            onSplit={(t, at) => p.onSplit(u, t, at)}
            onClose={() => p.onEdit(null)}
          />
        ) : (
          <p
            className={`${styles.text} ${p.canEdit ? styles.editable : ""}`}
            onClick={() => p.canEdit && p.onEdit(u.id)}
            title={p.canEdit ? S.transcript.clickToEdit : undefined}
            data-testid="utterance-text"
          >
            {u.text}
            {edited && (
              <span className={styles.edited} title={S.transcript.editedTitle(u.raw_text!)} data-testid="edited-mark">
                {S.transcript.edited}
              </span>
            )}
          </p>
        )}
      </div>
    </div>
  );
});
