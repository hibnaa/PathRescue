import { useCallback, useEffect, useState } from "react";
import { api, type Record_ } from "../api";
import type { Shared } from "../App";
import { useI18n } from "../i18n";
import { Confirm, Empty, PathDiff, PathText } from "../ui";

const undoable = (r: Record_) => r.state === "committed" || r.state === "incomplete";

export function Repairs({ names, toast, fail, reload }: Shared) {
  const { t, date, bytes } = useI18n();
  const [items, setItems] = useState<Record_[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [ask, setAsk] = useState<{ restore?: string[]; forget?: string } | null>(null);
  const load = useCallback(() => api.history().then(setItems).catch(fail), [fail]);
  useEffect(() => { void load(); }, [load]);

  const restore = async (ids: string[]) => {
    try {
      const r = await api.restore(ids);
      const bad = r.find((x) => x.error);
      if (bad?.error) fail(bad.error);
      else toast({ text: t(r.some((x) => x.record?.state === "conflicted") ? "repairs.conflict" : "repairs.restored") });
    } catch (e) { fail(e); }
    setPicked(new Set());
    await Promise.all([load(), reload().catch(fail)]);
  };
  const forget = async (id: string) => {
    try { await api.forget(id); } catch (e) { fail(e); }
    await load();
  };

  return (
    <>
      <div className="between"><h1>{t("repairs.title")}</h1>
        {picked.size > 0 && <button className="primary" onClick={() => setAsk({ restore: [...picked] })}>{t("repairs.restore_n", { n: picked.size })}</button>}</div>
      {items && !items.length && <Empty title={t("repairs.empty")}>{t("repairs.empty_text")}</Empty>}
      {items?.map((r) => (
        <section key={r.id} className="panel">
          <div className="between">
            <label className="pick"><input type="checkbox" aria-label={t("repairs.select", { app: names[r.adapter] ?? r.adapter })} disabled={!undoable(r)} checked={picked.has(r.id)}
              onChange={(e) => setPicked((s) => { const n = new Set(s); if (e.target.checked) n.add(r.id); else n.delete(r.id); return n; })} />
              <h2>{names[r.adapter] ?? (r.adapter || r.id)}</h2></label>
            <span className={`state s-${r.state}`}>{t(`state.${r.state}`)}</span>
          </div>
          <p className="muted">{date(r.created_at)} · {t("repairs.files", { n: r.files.length })} · {t("repairs.backup", { s: bytes(r.backup_bytes) })}</p>
          {r.state === "damaged" && <p className="note bad">{t("repairs.damaged")}</p>}
          {r.fixes.slice(0, 5).map((f, i) => <PathDiff key={i} from={f.old} to={f.new} />)}
          {!!r.conflicts.length && <div className="note bad"><p>{t("repairs.conflict")}</p><ul>{r.conflicts.map((c, i) => <li key={i} className="mono small">{c}</li>)}</ul></div>}
          <details><summary>{t("repairs.show_files")}</summary><ul className="plain">{r.files.slice(0, 100).map((f) => <li key={f}><PathText path={f} /></li>)}</ul></details>
          <div className="row">
            {undoable(r) && <button onClick={() => setAsk({ restore: [r.id] })}>{t("repairs.restore")}</button>}
            {r.state !== "incomplete" && <button className="quiet" onClick={() => setAsk({ forget: r.id })}>{t("repairs.forget")}</button>}
          </div>
        </section>
      ))}
      {ask?.restore && <Confirm title={t("repairs.confirm")} yes={t("repairs.restore")} onYes={() => void restore(ask.restore!)} onClose={() => setAsk(null)}>{t("repairs.confirm_text")}</Confirm>}
      {ask?.forget && <Confirm danger title={t("repairs.forget_confirm")} yes={t("repairs.forget")} onYes={() => void forget(ask.forget!)} onClose={() => setAsk(null)}>{t("repairs.forget_text")}</Confirm>}
    </>
  );
}
