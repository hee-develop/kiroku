import { useEffect, useState } from "react";

export function useTick(intervalMs: number | null): number {
  const [n, setN] = useState(0);
  useEffect(() => {
    if (intervalMs == null) return;
    const id = setInterval(() => setN((v) => v + 1), intervalMs);
    return () => clearInterval(id);
  }, [intervalMs]);
  return n;
}
