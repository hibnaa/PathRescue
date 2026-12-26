import { useDeferredValue, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { api, type Candidate, type Issue, type Level } from "../api";
import type { Shared } from "../App";
import { useI18n, type Key } from "../i18n";
import { baseName, parentName, samePath } from "../paths";
import { Empty, LevelTag, PathDiff, PathText, Toggle } from "../ui";

/** Issue id → approved new location. */
export type Approvals = Record<string, string>;

export const ROW = 60;
const LEVELS = ["verified", "strong", "possible", "weak", "none"] as const;

export const best = (i: Issue): Level | "none" => i.matches.candidates[0]?.level ?? "none";
export const isClear = (i: Issue) => i.repairable && best(i) === "verified" && !i.matches.ambiguous;

export function filterIssues(issues: Issue[], f: { q: string; app: string; level: string; kind: string }) {
  const q = f.q.trim().toLocaleUpperCase();
  return issues.filter((i) =>
    (!q || i.path.toLocaleUpperCase().includes(q)) && (!f.app || i.adapter === f.app)
    && (!f.level || best(i) === f.level) && (!f.kind || i.category === f.kind));
}

export function Links({ analysis, approvals, setApprovals, names, makePreview, fail }: Shared) {
  const { t } = useI18n();
  const [f, setF] = useState({ q: "", app: "", level: "", kind: "" });
  const deferred = useDeferredValue(f);
  const issues = useMemo(() => analysis?.issues ?? [], [analysis]);
  const shown = useMemo(() => filterIssues(issues, deferred), [issues, deferred]);
  const [selected, setSelected] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const index = shown.findIndex((i) => i.id === selected);
  const current = shown[index];
  const clear = useMemo(() => issues.filter(isClear), [issues]);
  const count = Object.keys(approvals).length;
  const select = (key: "app" | "level" | "kind", label: Key, options: [string, string][]) => (
    <label className="field"><span>{t(label)}</span>
      <select value={f[key]} onChange={(e) => setF({ ...f, [key]: e.target.value })}>
        <option value="">{t("links.all")}</option>
        {options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
      </select></label>
  );

  return (
    <div className={`split ${current ? "has-selection" : ""}`}>
      <div className="list-pane">
        <h1>{t("links.title")}</h1>
        <div className="filters">
          <label className="field grow"><span>{t("links.search")}</span><input type="search" value={f.q} onChange={(e) => setF({ ...f, q: e.target.value })} /></label>
          {select("app", "links.app", [...new Set(issues.map((i) => i.adapter))].map((a) => [a, names[a] ?? a]))}
          {select("level", "links.level", LEVELS.map((l) => [l, t(`level.${l}`)]))}
          {select("kind", "links.kind", [...new Set(issues.map((i) => i.category))].map((c) => [c, t(`category.${c}`)]))}
        </div>
        {shown.length ? <List items={shown} index={index} approvals={approvals} names={names} onSelect={setSelected} />
          : <Empty title={t("links.empty")}>{t("links.empty_text")}</Empty>}
        <footer className="bar">
          <span>{t("links.count", { n: shown.length })}{count > 0 && <> · <b>{t("links.approved", { n: count })}</b></>}</span>
          <div className="row end">
            {count > 0 && <button className="quiet" onClick={() => setApprovals({})}>{t("links.clear")}</button>}
            {clear.some((i) => !approvals[i.id]) && (
              <button onClick={() => setApprovals({ ...approvals, ...Object.fromEntries(clear.map((i) => [i.id, i.matches.candidates[0].path])) })}>
                {t("links.approve_verified", { n: clear.length })}
              </button>
            )}
            <button className="primary" disabled={!count || busy} onClick={async () => { setBusy(true); await makePreview(); setBusy(false); }}>{t("links.preview")}</button>
          </div>
        </footer>
      </div>
      <div className="detail-pane">
        {current
          ? <Detail key={current.id} issue={current} issues={issues} approvals={approvals} setApprovals={setApprovals} names={names} fail={fail} back={() => setSelected(null)} />
          : <p className="muted hint">{t("links.select")}</p>}
      </div>
    </div>
  );
}

function List({ items, index, approvals, names, onSelect }: {
  items: Issue[]; index: number; approvals: Approvals; names: Record<string, string>; onSelect: (id: string) => void;
}) {
  const { t } = useI18n();
  const ref = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 600 });
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () => setView({ top: el.scrollTop, height: el.clientHeight || 600 });
    read();
    const o = new ResizeObserver(read);
    o.observe(el);
    return () => o.disconnect();
  }, []);
  const from = Math.max(0, Math.floor(view.top / ROW) - 6);
  const to = Math.min(items.length, Math.ceil((view.top + view.height) / ROW) + 6);
  const move = (n: number) => {
    const i = Math.max(0, Math.min(items.length - 1, n));
    onSelect(items[i].id);
    const el = ref.current;
    if (!el) return;
    if (i * ROW < el.scrollTop) el.scrollTop = i * ROW;
    else if ((i + 1) * ROW > el.scrollTop + el.clientHeight) el.scrollTop = (i + 1) * ROW - el.clientHeight;
  };
  const key = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.floor(view.height / ROW) - 1);
    const to = { ArrowDown: index + 1, ArrowUp: index - 1, PageDown: index + page, PageUp: index - page, Home: 0, End: items.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    move(to);
  };
  return (
    <div ref={ref} className="vlist" role="listbox" tabIndex={0} aria-label={t("links.title")}
      aria-activedescendant={index >= from && index < to ? `issue-${items[index].id}` : undefined}
      onKeyDown={key} onScroll={(e) => setView({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight || 600 })}>
      <div role="presentation" style={{ height: items.length * ROW }}>
        {items.slice(from, to).map((i, n) => (
          <div key={i.id} id={`issue-${i.id}`} role="option" aria-selected={from + n === index} aria-setsize={items.length} aria-posinset={from + n + 1}
            className="item" style={{ top: (from + n) * ROW, height: ROW }} onClick={() => onSelect(i.id)}>
            <span className="item-name">{baseName(i.path)}</span>
            <span className="item-side">{approvals[i.id] ? <span className="approved">{t("links.approved_as")}</span>
              : i.status === "offline" ? <span className="muted">{t("links.offline")}</span> : <LevelTag level={best(i)} />}</span>
            <span className="item-path">{parentName(i.path)}</span>
            <span className="item-side muted">{names[i.adapter] ?? i.adapter}{i.category === "session" && i.count > 0 && ` · ${t("links.sessions", { n: i.count })}`}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function Detail({ issue, issues, approvals, setApprovals, names, fail, back }: {
  issue: Issue; issues: Issue[]; approvals: Approvals; setApprovals: (a: Approvals) => void; names: Record<string, string>;
  fail: (e: unknown) => void; back: () => void;
}) {
  const { t } = useI18n();
  const cs = issue.matches.candidates;
  const approved = approvals[issue.id];
  const [choice, setChoice] = useState<string>(approved ?? (issue.matches.ambiguous ? "" : cs[0]?.path ?? ""));
  const [manual, setManual] = useState(approved && !cs.some((c) => c.path === approved) ? approved : "");
  const [kind, setKind] = useState<string | null | undefined>();
  const [also, setAlso] = useState(true);
  const twins = issues.filter((i) => i.id !== issue.id && i.repairable && samePath(i.path, issue.path));
  const usingManual = choice === "manual" || (!!manual && choice === manual);
  const target = usingManual ? manual.trim() : choice;

  useEffect(() => {
    if (!manual.trim()) return setKind(undefined);
    let live = true;
    const id = setTimeout(() => void api.pathKind(manual).then((k) => live && setKind(k)), 150);
    return () => { live = false; clearTimeout(id); };
  }, [manual]);
  const manualError = !manual.trim() || kind === undefined ? null
    : kind !== "file" && kind !== "dir" ? t("links.manual_missing")
    : issue.is_dir === true && kind === "file" ? t("links.manual_kind")
    : issue.is_dir === false && kind === "dir" ? t("links.manual_kind_file") : null;
  const ready = !!target && (!usingManual || (kind !== undefined && !manualError));

  const approve = () => {
    const ids = [issue, ...(also ? twins : [])].map((i) => i.id);
    setApprovals({ ...approvals, ...Object.fromEntries(ids.map((id) => [id, target])) });
  };
  const withdraw = () => {
    const next = { ...approvals };
    for (const i of [issue, ...(also ? twins : [])]) delete next[i.id];
    setApprovals(next);
  };

  return (
    <article>
      <button className="quiet back" onClick={back}>{t("links.back")}</button>
      <h2>{baseName(issue.path)}</h2>
      {ready ? <PathDiff from={issue.path} to={target} /> : <div className="diff"><div className="diff-line old"><span className="diff-mark" aria-hidden="true" /><PathText path={issue.path} /></div></div>}
      {issue.status === "offline" && <div className="note"><b>{t("links.offline")}</b><p>{t("links.offline_text")}</p></div>}

      {issue.repairable ? (
        <div className="approve">
          {approved ? <><span className="approved">{t("links.approved_as")}</span><button onClick={withdraw}>{t("links.unapprove")}</button></>
            : <button className="primary" disabled={!ready} onClick={approve}>{t("links.approve")}</button>}
          {!!twins.length && <Toggle label={t("links.also", { apps: [...new Set(twins.map((i) => names[i.adapter] ?? i.adapter))].join(", ") })} checked={also} onChange={setAlso} />}
        </div>
      ) : <div className="note"><b>{t("links.readonly")}</b><p>{t("links.readonly_text")}</p></div>}

      <fieldset disabled={!!approved}>
        <legend>{t("links.candidates")}</legend>
        {issue.matches.ambiguous && <p className="note">{t("links.ambiguous")}</p>}
        {!cs.length && issue.status === "broken" && <div className="note"><b>{t("links.no_candidates")}</b><p>{t("links.no_candidates_text")}</p></div>}
        {cs.map((c) => <CandidateRow key={c.path} c={c} checked={choice === c.path} onPick={() => setChoice(c.path)} fail={fail} />)}
        <div className={`candidate ${usingManual ? "on" : ""}`}>
          <label className="pick"><input type="radio" name="candidate" checked={usingManual} onChange={() => setChoice("manual")} /><span>{t("links.manual")}</span></label>
          {usingManual && (
            <div className="manual">
              <label className="field grow"><span>{t("links.manual_label")}</span>
                <input className="mono" value={manual} spellCheck={false} aria-invalid={!!manualError} onChange={(e) => { setManual(e.target.value); setChoice("manual"); }} /></label>
              <button type="button" onClick={async () => { const p = await api.pick(issue.is_dir !== false); if (p) { setManual(p); setChoice("manual"); } }}>{t("browse")}</button>
              {manualError && <p className="bad" role="alert">{manualError}</p>}
            </div>
          )}
        </div>
      </fieldset>
      {!!cs.length && <p className="muted small">{t("links.not_probability")}</p>}

      <h3>{t("links.used_by")}</h3>
      <ul className="plain">
        {issue.places.slice(0, 8).map((p, i) => <li key={i}><PathText path={p.source} /><small className="mono">{p.locator}</small></li>)}
        {issue.places.length > 8 && <li className="muted">{t("links.more_places", { n: issue.places.length - 8 })}</li>}
      </ul>
    </article>
  );
}

function CandidateRow({ c, checked, onPick, fail }: { c: Candidate; checked: boolean; onPick: () => void; fail: (e: unknown) => void }) {
  const { t } = useI18n();
  return (
    <div className={`candidate ${checked ? "on" : ""}`}>
      <label className="pick"><input type="radio" name="candidate" checked={checked} onChange={onPick} /><PathText path={c.path} /></label>
      <div className="candidate-meta"><LevelTag level={c.level} /><span className="muted small">{t("links.points", { n: c.points })}</span>
        <button type="button" className="quiet" onClick={() => api.reveal(c.path).catch(fail)}>{t("show_in_explorer")}</button></div>
      <ul className="facts-list" aria-label={t("links.why")}>
        {c.evidence.map((e, i) => <li key={i} className={e.points < 0 ? "against" : ""}>{t(`fact.${e.fact}` as Key, { d: e.detail ?? "" })}</li>)}
      </ul>
    </div>
  );
}
