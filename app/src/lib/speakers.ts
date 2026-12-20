import type { Speaker } from "../ipc/types";

export const SPEAKER_COLOR_COUNT = 8;

export function speakerColorIndex(speakers: readonly Speaker[], speakerId: string | null): number {
  if (speakerId == null) return 0;
  const idx = speakers.findIndex((s) => s.id === speakerId);
  return (idx < 0 ? 0 : idx) % SPEAKER_COLOR_COUNT;
}

export function speakerColorVar(index: number): string {
  return `var(--spk-${index})`;
}
