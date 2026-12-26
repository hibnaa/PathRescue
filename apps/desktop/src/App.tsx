import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, asFailure, type Analysis, type Failure, type Preview, type Progress, type Settings, type Status } from "./api";
import { adapterName, I18nContext, makeT, type Key, type Lang } from "./i18n";
import { Apps } from "./pages/Apps";
import { Check } from "./pages/Check";
import { Diagnostics } from "./pages/Diagnostics";
import { Links, type Approvals } from "./pages/Links";
import { Moves } from "./pages/Moves";
import { Overview } from "./pages/Overview";
import { PreviewPage } from "./pages/Preview";
import { Repairs } from "./pages/Repairs";
import { SettingsPage } from "./pages/Settings";
import { useErrorText } from "./ui";

export const PAGES = ["overview", "check", "links", "preview", "repairs", "moves", "apps", "settings", "diagnostics"] as const;
export type Page = (typeof PAGES)[number];
export interface Toast { text: string; bad?: boolean }

export interface Shared {
  status: Status; analysis: Analysis | null; progress: Progress | null; approvals: Approvals; previews: Preview[] | null;
  names: Record<string, string>;
  go: (p: Page) => void; reload: () => Promise<void>; refresh: () => Promise<void>; toast: (t: Toast) => void; fail: (e: unknown) => void;
  save: (patch: Partial<Settings>) => Promise<void>; check: (full?: boolean) => Promise<void>;
  setApprovals: (a: Approvals) => void; makePreview: () => Promise<void>; setPreviews: (p: Preview[] | null) => void;
}

const systemLang = (): Lang => (navigator.language.toLowerCase().startsWith("tr") ? "tr" : "en");

export default function App() {
  const [status, setStatus] = useState<Status | null>(null);
  const [fatal, setFatal] = useState<Failure | null>(null);
  const language = status?.settings.language ?? "system";
  const lang = language === "system" ? systemLang() : language;
  const i18n = useMemo(() => makeT(lang), [lang]);
  const theme = status?.settings.theme ?? "system";

  useEffect(() => { document.documentElement.lang = lang; }, [lang]);
  useEffect(() => {
    if (theme === "system") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = theme;
  }, [theme]);

  const refresh = useCallback(async () => {
    try { setStatus(await api.status()); } catch (e) { setFatal(asFailure(e)); }
  }, []);
  useEffect(() => { void refresh(); }, [refresh]);

  return (
    <I18nContext.Provider value={i18n}>
      {status ? <Shell status={status} refresh={refresh} setStatus={setStatus} />
        : <main className="boot">{fatal ? <p role="alert">{fatal.message}</p> : <p>{i18n.t("loading")}</p>}</main>}
    </I18nContext.Provider>
  );
}

