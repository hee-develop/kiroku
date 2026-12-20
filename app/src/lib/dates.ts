import type { MeetingSummary } from "../ipc/types";
import { WEEKDAYS, localDateKey } from "./time";

export interface DateGroup {
  key: string;
  label: string;
  items: MeetingSummary[];
}

export function dateGroupLabel(key: string, nowMs: number): string {
  const today = new Date(nowMs);
  if (key === localDateKey(today)) return "오늘";
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  if (key === localDateKey(yesterday)) return "어제";
  const [y, m, d] = key.split("-").map(Number) as [number, number, number];
  const weekday = WEEKDAYS[new Date(y, m - 1, d).getDay()];
  return y === today.getFullYear() ? `${m}월 ${d}일 ${weekday}요일` : `${y}년 ${m}월 ${d}일 ${weekday}요일`;
}

export function groupByDate(meetings: MeetingSummary[], nowMs: number): DateGroup[] {
  const sorted = [...meetings].sort((a, b) => Date.parse(b.started_at) - Date.parse(a.started_at));
  const groups: DateGroup[] = [];
  for (const m of sorted) {
    const key = localDateKey(m.started_at);
    const last = groups[groups.length - 1];
    if (last && last.key === key) last.items.push(m);
    else groups.push({ key, label: dateGroupLabel(key, nowMs), items: [m] });
  }
  return groups;
}
