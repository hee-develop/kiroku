import type { KirokuApi } from "./api";
import { createMockApi } from "./mock";
import { createTauriApi } from "./tauri";
import { setClockOffset } from "../lib/clock";

export function createApi(): KirokuApi {
  if (import.meta.env.VITE_MOCK !== "1") return createTauriApi();
  const params = new URLSearchParams(window.location.search);
  const pinned = params.get("now");
  if (pinned) setClockOffset(Date.parse(pinned) - Date.now());
  const api = createMockApi({
    scenario: params.get("scenario") === "empty" ? "empty" : "default",
    latencyMs: params.has("latency") ? Number(params.get("latency")) : 60,
    stepMs: params.has("stepMs") ? Number(params.get("stepMs")) : undefined,
  });
  (window as unknown as { __kirokuMock: unknown }).__kirokuMock = api;
  return api;
}
