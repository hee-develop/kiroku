import { useMemo, useState } from "react";
import type { Person, Speaker, SpeakerChoice } from "../ipc/types";
import { speakerColorIndex, speakerColorVar } from "../lib/speakers";
import { S } from "../strings";
import styles from "./SpeakerPicker.module.css";

interface Props {
  speakers: readonly Speaker[];
  people: readonly Person[];
  currentId: string | null;
  onPick: (choice: SpeakerChoice) => void;
}

interface Option {
  key: string;
  label: string;
  group: "speaker" | "person" | "new";
  color?: string;
  choice: SpeakerChoice;
  current?: boolean;
}

const HEADINGS: Record<Option["group"], string> = {
  speaker: S.speakerPicker.inMeeting,
  person: S.speakerPicker.people,
  new: "",
};

export function SpeakerPicker({ speakers, people, currentId, onPick }: Props) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(() => Math.max(0, speakers.findIndex((s) => s.id === currentId)));

  const options = useMemo(() => {
    const q = query.trim().toLowerCase();
    const match = (s: string) => q === "" || s.toLowerCase().includes(q);
    const out: Option[] = [];
    for (const s of speakers) {
      if (match(s.name) || match(s.label)) {
        out.push({
          key: `s:${s.id}`,
          label: s.name,
          group: "speaker",
          color: speakerColorVar(speakerColorIndex(speakers, s.id)),
          choice: { speaker_id: s.id },
          current: s.id === currentId,
        });
      }
    }
    const linked = new Set(speakers.map((s) => s.person_id).filter((x): x is string => x != null));
    for (const p of people) {
      if (!linked.has(p.id) && match(p.name)) {
        out.push({ key: `p:${p.id}`, label: p.name, group: "person", choice: { new_speaker_name: p.name } });
      }
    }
    const typed = query.trim();
    const exact = [...speakers.map((s) => s.name), ...people.map((p) => p.name)].includes(typed);
    if (typed !== "" && !exact) {
      out.push({ key: "new", label: S.speakerPicker.createNew(typed), group: "new", choice: { new_speaker_name: typed } });
    }
    return out;
  }, [query, speakers, people, currentId]);

  const active = Math.min(index, Math.max(0, options.length - 1));

  return (
    <div className={styles.picker} data-testid="speaker-picker">
      <input
        className={`input ${styles.search}`}
        autoFocus
        value={query}
        placeholder={S.speakerPicker.search}
        aria-label={S.speakerPicker.search}
        data-testid="speaker-search"
        onChange={(e) => {
          setQuery(e.target.value);
          setIndex(0);
        }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "ArrowDown") {
            e.preventDefault();
            setIndex(Math.min(options.length - 1, active + 1));
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setIndex(Math.max(0, active - 1));
          } else if (e.key === "Enter") {
            e.preventDefault();
            const o = options[active];
            if (o) onPick(o.choice);
          }
        }}
      />
      <ul className={styles.list} role="listbox">
        {options.length === 0 && <li className={styles.none}>{S.speakerPicker.none}</li>}
        {options.map((o, i) => (
          <li key={o.key} role="presentation">
            {(i === 0 || options[i - 1]!.group !== o.group) && HEADINGS[o.group] && <div className={styles.heading}>{HEADINGS[o.group]}</div>}
            <button
              role="option"
              aria-selected={i === active}
              className={`${styles.option} ${i === active ? styles.active : ""} ${o.group === "new" ? styles.create : ""}`}
              onMouseEnter={() => setIndex(i)}
              onClick={() => onPick(o.choice)}
              data-testid={o.group === "new" ? "speaker-create" : `speaker-option-${o.key}`}
            >
              {o.color && <span className={styles.dot} style={{ background: o.color }} />}
              <span className={styles.label}>{o.label}</span>
              {o.current && <span className={styles.cur}>✓</span>}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
