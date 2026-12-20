import { createContext, useContext, useEffect, useSyncExternalStore, type ReactNode } from "react";
import type { KirokuApi } from "./ipc/api";
import { Player } from "./player";
import { findActiveIndex } from "./lib/active";
import type { Utterance } from "./ipc/types";

const ApiContext = createContext<KirokuApi | null>(null);
const PlayerContext = createContext<Player | null>(null);

export function AppProviders({ api, player, children }: { api: KirokuApi; player: Player; children: ReactNode }) {
  return (
    <ApiContext.Provider value={api}>
      <PlayerContext.Provider value={player}>{children}</PlayerContext.Provider>
    </ApiContext.Provider>
  );
}

export function useApi(): KirokuApi {
  const api = useContext(ApiContext);
  if (!api) throw new Error("ApiContext missing");
  return api;
}

export function usePlayer(): Player {
  const p = useContext(PlayerContext);
  if (!p) throw new Error("PlayerContext missing");
  return p;
}

export function usePlayerState() {
  const player = usePlayer();
  return useSyncExternalStore(player.subscribeState, player.getState);
}

export function usePlayerTime(): number {
  const player = usePlayer();
  return useSyncExternalStore(player.subscribeTime, () => player.time);
}

export function useActiveIndex(utterances: readonly Utterance[] | null): number {
  const player = usePlayer();
  const state = usePlayerState();
  return useSyncExternalStore(
    player.subscribeTime,
    () => {
      if (!utterances || !state.src) return -1;
      if (player.time === 0 && !state.playing) return -1;
      return findActiveIndex(utterances, player.time);
    },
  );
}

export function useEvent<E extends keyof import("./ipc/types").EventMap>(
  event: E,
  handler: (payload: import("./ipc/types").EventMap[E]) => void,
): void {
  const api = useApi();
  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    void api.on(event, handler).then((u) => {
      if (cancelled) u();
      else off = u;
    });
    return () => {
      cancelled = true;
      off?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [api, event]);
}
