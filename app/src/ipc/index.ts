import type { KirokuApi } from "./api";
import { createMockApi } from "./mock";
import { createTauriApi } from "./tauri";
import { setClockOffset } from "../lib/clock";

function pick<T extends string>(value: string | null, allowed: readonly T[]): T | undefined {
  return allowed.find((a) => a === value);
}

export function createApi(): KirokuApi {
  if (import.meta.env.VITE_MOCK !== "1") return createTauriApi();
  const params = new URLSearchParams(window.location.search);
  const pinned = params.get("now");
  if (pinned) setClockOffset(Date.parse(pinned) - Date.now());
  const api = createMockApi({
    scenario: params.get("scenario") === "empty" ? "empty" : "default",
    latencyMs: params.has("latency") ? Number(params.get("latency")) : 60,
    stepMs: params.has("stepMs") ? Number(params.get("stepMs")) : undefined,
    // 시험용 인자: mic=granted|denied|undetermined, mic_request=granted|denied,
    // onboarding=0(첫 실행), record_on_launch=1, connectors=missing, crash=1
    micPermission: pick(params.get("mic"), ["granted", "denied", "undetermined"]),
    micRequestResult: pick(params.get("mic_request"), ["granted", "denied", "undetermined"]),
    onboardingDone: params.get("onboarding") !== "0",
    recordOnLaunch: params.get("record_on_launch") === "1",
    connectors: params.get("connectors") === "missing" ? "missing" : "default",
    crash: params.get("crash") === "1",
  });
  (window as unknown as { __kirokuMock: unknown }).__kirokuMock = api;
  return api;
}
