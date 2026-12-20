import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useApi } from "../context";
import type { ConnectorStatus } from "../ipc/types";
import { keys, useConnectors, useMicPermission, useSettings } from "../queries";
import { S } from "../strings";
import { Dialog } from "./Dialog";
import { useToast } from "./Toast";
import styles from "./OnboardingDialog.module.css";

type ConnectorState = keyof typeof S.onboarding.connectorState;

function connectorState(c: ConnectorStatus): ConnectorState {
  if (c.ready) return "ready";
  if (!c.found) return "missing";
  if (c.items.some((i) => i.installable && !i.ok)) return "installable";
  return "notReady";
}

interface Props {
  onClose: () => void;
  onOpenSettings: () => void;
}

// 시작 안내(계약 7.8). 처음 실행했을 때와 녹음에 필요한 것이 빠졌을 때 띄운다.
export function OnboardingDialog({ onClose, onOpenSettings }: Props) {
  const api = useApi();
  const qc = useQueryClient();
  const toast = useToast();
  const mic = useMicPermission();
  const connectors = useConnectors();
  const settings = useSettings();
  const [busy, setBusy] = useState(false);

  const permission = mic.data;
  const list = connectors.data ?? [];
  const allReady = list.length > 0 && list.every((c) => c.ready);

  const request = async () => {
    setBusy(true);
    try {
      qc.setQueryData(keys.mic, await api.requestMicPermission());
    } catch (e) {
      toast.error(e);
    } finally {
      setBusy(false);
    }
  };
  const openMicSettings = async () => {
    try {
      await api.openMicSettings();
    } catch (e) {
      toast.error(e);
    }
  };
  const finish = async () => {
    // 첫 실행 안내를 마쳤다고 기록한다. 빠진 것이 있어도 닫을 수 있다.
    if (settings.data?.onboarding_done === false) {
      try {
        qc.setQueryData(keys.settings, await api.updateSettings({ onboarding_done: true }));
      } catch (e) {
        toast.error(e);
      }
    }
    onClose();
  };

  return (
    <Dialog
      title={S.onboarding.title}
      onClose={() => void finish()}
      width={520}
      testId="onboarding"
      footer={
        <button className="btn primary" onClick={() => void finish()} data-testid="onboarding-start" data-autofocus>
          {S.onboarding.start}
        </button>
      }
    >
      <div className={styles.stack}>
        <p className={styles.intro}>{S.onboarding.intro}</p>

        <section className={styles.section} data-testid="onboarding-mic">
          <header>
            <h3>{S.onboarding.micTitle}</h3>
            {permission && (
              <span
                className={`${styles.badge} ${permission === "granted" ? styles.badgeOk : styles.badgeBad}`}
                data-testid="onboarding-mic-state"
                data-state={permission}
              >
                {S.onboarding.micState[permission]}
              </span>
            )}
          </header>
          <p>{permission === "granted" ? S.onboarding.micGranted : S.onboarding.micWhy}</p>
          {permission === "undetermined" && (
            <div>
              <button className="btn primary" onClick={() => void request()} disabled={busy} data-testid="onboarding-mic-request">
                {S.onboarding.micRequest}
              </button>
            </div>
          )}
          {permission === "denied" && (
            <>
              <p className={styles.warn}>{S.onboarding.micDeniedHint}</p>
              <div>
                <button className="btn primary" onClick={() => void openMicSettings()} data-testid="onboarding-mic-open-settings">
                  {S.onboarding.micOpenSettings}
                </button>
              </div>
            </>
          )}
        </section>

        <section className={styles.section} data-testid="onboarding-connectors">
          <header>
            <h3>{S.onboarding.connectorsTitle}</h3>
          </header>
          <p>{S.onboarding.connectorsBody}</p>
          <ul className={styles.caps}>
            {list.map((c) => {
              const state = connectorState(c);
              return (
                <li key={c.capability} data-testid={`onboarding-connector-${c.capability}`} data-state={state}>
                  <span>{S.settings.capabilities[c.capability]}</span>
                  <span className={`${styles.badge} ${state === "ready" ? styles.badgeOk : styles.badgeBad}`}>{S.onboarding.connectorState[state]}</span>
                </li>
              );
            })}
          </ul>
          {!allReady && list.length > 0 && (
            <div>
              <button
                className="btn"
                onClick={() => {
                  void finish().then(onOpenSettings);
                }}
                data-testid="onboarding-prepare"
              >
                {S.onboarding.prepare}
              </button>
            </div>
          )}
        </section>
      </div>
    </Dialog>
  );
}