function Shell({ status, refresh, setStatus }: {
  status: Status; refresh: () => Promise<void>; setStatus: React.Dispatch<React.SetStateAction<Status | null>>;
}) {
  const i18n = useMemoI18n(status);
  const { t } = i18n;
  const errorText = useErrorText();
  const [page, go] = useState<Page>("overview");
  const [analysis, setAnalysis] = useState<Analysis | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [approvals, setApprovals] = useState<Approvals>({});
  const [previews, setPreviews] = useState<Preview[] | null>(null);
  const [names, setNames] = useState<Record<string, string>>({});
  const [toast, setToast] = useState<Toast | null>(null);

  // Focus moves together with the content. Doing it later could take it away from where the user just went.
  const shown = useRef(page);
  useLayoutEffect(() => {
    if (shown.current !== page) document.getElementById("content")?.focus();
    shown.current = page;
  }, [page]);
  const fail = useCallback((e: unknown) => {
    const f = asFailure(e);
    setToast({ text: `${errorText(f)} (${f.message})`, bad: true });
  }, [errorText]);

  useEffect(() => {
    if (!toast) return;
    const id = setTimeout(() => setToast(null), toast.bad ? 12000 : 5000);
    return () => clearTimeout(id);
  }, [toast]);

  const reload = useCallback(async () => {
    const a = await api.analysis();
    setAnalysis(a);
    // An approval is only valid for the issue it was given for.
    const ids = new Set(a?.issues.map((i) => i.id));
    setApprovals((old) => Object.fromEntries(Object.entries(old).filter(([id]) => ids.has(id))));
    await refresh();
  }, [refresh]);

  useEffect(() => { void reload().catch(fail); }, [reload, fail]);
  useEffect(() => {
    void api.adapters().then((a) => setNames(Object.fromEntries(a.adapters.map((x) => [x.id, adapterName(i18n, x)]))));
  }, [status.settings.enabled_adapters, i18n]);

  useEffect(() => {
    const subs = [
      api.on("check-started", () => void refresh()),
      api.on<Progress>("check-progress", setProgress),
      api.on<{ cancelled?: boolean; error?: Failure }>("check-finished", async (r) => {
        setProgress(null);
        if (r.error) fail(r.error);
        else setToast({ text: t(r.cancelled ? "check.cancelled" : "check.done") });
        await reload().catch(fail);
      }),
      api.on<number>("moves-detected", (n) => setToast({ text: t("moves.found", { n }) })),
    ];
    return () => subs.forEach((s) => void s.then((off) => off()));
  }, [refresh, reload, fail, t]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const n = Number(e.key);
      if (e.ctrlKey && !e.altKey && !e.shiftKey && n >= 1 && n <= PAGES.length) {
        e.preventDefault();
        go(PAGES[n - 1]);
      }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [go]);

  const shared: Shared = {
    status, analysis, progress, approvals, previews, names, go, refresh, reload, fail, setApprovals, setPreviews, toast: setToast,
    save: async (patch) => {
      try {
        const settings = await api.saveSettings({ ...status.settings, ...patch });
        setStatus((s) => s && { ...s, settings });
        if (patch.roots) await refresh();
      } catch (e) { fail(e); }
    },
    check: async (full = false) => {
      try { await api.startCheck(full); go("check"); } catch (e) { fail(e); }
    },
    makePreview: async () => {
      const choices = (analysis?.issues ?? []).filter((i) => approvals[i.id]).map((i) => ({ adapter: i.adapter, old: i.path, new: approvals[i.id] }));
      try { setPreviews(choices.length ? await api.preview(choices) : null); go("preview"); } catch (e) { fail(e); }
    },
  };
  const broken = analysis?.issues.filter((i) => i.status === "broken").length;

  return (
    <div className="shell">
      <nav aria-label={t("nav.label")}>
        <div className="brand"><Mark /><span>PathRescue</span></div>
        <ul>
          {PAGES.map((p, i) => (
            <li key={p} className={p === "settings" ? "gap" : ""}>
              <button aria-current={page === p ? "page" : undefined} title={`Ctrl+${i + 1}`} onClick={() => go(p)}>
                <span>{t(`nav.${p}` as Key)}</span>
                {p === "links" && !!broken && <b className="badge">{i18n.num(broken)}</b>}
                {p === "check" && status.running && <b className="badge live">•</b>}
              </button>
            </li>
          ))}
        </ul>
        <small className="version">{status.version}</small>
      </nav>
      <main id="content" tabIndex={-1} className={`page-${page}`}>
        {status.interrupted.map((r) => (
          <div key={r.id} className="banner" role="alert">
            <div><h2>{t("interrupted.title")}</h2><p>{t("interrupted.text", { app: names[r.adapter] ?? r.adapter })}</p></div>
            <button className="primary" onClick={async () => {
              try {
                const [x] = await api.restore([r.id]);
                if (x?.error) fail(x.error);
                else setToast({ text: t(x?.record?.state === "conflicted" ? "repairs.conflict" : "repairs.restored") });
              } catch (e) { fail(e); }
              await reload().catch(fail);
            }}>{t("interrupted.action")}</button>
          </div>
        ))}
        {page === "overview" && <Overview {...shared} />}
        {page === "check" && <Check {...shared} />}
        {page === "links" && <Links {...shared} />}
        {page === "preview" && <PreviewPage {...shared} />}
        {page === "repairs" && <Repairs {...shared} />}
        {page === "moves" && <Moves {...shared} />}
        {page === "apps" && <Apps {...shared} />}
        {page === "settings" && <SettingsPage {...shared} />}
        {page === "diagnostics" && <Diagnostics {...shared} />}
      </main>
      <div className="toasts" role="status" aria-live="polite">
        {toast && <div className={toast.bad ? "toast bad" : "toast"}><span>{toast.text}</span>
          <button className="quiet" onClick={() => setToast(null)}>{t("close")}</button></div>}
      </div>
    </div>
  );
}

function useMemoI18n(status: Status) {
  const l = status.settings.language;
  return useMemo(() => makeT(l === "system" ? systemLang() : l), [l]);
}

export function Mark() {
  return (
    <svg viewBox="0 0 28 24" width="28" height="24" aria-hidden="true" fill="none" strokeWidth="2.6" strokeLinecap="round">
      <path d="M4 5v8a5 5 0 0 0 5 5h1" stroke="currentColor" /><path d="M19 18h5" stroke="currentColor" />
      <path d="M10 18c2.6 0 2.6-5 4.5-5s2 5 4.5 5" stroke="var(--signal)" />
      <circle cx="4" cy="4" r="2.6" fill="currentColor" /><circle cx="24" cy="18" r="2.6" fill="currentColor" />
    </svg>
  );
}
