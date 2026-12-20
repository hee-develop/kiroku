import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useApi, useEvent } from "../context";
import { FEATURES } from "../features";
import { keys, useConnectors, useDevices, useProjects, useSettings } from "../queries";
import type { CheckItem, ConnectorStatus, Settings } from "../ipc/types";
import { formatBytes } from "../lib/time";
import { S, connectorDataDir } from "../strings";
import { ConfirmDialog } from "./ConfirmDialog";
import { Dialog } from "./Dialog";
import { Icon } from "./Icon";
import { useToast } from "./Toast";
import styles from "./SettingsPanel.module.css";

export function SettingsPanel({ onClose }: { onClose: () => void }) {
  return (
    <Dialog title={S.settings.title} onClose={onClose} width={720} testId="settings">
      <div className={styles.body}>
        <GeneralSection />
        {FEATURES.terms && <TermsSection />}
        <ConnectorsSection />
      </div>
      <div className={styles.close}>
        <button className="btn" onClick={onClose}>
          {S.settings.close}
        </button>
      </div>
    </Dialog>
  );
}

function GeneralSection() {
  const api = useApi();
  const qc = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const devices = useDevices();
  const s = settings.data;

  const patch = async (p: Partial<Settings>) => {
    try {
      qc.setQueryData(keys.settings, await api.updateSettings(p));
      if (p.data_root) void qc.invalidateQueries();
    } catch (e) {
      toast.error(e);
    }
  };
  const pick = async () => {
    try {
      const folder = await api.pickFolder(s?.data_root ?? "");
      if (folder) await patch({ data_root: folder });
    } catch (e) {
      toast.error(e);
    }
  };
  if (!s) return null;

  return (
    <section className={styles.section}>
      <h3>{S.settings.storage}</h3>
      <div className={styles.row}>
        <code className={styles.path} data-testid="data-root">
          {s.data_root}
        </code>
        <button className="btn" onClick={pick} data-testid="pick-folder">
          <Icon name="folder" size={14} /> {S.settings.pickFolder}
        </button>
      </div>
      <p className={styles.hint}>{S.settings.storageHint}</p>
      <div className={styles.grid}>
        <label>
          <span>{S.settings.inputDevice}</span>
          <select className="input" value={s.input_device ?? ""} onChange={(e) => void patch({ input_device: e.target.value || null })} data-testid="device-select">
            <option value="">{S.settings.systemDefault}</option>
            {(devices.data ?? []).map((d) => (
              <option key={d.id} value={d.id}>
                {d.name}
                {d.is_default ? ` ${S.settings.defaultSuffix}` : ""}
              </option>
            ))}
          </select>
        </label>
      </div>
      <label className={styles.check}>
        <input type="checkbox" checked={s.record_on_launch} onChange={(e) => void patch({ record_on_launch: e.target.checked })} data-testid="record-on-launch" />
        <span>
          <b>{S.settings.recordOnLaunch}</b>
          <span className={styles.hint}>{S.settings.recordOnLaunchHint}</span>
        </span>
      </label>
    </section>
  );
}

