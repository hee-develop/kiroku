import { STEPS, type MeetingSummary, type Step } from "../ipc/types";
import { S } from "../strings";
import { Icon } from "./Icon";
import styles from "./StatusPanels.module.css";

export function StepList({ steps }: { steps: MeetingSummary["steps"] }) {
  return (
    <ul className={styles.steps} data-testid="step-list">
      {STEPS.map((s: Step) => {
        const st = steps[s];
        const pct = st.fraction != null ? Math.round(st.fraction * 100) : null;
        return (
          <li key={s} className={styles.step} data-state={st.state} data-step={s}>
            <span className={`${styles.mark} ${styles[st.state]}`} aria-hidden="true">
              {st.state === "done" && <Icon name="check" size={12} />}
              {st.state === "failed" && <Icon name="close" size={12} />}
            </span>
            <span className={styles.name}>{S.steps[s]}</span>
            <span className={styles.state}>
              {S.stepStates[st.state]}
              {st.state === "running" && pct != null ? ` ${pct}%` : ""}
            </span>
            {st.state === "running" && (
              <div className={styles.bar}>
                <div style={{ width: `${pct ?? 5}%` }} />
              </div>
            )}
            {st.state === "failed" && st.error && <p className={styles.error}>{st.error}</p>}
          </li>
        );
      })}
    </ul>
  );
}

interface PanelProps {
  title: string;
  body?: string;
  tone?: "neutral" | "danger";
  children?: React.ReactNode;
  testId?: string;
}

export function StatePanel({ title, body, tone = "neutral", children, testId }: PanelProps) {
  return (
    <div className={styles.panelWrap}>
      <div className={`${styles.panel} ${tone === "danger" ? styles.danger : ""}`} data-testid={testId}>
        <h3>{title}</h3>
        {body && <p>{body}</p>}
        {children}
      </div>
    </div>
  );
}

export function Banner({ tone, children, testId }: { tone: "info" | "warn" | "danger"; children: React.ReactNode; testId?: string }) {
  return (
    <div className={`${styles.banner} ${tone === "danger" ? styles.bannerDanger : tone === "warn" ? styles.bannerWarn : ""}`} data-testid={testId}>
      {children}
    </div>
  );
}
