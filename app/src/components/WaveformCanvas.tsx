import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { usePlayer, usePlayerState } from "../context";
import type { Speaker, Utterance, Waveform } from "../ipc/types";
import { speakerColorIndex } from "../lib/speakers";
import styles from "./WaveformCanvas.module.css";

const STRIP_H = 6;
const GAP = 3;

interface Props {
  waveform: Waveform;
  duration: number;
  utterances: readonly Utterance[];
  speakers: readonly Speaker[];
  height?: number;
}

function cssVar(el: Element, name: string): string {
  return getComputedStyle(el).getPropertyValue(name).trim() || "#888";
}

function drawBars(ctx: CanvasRenderingContext2D, w: number, h: number, wf: Waveform, duration: number, color: string) {
  const barW = 2;
  const step = 3;
  const cols = Math.floor(w / step);
  const mid = h / 2;
  ctx.fillStyle = color;
  const perCol = (duration * wf.peaks_per_sec) / cols;
  for (let c = 0; c < cols; c++) {
    const from = Math.floor(c * perCol);
    const to = Math.max(from + 1, Math.floor((c + 1) * perCol));
    let max = 0;
    for (let i = from; i < to && i < wf.peaks.length; i++) if (wf.peaks[i]! > max) max = wf.peaks[i]!;
    const bar = Math.max(2, (max / 255) * (h - 2));
    ctx.fillRect(c * step, mid - bar / 2, barW, bar);
  }
}

export function WaveformCanvas({ waveform, duration, utterances, speakers, height = 56 }: Props) {
  const player = usePlayer();
  const state = usePlayerState();
  const wrapRef = useRef<HTMLDivElement>(null);
  const baseRef = useRef<HTMLCanvasElement>(null);
  const playedRef = useRef<HTMLCanvasElement>(null);
  const clipRef = useRef<HTMLDivElement>(null);
  const headRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [scheme, setScheme] = useState(0);

  useLayoutEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    setWidth(el.clientWidth);
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const on = () => setScheme((n) => n + 1);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);

  const total = height + GAP + STRIP_H;

  useEffect(() => {
    const wrap = wrapRef.current;
    const base = baseRef.current;
    const played = playedRef.current;
    if (!wrap || !base || !played || width === 0 || duration <= 0) return;
    const dpr = window.devicePixelRatio || 1;
    for (const c of [base, played]) {
      c.width = Math.round(width * dpr);
      c.height = Math.round(total * dpr);
      c.style.width = `${width}px`;
      c.style.height = `${total}px`;
    }
    const b = base.getContext("2d")!;
    b.setTransform(dpr, 0, 0, dpr, 0, 0);
    b.clearRect(0, 0, width, total);
    drawBars(b, width, height, waveform, duration, cssVar(wrap, "--wave-base"));
    for (const u of utterances) {
      if (u.speaker == null) continue;
      const x1 = (u.start / duration) * width;
      const x2 = (u.end / duration) * width;
      b.fillStyle = cssVar(wrap, `--spk-${speakerColorIndex(speakers, u.speaker)}`);
      b.fillRect(x1, height + GAP, Math.max(1, x2 - x1), STRIP_H);
    }
    const p = played.getContext("2d")!;
    p.setTransform(dpr, 0, 0, dpr, 0, 0);
    p.clearRect(0, 0, width, total);
    drawBars(p, width, height, waveform, duration, cssVar(wrap, "--wave-played"));
  }, [waveform, duration, utterances, speakers, width, height, total, scheme]);

  useEffect(() => {
    const update = () => {
      const ratio = duration > 0 ? Math.min(1, Math.max(0, player.time / duration)) : 0;
      if (clipRef.current) clipRef.current.style.width = `${ratio * 100}%`;
      if (headRef.current) headRef.current.style.left = `${ratio * 100}%`;
    };
    update();
    return player.subscribeTime(update);
  }, [player, duration, state.src]);

  const playable = state.src != null;
  const onClick = (e: React.MouseEvent) => {
    if (!playable || !wrapRef.current) return;
    const r = wrapRef.current.getBoundingClientRect();
    player.seek(((e.clientX - r.left) / r.width) * duration);
  };

  return (
    <div
      ref={wrapRef}
      className={`${styles.wrap} ${playable ? styles.playable : ""}`}
      style={{ height: total }}
      onClick={onClick}
      data-testid="waveform"
      role={playable ? "slider" : "img"}
      aria-label="파형"
    >
      <canvas ref={baseRef} className={styles.canvas} />
      <div ref={clipRef} className={styles.clip} style={{ height: total }}>
        <canvas ref={playedRef} className={styles.canvas} />
      </div>
      <div ref={headRef} className={styles.head} style={{ height: total }} hidden={!playable} />
    </div>
  );
}
