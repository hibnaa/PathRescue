import { useCallback, useEffect, useState } from "react";
import { api, type AdapterStatus, type Problem } from "../api";
import type { Shared } from "../App";
import { adapterName, useI18n } from "../i18n";
import { PathText, Toggle } from "../ui";
import { toggleAdapter } from "./Check";

export function Apps({ status, save, fail }: Shared) {
  const i18n = useI18n();
  const { t } = i18n;
  const [data, setData] = useState<{ adapters: AdapterStatus[]; problems: Problem[] } | null>(null);
  const load = useCallback(() => api.adapters().then(setData).catch(fail), [fail]);
  useEffect(() => { void load(); }, [load, status.settings]);
  const row = (a: AdapterStatus) => (
    <li key={a.id} className="app">
      <Toggle label={adapterName(i18n, a)} checked={a.enabled} disabled={status.running} onChange={(on) => save(toggleAdapter(status.settings, a, on))}
        hint={a.verified_with ? t("apps.verified", { v: a.verified_with }) : a.builtin ? t("apps.files_needed") : t("apps.unverified")} />
      <span>{t(a.capability === "repair" || status.settings.edit_config_files && a.builtin ? "apps.repair" : "apps.scan_only")}</span>
      <span className={a.detection.installed ? "ok" : "muted"}>{t(a.detection.installed ? "apps.detected" : a.builtin && a.capability === "scan_only" ? "apps.not_set_up" : "apps.missing")}</span>
    </li>
  );
  const custom = data?.adapters.filter((a) => !a.builtin) ?? [];
  return (
    <>
      <h1>{t("apps.title")}</h1>
      <section><h2>{t("apps.builtin")}</h2><ul className="plain">{data?.adapters.filter((a) => a.builtin).map(row)}</ul></section>
      <section>
        <h2>{t("apps.custom")}</h2>
        <p className="lead">{t("apps.custom_text")}</p>
        {custom.length ? <ul className="plain">{custom.map(row)}</ul> : <p className="muted">{t("apps.no_custom")}</p>}
        <div className="row"><button onClick={() => api.openAdapterFolder().catch(fail)}>{t("apps.open")}</button><button onClick={load}>{t("apps.reload")}</button></div>
      </section>
      {!!data?.problems.length && <section><h2>{t("apps.problems")}</h2><ul className="plain">{data.problems.map((p) => <li key={p.path} className="note bad"><PathText path={p.path} /><small>{p.message}</small></li>)}</ul></section>}
    </>
  );
}
