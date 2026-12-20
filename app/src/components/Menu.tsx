import { useRef, useState } from "react";
import { Popover } from "./Popover";
import { Icon } from "./Icon";
import { S } from "../strings";
import styles from "./Menu.module.css";

export interface MenuItem {
  key: string;
  label: string;
  onSelect: () => void;
  disabled?: boolean;
  danger?: boolean;
  separatorBefore?: boolean;
}

export function MenuButton({ items }: { items: MenuItem[] }) {
  const ref = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        ref={ref}
        className="btn ghost"
        aria-label={S.header.menu}
        aria-haspopup="menu"
        aria-expanded={open}
        data-testid="meeting-menu"
        onClick={() => setOpen((v) => !v)}
        style={{ width: 30, padding: 0 }}
      >
        <Icon name="more" />
      </button>
      {open && (
        <Popover anchor={ref.current} onClose={() => setOpen(false)} width={200} align="end" label={S.header.menu}>
          <div role="menu" className={styles.menu}>
            {items.map((it) => (
              <div key={it.key}>
                {it.separatorBefore && <div className={styles.sep} />}
                <button
                  role="menuitem"
                  className={`${styles.item} ${it.danger ? styles.danger : ""}`}
                  disabled={it.disabled}
                  data-testid={`menu-${it.key}`}
                  onClick={() => {
                    setOpen(false);
                    it.onSelect();
                  }}
                >
                  {it.label}
                </button>
              </div>
            ))}
          </div>
        </Popover>
      )}
    </>
  );
}
