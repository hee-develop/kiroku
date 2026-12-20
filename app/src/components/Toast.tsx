import { createContext, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from "react";
import { toCommandError } from "../ipc/types";
import { S } from "../strings";
import styles from "./Toast.module.css";

interface ToastItem {
  id: number;
  text: string;
  kind: "info" | "error";
}

interface ToastApi {
  info(text: string): void;
  error(e: unknown): void;
}

const ToastContext = createContext<ToastApi | null>(null);

export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<ToastItem[]>([]);
  const counter = useRef(0);

  const push = useCallback((text: string, kind: ToastItem["kind"]) => {
    const id = ++counter.current;
    setItems((prev) => [...prev, { id, text, kind }]);
    setTimeout(() => setItems((prev) => prev.filter((t) => t.id !== id)), kind === "error" ? 6000 : 2800);
  }, []);

  const api = useMemo<ToastApi>(
    () => ({
      info: (text) => push(text, "info"),
      error: (e) => push(toCommandError(e).message || S.errors.generic, "error"),
    }),
    [push],
  );

  return (
    <ToastContext.Provider value={api}>
      {children}
      <div className={styles.stack} role="status" aria-live="polite">
        {items.map((t) => (
          <div key={t.id} className={`${styles.toast} ${t.kind === "error" ? styles.error : ""}`} data-testid="toast">
            {t.text}
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}

export function useToast(): ToastApi {
  const t = useContext(ToastContext);
  if (!t) throw new Error("ToastContext missing");
  return t;
}
