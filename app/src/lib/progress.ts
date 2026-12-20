import { STEPS, type MeetingSummary, type Step } from "../ipc/types";

export function processingProgress(steps: MeetingSummary["steps"]): number {
  let sum = 0;
  for (const step of STEPS) {
    const s = steps[step];
    if (s.state === "done" || s.state === "skipped") sum += 1;
    else if (s.state === "running") sum += Math.min(1, Math.max(0, s.fraction ?? 0));
  }
  return sum / STEPS.length;
}

export function failedSteps(steps: MeetingSummary["steps"]): Step[] {
  return STEPS.filter((s) => steps[s].state === "failed");
}
