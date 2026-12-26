import { useState } from "react";
import { api, type Preview, type Step } from "../api";
import type { Shared } from "../App";
import { useI18n, type Key } from "../i18n";
import { Confirm, Empty, ErrorNote, PathDiff, PathText, useErrorText } from "../ui";

export const canApply = (p: Preview) => !!p.id && !p.error && !p.blocked_by.length && p.steps.length > 0;

export function PreviewPage({ previews, setPreviews, makePreview, names, go, toast, reload }: Shared) {
  const { t } = useI18n();
  const errorText = useErrorText();
  const [skip, setSkip] = useState<Set<string>>(new Set());
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [results, setResults] = useState<{ text: string; bad: boolean; detail?: string }[]>([]);
  const log = !!results.length && (
    <ul className="results plain" role="status">{results.map((r, i) => <li key={i} className={r.bad ? "note bad" : "note ok"}>{r.text}{r.detail && <small className="mono">{r.detail}</small>}</li>)}</ul>
  );
  if (!previews?.length) {
    return <><h1>{t("preview.title")}</h1>{log}<Empty title={t("preview.none")} action={<button onClick={() => go("links")}>{t("preview.go")}</button>}>{t("preview.none_text")}</Empty></>;
  }
  const chosen = previews.filter((p) => canApply(p) && !skip.has(p.adapter));

  const apply = async () => {
    setBusy(true);
    try {
      const done = await api.apply(chosen.map((p) => p.id));
      const ok = new Set(done.filter((d) => d.record).map((d) => d.adapter));
      setResults(done.map((d) => {
        const app = names[d.adapter] ?? d.adapter;
        return d.error ? { text: t("preview.failed", { app, e: errorText(d.error) }), bad: true, detail: d.error.message } : { text: t("preview.ok", { app }), bad: false };
      }));
      const rest = previews.filter((p) => !ok.has(p.adapter));
      setPreviews(rest.length ? rest : null);
      await reload();
    } catch (e) {
      toast({ text: String((e as { message?: string }).message ?? e), bad: true });
    }
    setBusy(false);
  };

  return (
    <>
      <h1>{t("preview.title")}</h1>
      <p className="lead">{t("preview.intro")}</p>
      {log}
      {previews.map((p) => (
        <section key={p.adapter} className="panel">
          <div className="between">
            <label className="pick"><input type="checkbox" aria-label={t("preview.include", { app: names[p.adapter] ?? p.adapter })} disabled={!canApply(p)} checked={canApply(p) && !skip.has(p.adapter)}
              onChange={(e) => setSkip((s) => { const n = new Set(s); if (e.target.checked) n.delete(p.adapter); else n.add(p.adapter); return n; })} />
              <h2>{names[p.adapter] ?? p.adapter}</h2></label>
            <span className="muted">{p.values ? t("preview.summary", { v: p.values, f: p.files }) : t("preview.nothing")}</span>
          </div>
          {!!p.blocked_by.length && <div className="note bad between" role="alert"><p>{t("preview.blocked", { p: p.blocked_by.join(", ") })}</p><button onClick={() => makePreview()}>{t("preview.recheck")}</button></div>}
          {p.error && <ErrorNote error={p.error} />}
          {p.fixes.map((f, i) => <PathDiff key={i} from={f.old} to={f.new} />)}
          {!!p.notes.length && <ul className="plain">{p.notes.map((n, i) => <li key={i} className="note">{t(`note.${n.code}` as Key, { a: n.arg })}</li>)}</ul>}
          {!!p.steps.length && <details open={p.steps.length <= 6}><summary>{t("preview.details")}</summary><ol className="steps">{p.steps.map((s, i) => <StepRow key={i} s={s} />)}</ol></details>}
        </section>
      ))}
      <footer className="bar sticky"><span /><div className="row end">
        <button onClick={() => go("links")}>{t("links.back")}</button>
        <button className="primary" disabled={!chosen.length || busy} onClick={() => setAsking(true)}>{t(busy ? "preview.applying" : "preview.apply")}</button>
      </div></footer>
      {asking && <Confirm title={t("preview.confirm", { n: chosen.length })} yes={t("preview.confirm_yes")} onYes={apply} onClose={() => setAsking(false)}>{t("preview.confirm_text")}</Confirm>}
    </>
  );
}

function StepRow({ s }: { s: Step }) {
  const { t } = useI18n();
  return (
    <li>
      <div><b>{t(`preview.${s.kind}`)}</b> <PathText path={s.path} />{s.to && <> <span className="muted">{t("preview.to")}</span> <PathText path={s.to} /></>}</div>
      {s.rows.map((r, i) => (
        <div key={i} className="change">
          <div className="muted small mono">{r.place}{r.times > 1 && ` · ${t("preview.times", { n: r.times })}`}</div>
          <del className="mono">{r.old}</del><ins className="mono">{r.new}</ins>
        </div>
      ))}
      {s.hidden > 0 && <p className="muted">{t("preview.hidden", { n: s.hidden })}</p>}
    </li>
  );
}
