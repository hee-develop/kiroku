import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { useApi, useEvent } from "./context";
import type { MeetingQuery } from "./ipc/types";

export const keys = {
  settings: ["settings"] as const,
  projects: ["projects"] as const,
  meetings: (q: MeetingQuery) => ["meetings", q.project ?? null, q.from ?? null, q.to ?? null] as const,
  meetingsAll: ["meetings"] as const,
  meeting: (id: string) => ["meeting", id] as const,
  waveform: (id: string) => ["waveform", id] as const,
  people: ["people"] as const,
  recording: ["recording"] as const,
  connectors: ["connectors"] as const,
  mic: ["mic-permission"] as const,
  devices: ["devices"] as const,
  terms: (project: string | null) => ["terms", project] as const,
};

export function useSettings() {
  const api = useApi();
  return useQuery({ queryKey: keys.settings, queryFn: () => api.getSettings() });
}

export function useProjects() {
  const api = useApi();
  return useQuery({ queryKey: keys.projects, queryFn: () => api.listProjects() });
}

export function useMeetings(q: MeetingQuery) {
  const api = useApi();
  return useQuery({ queryKey: keys.meetings(q), queryFn: () => api.listMeetings(q) });
}

export function useMeeting(id: string | null) {
  const api = useApi();
  return useQuery({
    queryKey: keys.meeting(id ?? ""),
    queryFn: () => api.getMeeting(id!),
    enabled: id != null,
    retry: false,
  });
}

export function useWaveform(id: string | null, enabled: boolean) {
  const api = useApi();
  return useQuery({
    queryKey: keys.waveform(id ?? ""),
    queryFn: () => api.getWaveform(id!, "mic"),
    enabled: id != null && enabled,
    staleTime: 60_000,
  });
}

export function usePeople() {
  const api = useApi();
  return useQuery({ queryKey: keys.people, queryFn: () => api.listPeople() });
}

export function useRecording() {
  const api = useApi();
  const qc = useQueryClient();
  useEvent("recording-state", (s) => qc.setQueryData(keys.recording, s));
  return useQuery({ queryKey: keys.recording, queryFn: () => api.getRecordingState() });
}

export function useMicPermission(options: { watch?: boolean } = {}) {
  const api = useApi();
  const qc = useQueryClient();
  const watch = options.watch === true;
  useEffect(() => {
    if (!watch) return;
    // 사용자가 시스템 설정에서 권한을 바꾸고 돌아오면 다시 읽는다.
    const refresh = () => {
      if (document.visibilityState === "visible") void qc.invalidateQueries({ queryKey: keys.mic });
    };
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [watch, qc]);
  return useQuery({ queryKey: keys.mic, queryFn: () => api.getMicPermission(), staleTime: 0 });
}

export function useConnectors() {
  const api = useApi();
  return useQuery({ queryKey: keys.connectors, queryFn: () => api.checkConnectors(), staleTime: 30_000 });
}

export function useDevices() {
  const api = useApi();
  return useQuery({ queryKey: keys.devices, queryFn: () => api.listInputDevices() });
}

export function useBackendEvents(): void {
  const qc = useQueryClient();
  const pending = useRef(new Set<string>());
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const schedule = (key: string) => {
    pending.current.add(key);
    if (timer.current) return;
    timer.current = setTimeout(() => {
      timer.current = null;
      const batch = [...pending.current];
      pending.current.clear();
      for (const k of batch) {
        if (k === "all-meetings") {
          void qc.invalidateQueries({ queryKey: keys.meetingsAll });
          void qc.invalidateQueries({ queryKey: keys.projects });
        } else {
          void qc.invalidateQueries({ queryKey: keys.meeting(k) });
        }
      }
    }, 120);
  };

  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
  }, []);

  useEvent("meeting-changed", (p) => {
    schedule(p.meeting_id);
    schedule("all-meetings");
  });
  useEvent("meetings-changed", () => {
    schedule("all-meetings");
    void qc.invalidateQueries({ queryKey: ["meeting"] });
  });
  useEvent("processing-progress", (p) => {
    schedule(p.meeting_id);
    schedule("all-meetings");
  });
  useEvent("connector-install", (p) => {
    if (p.done) void qc.invalidateQueries({ queryKey: keys.connectors });
  });
}
