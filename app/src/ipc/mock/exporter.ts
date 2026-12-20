import type { ExportFormat, MeetingSummary, Transcript } from "../types";
import { formatClock, formatFullDate, formatTimeOfDay } from "../../lib/time";
import { speakerRunStarts } from "../../lib/runs";

export function buildExport(summary: MeetingSummary, t: Transcript, format: ExportFormat): string {
  const nameOf = (id: string | null) => t.speakers.find((s) => s.id === id)?.name ?? "";
  const forceHours = (summary.duration_sec ?? 0) >= 3600;
  const starts = speakerRunStarts(t.utterances);
  const lines: string[] = [];
  if (format === "md") {
    lines.push(`# ${summary.display_title}`, "");
    lines.push(`- 일시: ${formatFullDate(summary.started_at)} ${formatTimeOfDay(summary.started_at)}`);
    lines.push(`- 프로젝트: ${summary.project}`, "");
    t.utterances.forEach((u, i) => {
      if (starts[i]) lines.push("", `**${nameOf(u.speaker)}** (${formatClock(u.start, forceHours)})`, "");
      lines.push(u.text);
    });
  } else {
    lines.push(summary.display_title, `${formatFullDate(summary.started_at)} ${formatTimeOfDay(summary.started_at)}`, "");
    for (const u of t.utterances) {
      const who = u.speaker ? `${nameOf(u.speaker)}: ` : "";
      lines.push(`[${formatClock(u.start, forceHours)}] ${who}${u.text}`);
    }
  }
  return lines.join("\n").replace(/\n{3,}/g, "\n\n").trim() + "\n";
}
