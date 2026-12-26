import { useCallback, useEffect, useState } from "react";
import { api, type Move } from "../api";
import type { Shared } from "../App";
import { useI18n, type Key } from "../i18n";
import { Confirm, Empty, PathDiff } from "../ui";

export function Moves({ fail, status, refresh }: Shared) {
  const { t, date } = useI18n();
  const [items, setItems] = useState<Move[] | null>(null);
  const [asking, setAsking] = useState(false);
  const load = useCallback(() => api.moves().then(setItems).catch(fail), [fail]);
  useEffect(() => { void load(); }, [load, status.index.moves]);
  return (
    <>
      <div className="between"><h1>{t("moves.title")}</h1>{!!items?.length && <button onClick={() => setAsking(true)}>{t("moves.clear")}</button>}</div>
      {items && !items.length && <Empty title={t("moves.empty")}>{t("moves.empty_text")}</Empty>}
      {items?.some((m) => m.method === "inferred") && <p className="muted">{t("moves.inferred_hint")}</p>}
      <ul className="plain moves">{items?.slice(0, 500).map((m) => (
        <li key={m.id}><PathDiff from={m.old_path} to={m.new_path} />
          <small className="muted">{date(m.detected_at)} · {t(`moves.method.${m.method}` as Key)}{m.cross_volume && ` · ${t("moves.cross")}`}</small></li>
      ))}</ul>
      {asking && <Confirm danger title={t("moves.clear_confirm")} yes={t("moves.clear")} onClose={() => setAsking(false)}
        onYes={() => void api.clearMoves().then(load).then(refresh).catch(fail)}>{t("moves.clear_text")}</Confirm>}
    </>
  );
}
