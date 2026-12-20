import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useApi } from "../context";
import { keys, useProjects, useSettings } from "../queries";
import { S } from "../strings";
import { Dialog } from "./Dialog";
import { useToast } from "./Toast";

const NEW = "__new__";

export function StopRecordingDialog({ meetingId, onClose }: { meetingId: string; onClose: () => void }) {
  const api = useApi();
  const qc = useQueryClient();
  const toast = useToast();
  const projects = useProjects();
  const settings = useSettings();
  const names = (projects.data ?? []).map((p) => p.name);
  const [choice, setChoice] = useState<string | null>(null);
  const [newName, setNewName] = useState("");
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);

  const selected = choice ?? (settings.data && names.includes(settings.data.last_project) ? settings.data.last_project : names[0] ?? "");
  const creating = selected === NEW;
  const finalProject = creating ? newName.trim() : selected;

  const save = async () => {
    setBusy(true);
    try {
      if (creating && !names.includes(finalProject)) await api.createProject(finalProject);
      await api.setMeetingInfo(meetingId, { title: title.trim(), project: finalProject });
      void qc.invalidateQueries({ queryKey: keys.meetingsAll });
      void qc.invalidateQueries({ queryKey: keys.projects });
      void qc.invalidateQueries({ queryKey: keys.settings });
      void qc.invalidateQueries({ queryKey: keys.meeting(meetingId) });
      onClose();
    } catch (e) {
      toast.error(e);
      setBusy(false);
    }
  };

  return (
    <Dialog
      title={S.stopDialog.title}
      onClose={onClose}
      testId="stop-dialog"
      footer={
        <>
          <button className="btn" onClick={onClose} data-testid="stop-later">
            {S.stopDialog.later}
          </button>
          <button className="btn primary" onClick={save} disabled={busy || finalProject === ""} data-testid="stop-save">
            {S.stopDialog.save}
          </button>
        </>
      }
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (finalProject !== "") void save();
        }}
        style={{ display: "flex", flexDirection: "column", gap: 12 }}
      >
        <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          <span style={{ fontWeight: 600 }}>{S.stopDialog.project}</span>
          <select className="input" value={selected} onChange={(e) => setChoice(e.target.value)} data-testid="stop-project">
            {names.map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
            <option value={NEW}>{S.stopDialog.newProject}</option>
          </select>
        </label>
        {creating && (
          <input className="input" autoFocus placeholder={S.stopDialog.newProjectName} value={newName} onChange={(e) => setNewName(e.target.value)} data-testid="stop-new-project" />
        )}
        <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          <span style={{ fontWeight: 600 }}>{S.stopDialog.titleLabel}</span>
          <input className="input" data-autofocus placeholder={S.stopDialog.titlePlaceholder} value={title} onChange={(e) => setTitle(e.target.value)} data-testid="stop-title" />
        </label>
        <p style={{ margin: 0, color: "var(--text-3)", fontSize: 12.5 }}>{S.stopDialog.note}</p>
      </form>
    </Dialog>
  );
}
