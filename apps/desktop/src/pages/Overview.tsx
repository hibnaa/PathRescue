import { api } from "../api";
import type { Shared } from "../App";
import { useI18n } from "../i18n";

export function Overview({ status, analysis, names, go, check, save }: Shared) {
  const { t, num, date } = useI18n();
  const broken = analysis?.issues.filter((i) => i.status === "broken") ?? [];
  const verified = broken.filter((i) => i.matches.candidates[0]?.level === "verified" && !i.matches.ambiguous).length;
  const first = !status.index.roots.length && !status.settings.roots.length;
  const addRoot = async () => {
    const p = await api.pick(true);
    if (p) await save({ roots: [...status.settings.roots, p] });
  };

  let title = t("overview.unchecked");
  let text = status.last_check ? t("overview.unchecked_text", { n: status.last_check.broken }) : t("overview.unchecked_first");
  if (first) [title, text] = [t("overview.first"), t("overview.first_text")];
  else if (analysis) {
    [title, text] = broken.length
      ? [t("overview.broken", { n: broken.length }), verified ? t("overview.broken_text", { v: verified }) : t("overview.none_verified")]
      : [t("overview.ok"), t("overview.ok_text")];
  }

  return (
    <>
      <section className={`hero ${analysis && broken.length ? "has-broken" : ""}`}>
        <HeroLine broken={!!broken.length} />
        <h1>{title}</h1>
        <p>{text}</p>
        <div className="row">
          {first && <button className="primary" onClick={addRoot}>{t("add_folder")}</button>}
          {!!broken.length && <button className="primary" onClick={() => go("links")}>{t("overview.review")}</button>}
          <button className={first || broken.length ? "" : "primary"} disabled={status.running} onClick={() => check()}>{t("overview.check")}</button>
        </div>
      </section>
      <dl className="facts">
        <div><dt>{t("overview.last")}</dt><dd>{date(status.last_check?.finished_at)}</dd></div>
        <div><dt>{t("overview.indexed")}</dt><dd>{num(status.index.entries)}</dd></div>
        <div><dt>{t("overview.folders")}</dt><dd>{num(status.settings.roots.length)}</dd></div>
        <div><dt>{t("overview.moves")}</dt><dd>{num(status.index.moves)}</dd></div>
        <div><dt>{t("overview.watch")}</dt><dd>{t(status.settings.watch ? "overview.watch_on" : "overview.watch_off")}</dd></div>
      </dl>
      {analysis && (
        <section>
          <h2>{t("overview.apps")}</h2>
          <table>
            <thead><tr><th scope="col">{t("overview.app")}</th><th scope="col" className="n">{t("overview.refs")}</th><th scope="col" className="n">{t("overview.bad")}</th></tr></thead>
            <tbody>{analysis.adapters.map((a) => ({ ...a, broken: broken.filter((i) => i.adapter === a.id).length })).map((a) => (
              <tr key={a.id}><th scope="row">{names[a.id] ?? a.id}</th><td className="n">{num(a.references)}</td><td className={a.broken ? "n bad" : "n"}>{num(a.broken)}</td></tr>
            ))}</tbody>
          </table>
        </section>
      )}
    </>
  );
}

function HeroLine({ broken }: { broken: boolean }) {
  return (
    <svg className="hero-line" viewBox="0 0 420 84" aria-hidden="true" fill="none" strokeWidth="5" strokeLinecap="round">
      <path d="M12 16v24a26 26 0 0 0 26 26h120" stroke="currentColor" />
      {broken ? <path d="M176 66h6M200 66h6M224 66h6" stroke="var(--signal)" /> : <path d="M158 66c34 0 34-34 52-34s18 34 52 34" stroke="var(--accent)" />}
      <path d="M262 66h132" stroke="currentColor" />
      <circle cx="12" cy="12" r="7" fill="currentColor" stroke="none" /><circle cx="404" cy="66" r="7" fill="currentColor" stroke="none" />
    </svg>
  );
}
