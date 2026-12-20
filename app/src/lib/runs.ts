import type { Utterance } from "../ipc/types";

export function speakerRunStarts(utterances: readonly Utterance[]): boolean[] {
  return utterances.map((u, i) => {
    if (u.speaker == null) return false;
    const prev = utterances[i - 1];
    return !prev || prev.speaker !== u.speaker;
  });
}
