import { Fragment, useCallback, useEffect, useId, useRef, type ReactNode } from "react";
import type { Failure, Level } from "./api";
import { useI18n, type Key } from "./i18n";
import { align, segments } from "./paths";

function Parts({ parts, cls, last }: { parts: string[]; cls: string; last: boolean }) {
  return parts.map((s, i) => (
    <Fragment key={i}>
      <span className={cls}>{s}{last && i === parts.length - 1 ? "" : "\\"}</span><wbr />
    </Fragment>
  ));
}

export function PathText({ path }: { path: string }) {
  return <span className="path"><Parts parts={segments(path)} cls="" last /></span>;
}

/** Old and new path, with only the differing folders emphasised. */
export function PathDiff({ from, to }: { from: string; to: string }) {
  const { t } = useI18n();
  const a = align(from, to);
  const line = (kind: "old" | "new", mid: string[]) => (
    <div className={`diff-line ${kind}`}>
      <span className="diff-mark" aria-hidden="true" />
      <span className="sr">{t(kind === "old" ? "links.old" : "links.new")}: </span>
      <span className="path">
        <Parts parts={a.head} cls="dim" last={!mid.length && !a.tail.length} />
        <Parts parts={mid} cls="changed" last={!a.tail.length} />
        <Parts parts={a.tail} cls="dim" last />
      </span>
    </div>
  );
  return <div className="diff">{line("old", a.old)}{line("new", a.new)}</div>;
}

export function LevelTag({ level }: { level: Level | "none" }) {
  const { t } = useI18n();
  const n = { none: 0, weak: 1, possible: 2, strong: 3, verified: 4 }[level];
  return (
    <span className={`level l-${level}`} title={level === "none" ? undefined : t(`level.${level}_hint` as Key)}>
      <span className="ticks" aria-hidden="true">{[1, 2, 3, 4].map((i) => <i key={i} className={i <= n ? "on" : ""} />)}</span>
      {t(`level.${level}` as Key)}
    </span>
  );
}

export function useErrorText() {
  const { t } = useI18n();
  // Stable, because effects depend on it.
  return useCallback((f: Failure) => t((`error.${f.code}` in ERROR_KEYS ? `error.${f.code}` : "error.unknown") as Key), [t]);
}
const ERROR_KEYS = Object.fromEntries(
  ["in_use", "changed", "parse", "unsupported", "db", "io", "refused", "unknown"].map((k) => [`error.${k}`, 1]),
);

export function ErrorNote({ error }: { error: Failure }) {
  const { t } = useI18n();
  const text = useErrorText();
  return (
    <div className="note bad" role="alert">
      <p>{text(error)}</p>
      <details><summary>{t("error.details")}</summary><p className="mono">{error.message}</p></details>
    </div>
  );
}

export function Empty({ title, children, action }: { title: string; children: ReactNode; action?: ReactNode }) {
  return <div className="empty"><h2>{title}</h2><p>{children}</p>{action}</div>;
}

export function Confirm(p: { title: string; children: ReactNode; yes: string; danger?: boolean; onYes: () => void; onClose: () => void }) {
  const { t } = useI18n();
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => { ref.current?.showModal?.(); }, []);
  return (
    <dialog ref={ref} aria-labelledby={id} onCancel={p.onClose} onClose={p.onClose}>
      <h2 id={id}>{p.title}</h2>
      <div className="dialog-text">{p.children}</div>
      <div className="row end">
        <button autoFocus onClick={p.onClose}>{t("cancel")}</button>
        <button className={p.danger ? "danger" : "primary"} onClick={() => { p.onYes(); p.onClose(); }}>{p.yes}</button>
      </div>
    </dialog>
  );
}

export function Toggle({ label, hint, checked, onChange, disabled }: {
  label: string; hint?: string; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean;
}) {
  const id = useId();
  return (
    <label className="toggle">
      <input type="checkbox" checked={checked} disabled={disabled} aria-describedby={hint ? id : undefined} onChange={(e) => onChange(e.target.checked)} />
      <span><span>{label}</span>{hint && <small id={id}>{hint}</small>}</span>
    </label>
  );
}
