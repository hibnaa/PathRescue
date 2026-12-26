import { useEffect, useState } from "react";
import { api } from "../api";
import type { Shared } from "../App";
import { useI18n } from "../i18n";

export function Diagnostics({ status, fail, toast }: Shared) {
  const { t } = useI18n();
  const [report, setReport] = useState("");
  useEffect(() => { void api.diagnostics().then(setReport).catch(fail); }, [fail]);
  return (
    <>
      <h1>{t("diagnostics.title")}</h1>
      <p className="lead">{t("diagnostics.text")}</p>
      <section><h2>{t("diagnostics.drives")}</h2>
        <ul className="plain">{status.volumes.map((v) => <li key={v.root}><b>{v.root}</b> {v.file_system}, {t(v.persistent_ids ? "diagnostics.ids" : "diagnostics.no_ids")}</li>)}</ul></section>
      <div className="row"><button disabled={!report} onClick={() => navigator.clipboard.writeText(report).then(() => toast({ text: t("diagnostics.copied") }), fail)}>{t("diagnostics.copy")}</button></div>
      <pre tabIndex={0} aria-label={t("diagnostics.title")}>{report || t("loading")}</pre>
    </>
  );
}
