import { usePlayer, usePlayerState, usePlayerTime } from "../context";
import type { Speaker, Utterance, Waveform } from "../ipc/types";
import { formatClock } from "../lib/time";
import { S } from "../strings";
import { Icon } from "./Icon";
import { WaveformCanvas } from "./WaveformCanvas";
import styles from "./PlayerBar.module.css";

const RATES = [1, 1.25, 1.5, 2];

interface Props {
  waveform: Waveform | null | undefined;
  duration: number;
  utterances: readonly Utterance[];
  speakers: readonly Speaker[];
  audioDeleted: boolean;
}

export function PlayerBar({ waveform, duration, utterances, speakers, audioDeleted }: Props) {
  const player = usePlayer();
  const state = usePlayerState();
  const time = usePlayerTime();
  const total = state.duration > 0 ? state.duration : duration;
  const forceHours = total >= 3600;
  const canPlay = state.src != null && !state.error;

  return (
    <div className={styles.bar} data-testid="player">
      <button
        className={styles.play}
        onClick={() => player.toggle()}
        disabled={!canPlay}
        aria-label={state.playing ? S.player.pause : S.player.play}
        title={audioDeleted ? S.player.audioDeleted : state.error ? S.player.audioError : undefined}
        data-testid="play-toggle"
        data-playing={state.playing}
      >
        <Icon name={state.playing ? "pause" : "play"} size={18} />
      </button>
      <div className={styles.wave}>
        {waveform && total > 0 ? (
          <WaveformCanvas waveform={waveform} duration={waveform.duration_sec || total} utterances={utterances} speakers={speakers} />
        ) : (
          <div className={styles.noWave}>{S.player.noWaveform}</div>
        )}
      </div>
      <div className={styles.side}>
        <div className={styles.time} data-testid="player-time">
          {formatClock(time, forceHours)} <span>/ {formatClock(total, forceHours)}</span>
        </div>
        <div className={styles.rates} role="group" aria-label={S.player.speed}>
          {RATES.map((r) => (
            <button key={r} className={`${styles.rate} ${state.rate === r ? styles.rateOn : ""}`} onClick={() => player.setRate(r)} aria-pressed={state.rate === r} disabled={audioDeleted}>
              {r}×
            </button>
          ))}
        </div>
      </div>
      {audioDeleted && (
        <p className={styles.deleted} data-testid="audio-deleted-note">
          <Icon name="volumeOff" size={14} /> {S.player.audioDeleted}
        </p>
      )}
    </div>
  );
}
