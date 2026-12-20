import { Component, type ErrorInfo, type ReactNode } from "react";
import { S } from "../strings";
import styles from "./ErrorBoundary.module.css";

interface State {
  error: Error | null;
}

// 화면의 코드가 오류로 멈췄을 때 빈 창 대신 안내를 표시한다(계약 7.10).
// Provider 밖에 놓이므로 context 와 질의를 쓰지 않는다.
export class ErrorBoundary extends Component<{ children: ReactNode }, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: unknown): State {
    return { error: error instanceof Error ? error : new Error(String(error)) };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error(error, info.componentStack);
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div className={styles.wrap} role="alert" data-testid="error-boundary">
        <div className={styles.card}>
          <h1 className={styles.title}>{S.crash.title}</h1>
          <p className={styles.body}>{S.crash.body}</p>
          <p className={styles.label}>{S.crash.detail}</p>
          <pre className={styles.detail} data-testid="error-detail">
            {error.message}
          </pre>
          <button className="btn primary" onClick={() => window.location.reload()} data-testid="error-reload">
            {S.crash.reload}
          </button>
        </div>
      </div>
    );
  }
}