function TermsSection() {
  const api = useApi();
  const toast = useToast();
  const projects = useProjects();
  const [scope, setScope] = useState<string>("");
  const [text, setText] = useState("");
  const [saved, setSaved] = useState(false);
  const [dirty, setDirty] = useState(false);

  const terms = useQuery({ queryKey: keys.terms(scope || null), queryFn: () => api.getTerms(scope || undefined) });
  useEffect(() => {
    if (terms.data && !dirty) {
      setText(terms.data.join("\n"));
      setDirty(false);
      setSaved(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [terms.data]);

  const save = async () => {
    try {
      const result = await api.setTerms(text.split("\n"), scope || undefined);
      setText(result.join("\n"));
      setDirty(false);
      setSaved(true);
      void terms.refetch();
    } catch (e) {
      toast.error(e);
    }
  };

  return (
    <section className={styles.section}>
      <h3>{S.settings.terms}</h3>
      <p className={styles.hint}>{S.settings.termsHint}</p>
      <div className={styles.row}>
        <label className={styles.inline}>
          <span>{S.settings.termsScope}</span>
          <select className="input" value={scope} onChange={(e) => {
              setDirty(false);
              setText("");
              setScope(e.target.value);
            }}
            data-testid="terms-scope">
            <option value="">{S.settings.termsGlobal}</option>
            {(projects.data ?? []).map((p) => (
              <option key={p.name} value={p.name}>
                {p.name}
              </option>
            ))}
          </select>
        </label>
      </div>
      <textarea
        className="input"
        rows={4}
        style={{ width: "100%", fontFamily: "var(--font)" }}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setDirty(true);
          setSaved(false);
        }}
        aria-label={S.settings.terms}
        disabled={terms.isLoading}
        data-testid="terms-text"
      />
      <div className={styles.row}>
        <button className="btn primary" onClick={save} disabled={!dirty} data-testid="terms-save">
          {S.settings.termsSave}
        </button>
        {saved && <span className={styles.ok}>{S.settings.termsSaved}</span>}
      </div>
    </section>
  );
}

interface InstallProgress {
  fraction: number | null;
  message: string;
  done: boolean;
  error: string | null;
}

function ConnectorsSection() {
  const api = useApi();
  const toast = useToast();
  const connectors = useConnectors();
  const [progress, setProgress] = useState<Record<string, InstallProgress>>({});
  const [pending, setPending] = useState<{ connector: ConnectorStatus; items: CheckItem[] } | null>(null);

  useEvent("connector-install", (p) =>
    setProgress((prev) => ({ ...prev, [`${p.name}:${p.key}`]: { fraction: p.fraction, message: p.message, done: p.done, error: p.error } })),
  );

  const revealFolder = async () => {
    try {
      await api.revealConnectorsFolder();
    } catch (e) {
      toast.error(e);
    }
  };

  const install = async () => {
    if (!pending) return;
    const { connector, items } = pending;
    setPending(null);
    try {
      await api.installConnectorItems(connector.name!, items.map((i) => i.key));
    } catch (e) {
      toast.error(e);
    }
    void connectors.refetch();
  };

  return (
    <section className={styles.section}>
      <h3>{S.settings.connectors}</h3>
      <p className={styles.hint}>{S.settings.connectorsHint}</p>
      {connectors.isLoading && <p className={styles.hint}>{S.settings.checking}</p>}
      {connectors.isError && <p className={styles.err}>{S.settings.checkFailed}</p>}
      <div className={styles.cards}>
        {(connectors.data ?? []).map((c) => {
          const missing = c.items.filter((i) => i.installable && !i.ok);
          return (
            <article key={c.capability} className={styles.card} data-testid={`connector-${c.capability}`} data-ready={c.ready}>
              <header>
                <strong>{S.settings.capabilities[c.capability]}</strong>
                <span className={styles.name}>{c.name ?? S.settings.connectorNone}</span>
                <span className={`${styles.badge} ${c.ready ? styles.badgeOk : styles.badgeBad}`}>{c.ready ? S.settings.ready : S.settings.notReady}</span>
              </header>
              {!c.found && (
                <div className={styles.missing} data-testid={`connector-missing-${c.capability}`}>
                  <p>{S.settings.connectorNeeded(c.name)}</p>
                  <div>
                    <button className="btn" onClick={() => void revealFolder()} data-testid={`reveal-connectors-${c.capability}`}>
                      <Icon name="folder" size={14} /> {S.settings.revealConnectors}
                    </button>
                  </div>
                </div>
              )}
              {c.model_id && (
                <p className={styles.hint}>
                  {S.settings.model}: {c.model_id}
                </p>
              )}
              <ul className={styles.items}>
                {c.items.map((i) => {
                  const pr = progress[`${c.name}:${i.key}`];
                  const installing = pr != null && !pr.done && !pr.error;
                  return (
                    <li key={i.key} data-testid={`item-${i.key}`} data-ok={i.ok}>
                      <span className={`${styles.mark} ${i.ok ? styles.markOk : styles.markBad}`}>
                        <Icon name={i.ok ? "check" : "close"} size={12} />
                      </span>
                      <div className={styles.itemText}>
                        <div>
                          <b>{i.label}</b> <span className={styles.detail}>{i.detail}</span>
                        </div>
                        {i.installable && !i.ok && (
                          <div className={styles.meta}>
                            {i.size_bytes != null && (
                              <span>
                                {S.settings.size} {formatBytes(i.size_bytes)}
                              </span>
                            )}
                            {i.source && (
                              <span className={styles.src}>
                                {S.settings.source} {i.source}
                              </span>
                            )}
                          </div>
                        )}
                        {installing && (
                          <div className={styles.bar} role="progressbar" aria-valuenow={Math.round((pr.fraction ?? 0) * 100)}>
                            <div style={{ width: `${Math.round((pr.fraction ?? 0) * 100)}%` }} />
                          </div>
                        )}
                        {pr?.error && <div className={styles.err}>{pr.error}</div>}
                      </div>
                      {i.installable && !i.ok && (
                        <button className="btn" disabled={installing} onClick={() => setPending({ connector: c, items: [i] })} data-testid={`install-${i.key}`}>
                          {installing ? `${S.settings.installing} ${Math.round((pr.fraction ?? 0) * 100)}%` : S.settings.install}
                        </button>
                      )}
                    </li>
                  );
                })}
              </ul>
              {missing.length > 1 && (
                <div className={styles.row}>
                  <button className="btn primary" onClick={() => setPending({ connector: c, items: missing })} data-testid="install-all">
                    {S.settings.installAll}
                  </button>
                </div>
              )}
              {c.error && !c.ready && c.found && <p className={styles.err}>{c.error}</p>}
            </article>
          );
        })}
      </div>

      {pending && (
        <ConfirmDialog title={S.settings.installConfirmTitle} confirmLabel={S.settings.installConfirmAction} onConfirm={install} onCancel={() => setPending(null)} testId="install-confirm">
          <p style={{ margin: "0 0 10px" }}>{S.settings.installConfirmBody}</p>
          <ul className={styles.confirmList}>
            {pending.items.map((i) => (
              <li key={i.key}>
                <b>{i.label}</b>
                <div>
                  {S.settings.source}: <span className={styles.src}>{i.source}</span>
                </div>
                <div>
                  {S.settings.size}: {i.size_bytes != null ? formatBytes(i.size_bytes) : "-"}
                </div>
              </li>
            ))}
          </ul>
          <p style={{ margin: "10px 0 0" }}>
            {S.settings.destination}: <code>{connectorDataDir(pending.connector.name!)}</code>
          </p>
          {pending.items.length > 1 && (
            <p style={{ margin: "4px 0 0" }}>
              {S.settings.total}: {formatBytes(pending.items.reduce((n, i) => n + (i.size_bytes ?? 0), 0))}
            </p>
          )}
        </ConfirmDialog>
      )}
    </section>
  );
}
