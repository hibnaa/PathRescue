import { useEffect, useState } from "react";
import { api, type AdapterStatus } from "../api";
import type { Shared } from "../App";
import { adapterName, useI18n } from "../i18n";
import { PathText, Toggle, useErrorText } from "../ui";

export function toggleAdapter(s: Shared["status"]["settings"], a: AdapterStatus, on: boolean) {
  const set = (list: string[], add: boolean) => (add ? [...new Set([...list, a.id])] : list.filter((x) => x !== a.id));
  return a.builtin ? { disabled_adapters: set(s.disabled_adapters, !on) } : { enabled_adapters: set(s.enabled_adapters, on) };
}

export function Check({ status, analysis, progress, names, save, check, fail, refresh }: Shared) {
  const i18n = useI18n();
  const { t } = i18n;
  const errorText = useErrorText();
  const [adapters, setAdapters] = useState<AdapterStatus[]>([]);
  const [full, setFull] = useState(false);
  useEffect(() => { void api.adapters().then((a) => setAdapters(a.adapters)).catch(fail); }, [status.settings, fail]);
  const problems = analysis?.adapters.flatMap((a) => a.problems) ?? [];
  const send = async (a: "pause" | "resume" | "cancel") => { await api.control(a); await refresh(); };

  let label = "", detail = "", value: number | undefined;
  if (progress?.step === "indexing") {
    label = t("check.indexing");
    detail = t("check.entries", { n: progress.detail.entries, d: progress.detail.dirs, u: progress.detail.unchanged_dirs });
  } else if (progress?.step === "reading") label = t("check.reading", { app: names[progress.adapter] ?? progress.adapter });
  else if (progress) {
    label = t(progress.step === "checking" ? "check.checking" : "check.matching");
    value = progress.total ? progress.done / progress.total : undefined;
  }

  return (
    <>
      <h1>{t("check.title")}</h1>
      <p className="lead">{t("check.intro")}</p>
      {status.running ? (
        <section className="panel" aria-busy="true">
          <h2>{status.paused ? t("check.paused") : label || t("loading")}</h2>
          <progress aria-label={label} value={value} max={1} />
          <p className="muted one-line">{detail}</p>
          {progress?.step === "indexing" && <p className="muted one-line mono">{progress.detail.current}</p>}
          <div className="row">
            <button onClick={() => send(status.paused ? "resume" : "pause")}>{t(status.paused ? "check.resume" : "check.pause")}</button>
            <button onClick={() => send("cancel")}>{t("cancel")}</button>
          </div>
        </section>
      ) : (
        <div className="row wide">
          <button className="primary" onClick={() => check(full)}>{t("check.start")}</button>
          <Toggle label={t("check.full")} checked={full} onChange={setFull} />
        </div>
      )}
      <div className="columns">
        <section>
          <h2>{t("check.apps")}</h2>
          {adapters.map((a) => (
            <Toggle key={a.id} label={adapterName(i18n, a)} checked={a.enabled} disabled={status.running}
              hint={a.detection.installed ? undefined : t(a.builtin && a.capability === "scan_only" ? "apps.files_needed" : "check.not_found")}
              onChange={(on) => save(toggleAdapter(status.settings, a, on))} />
          ))}
        </section>
        <section>
          <h2>{t("check.folders")}</h2>
          <FolderList items={status.settings.roots} disabled={status.running} empty={t("check.no_folders")} onChange={(roots) => save({ roots })} />
        </section>
      </div>
      {!!problems.length && !status.running && (
        <section>
          <h2>{t("check.problems")}</h2>
          <p className="muted">{t("check.problems_text")}</p>
          <ul className="plain">{problems.map((p, i) => <li key={i}><PathText path={p.path} /><small>{errorText(p)} {p.message}</small></li>)}</ul>
        </section>
      )}
    </>
  );
}

export function FolderList({ items, onChange, empty, files, disabled }: {
  items: string[]; onChange: (v: string[]) => void; empty: string; files?: boolean; disabled?: boolean;
}) {
  const { t } = useI18n();
  const add = async (dir: boolean) => {
    const p = await api.pick(dir);
    if (p && !items.includes(p)) onChange([...items, p]);
  };
  return (
    <>
      {items.length ? (
        <ul className="plain">{items.map((p) => (
          <li key={p} className="between"><PathText path={p} />
            <button className="quiet" disabled={disabled} aria-label={`${t("remove")}: ${p}`} onClick={() => onChange(items.filter((x) => x !== p))}>{t("remove")}</button></li>
        ))}</ul>
      ) : <p className="muted">{empty}</p>}
      <div className="row">
        <button disabled={disabled} onClick={() => add(true)}>{t("add_folder")}</button>
        {files && <button disabled={disabled} onClick={() => add(false)}>{t("add_file")}</button>}
      </div>
    </>
  );
}
