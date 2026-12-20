import { useLayoutEffect, useRef } from "react";
import { splitPoint } from "../lib/split";
import { S } from "../strings";
import { useToast } from "./Toast";
import styles from "./TranscriptList.module.css";

interface Props {
  initial: string;
  onSave: (text: string) => Promise<void>;
  onSplit: (text: string, atChar: number) => Promise<void>;
  onClose: () => void;
}

export function UtteranceEditor({ initial, onSave, onSplit, onClose }: Props) {
  const ref = useRef<HTMLTextAreaElement>(null);
  const done = useRef(false);
  const toast = useToast();

  const fit = () => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  };

  useLayoutEffect(() => {
    const el = ref.current!;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
    fit();
  }, []);

  const commit = async () => {
    const value = ref.current!.value.trim();
    if (value === "") {
      toast.error({ code: "invalid_input", message: S.transcript.emptyInput });
      done.current = false;
      ref.current?.focus();
      return;
    }
    try {
      if (value !== initial) await onSave(value);
      onClose();
    } catch (e) {
      toast.error(e);
      done.current = false;
      ref.current?.focus();
    }
  };

  const split = async () => {
    const el = ref.current!;
    const raw = el.value;
    const lead = raw.length - raw.trimStart().length;
    const trimmed = raw.trim();
    const point = splitPoint(trimmed, Math.max(0, el.selectionStart - lead));
    if (!point.valid) {
      toast.error({ code: "invalid_input", message: S.transcript.splitInvalid });
      done.current = false;
      return;
    }
    try {
      await onSplit(trimmed, point.atChar);
      onClose();
    } catch (e) {
      toast.error(e);
      done.current = false;
    }
  };

  return (
    <div className={styles.editorWrap}>
      <textarea
        ref={ref}
        className={styles.editor}
        defaultValue={initial}
        rows={1}
        aria-label={S.transcript.editLabel}
        data-testid="utterance-editor"
        onInput={fit}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            done.current = true;
            onClose();
          } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            done.current = true;
            void split();
          } else if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            done.current = true;
            void commit();
          }
        }}
        onBlur={() => {
          if (done.current) return;
          done.current = true;
          void commit();
        }}
      />
      <div className={styles.hint}>{S.transcript.editHint}</div>
    </div>
  );
}
