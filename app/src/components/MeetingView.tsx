import { useEffect } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useApi, usePlayer } from "../context";
import type { Step } from "../ipc/types";
import { keys, useMeeting, useWaveform } from "../queries";
import { failedSteps } from "../lib/progress";
import { S } from "../strings";
import { MeetingHeader } from "./MeetingHeader";
import { PlayerBar } from "./PlayerBar";
import { SpeakerBar } from "./SpeakerBar";
import { Banner, StatePanel, StepList } from "./StatusPanels";
import { TranscriptList } from "./TranscriptList";
import { useToast } from "./Toast";
import styles from "./MeetingView.module.css";

interface Props {
  meetingId: string;
  onDeleted: () => void;
}

export function MeetingView({ meetingId, onDeleted }: Props) {
  const api = useApi();
  const qc = useQueryClient();
  const toast = useToast();
  const player = usePlayer();
  const q = useMeeting(meetingId);
  const detail = q.data;
  const status = detail?.summary.status;
  const waveform = useWaveform(meetingId, !!detail && status !== "unreadable" && status !== "recording");

  const audioPath = detail?.audio_path ?? null;
  const duration = detail?.summary.duration_sec ?? waveform.data?.duration_sec ?? 0;
  useEffect(() => {
    player.load(audioPath ? api.audioUrl(audioPath) : null, duration);
  }, [player, api, audioPath, duration, meetingId]);
  useEffect(() => () => player.load(null, 0), [player]);

  if (q.isError) return <div className={styles.view}><StatePanel title={S.state.loadFailed} body={(q.error as { message?: string }).message} tone="danger" /></div>;
  if (!detail) return <div className={styles.view} />;

  const m = detail.summary;
  const t = detail.transcript;
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: keys.meetingsAll });
    void qc.invalidateQueries({ queryKey: keys.meeting(meetingId) });
  };
  const retry = async (fromStep?: Step) => {
    try {
      await api.retryProcessing(meetingId, fromStep);
      refresh();
    } catch (e) {
      toast.error(e);
    }
  };
  const reveal = () => api.revealMeeting(meetingId).catch((e) => toast.error(e));

  const failed = failedSteps(m.steps);
  const showPlayer = status !== "unreadable" && status !== "recording" && (waveform.data != null || audioPath != null);
  const playerBar = showPlayer && (
    <PlayerBar waveform={waveform.data} duration={duration} utterances={t?.utterances ?? []} speakers={t?.speakers ?? []} audioDeleted={m.audio_state === "deleted"} />
  );

  let body;
  if (m.status === "unreadable") {
    body = (
      <StatePanel title={S.state.unreadableTitle} body={S.state.unreadableBody} tone="danger" testId="state-unreadable">
        {m.error && <p style={{ color: "var(--danger)", fontFamily: "var(--mono)", fontSize: 12.5 }}>{m.error}</p>}
        <button className="btn" onClick={reveal}>
          {S.state.reveal}
        </button>
      </StatePanel>
    );
  } else if (m.status === "recording") {
    body = <StatePanel title={S.state.recordingTitle} body={S.state.recordingBody} testId="state-recording" />;
  } else if (t == null) {
    body =
      m.status === "failed" ? (
        <StatePanel title={S.state.failedTitle} tone="danger" testId="state-failed">
          <StepList steps={m.steps} />
          <button className="btn primary" onClick={() => retry()} data-testid="retry">
            {S.state.retry}
          </button>
        </StatePanel>
      ) : (
        <StatePanel title={S.state.processingTitle} body={S.state.processingBody} testId="state-processing">
          <StepList steps={m.steps} />
        </StatePanel>
      );
  } else {
    const diarFailed = failed.includes("diarization") && m.status !== "processing";
    body = (
      <>
        {detail.provisional && !diarFailed && (
          <Banner tone="info" testId="provisional-banner">
            <span>{S.provisional.banner}</span>
          </Banner>
        )}
        {diarFailed && (
          <Banner tone="warn" testId="diarization-failed-banner">
            <span>
              {S.provisional.failedBanner}
              {m.steps.diarization.error ? ` (${m.steps.diarization.error})` : ""}
            </span>
            <button className="btn" onClick={() => retry("diarization")} data-testid="retry-diarization">
              {S.provisional.retry}
            </button>
          </Banner>
        )}
        {!detail.provisional && <SpeakerBar meetingId={meetingId} transcript={t} summary={m} canEdit />}
        {playerBar}
        <TranscriptList meetingId={meetingId} transcript={t} canEdit={!detail.provisional} duration={duration} />
      </>
    );
  }

  return (
    <div className={styles.view} data-testid="meeting-view" data-meeting-id={meetingId}>
      <MeetingHeader detail={detail} onDeleted={onDeleted} />
      {t == null && playerBar}
      {body}
    </div>
  );
}
