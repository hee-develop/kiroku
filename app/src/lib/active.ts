import type { Utterance } from "../ipc/types";

const GRACE_SEC = 1.5;

export function findActiveIndex(utterances: readonly Utterance[], t: number): number {
  let lo = 0;
  let hi = utterances.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (utterances[mid]!.start <= t) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  if (found < 0) return -1;
  return t <= utterances[found]!.end + GRACE_SEC ? found : -1;
}
