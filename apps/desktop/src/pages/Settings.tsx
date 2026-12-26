import { useState } from "react";
import type { Settings } from "../api";
import type { Shared } from "../App";
import { useI18n } from "../i18n";
import { Toggle } from "../ui";
import { FolderList } from "./Check";

export function SettingsPage({ status, save }: Shared) {
  const { t } = useI18n();
  const s = status.settings;
  const [excludes, setExcludes] = useState(s.excludes.join("\n"));
  const [interval, setInterval_] = useState(String(s.watch_interval_secs));
  const off = status.running;
  return (
    <div className="settings">
      <h1>{t("settings.title")}</h1>
      <section>
        <h2>{t("settings.appearance")}</h2>
        <div className="row">
          <label className="field"><span>{t("settings.theme")}</span>
            <select value={s.theme} onChange={(e) => save({ theme: e.target.value as Settings["theme"] })}>
              <option value="system">{t("settings.theme.system")}</option><option value="light">{t("settings.theme.light")}</option><option value="dark">{t("settings.theme.dark")}</option>
            </select></label>
          <label className="field"><span>{t("settings.language")}</span>
            <select value={s.language} onChange={(e) => save({ language: e.target.value as Settings["language"] })}>
              <option value="system">{t("settings.language.system")}</option><option value="en">English</option><option value="tr">Türkçe</option>
            </select></label>
        </div>
      </section>
      <section>
        <h2>{t("settings.folders")}</h2>
        <h3>{t("settings.roots")}</h3><p className="muted">{t("settings.roots_text")}</p>
        <FolderList items={s.roots} disabled={off} empty={t("none")} onChange={(roots) => save({ roots })} />
        <label className="field block"><span>{t("settings.excludes")}</span><small>{t("settings.excludes_text")}</small>
          <textarea rows={6} className="mono" spellCheck={false} value={excludes} onChange={(e) => setExcludes(e.target.value)}
            onBlur={() => save({ excludes: excludes.split("\n").map((x) => x.trim()).filter(Boolean) })} /></label>
      </section>
      <section>
        <h2>{t("settings.watching")}</h2>
        <Toggle label={t("settings.watch")} hint={t("settings.watch_text")} checked={s.watch} onChange={(watch) => save({ watch })} />
        {status.can_run_in_background && (
          <Toggle label={t("settings.background")} hint={t("settings.background_text")} checked={s.background} disabled={!s.watch} onChange={(background) => save({ background })} />
        )}
        <label className="field"><span>{t("settings.interval")}</span>
          <input type="number" min={5} max={3600} value={interval} disabled={!s.watch} onChange={(e) => setInterval_(e.target.value)}
            onBlur={() => { const n = Math.min(3600, Math.max(5, Number(interval) || 15)); setInterval_(String(n)); void save({ watch_interval_secs: n }); }} /></label>
        <Toggle label={t("settings.network")} hint={t("settings.network_text")} checked={s.check_network} onChange={(check_network) => save({ check_network })} />
      </section>
      <section>
        <h2>{t("settings.shortcuts")}</h2><p className="muted">{t("settings.shortcuts_text")}</p>
        <FolderList items={s.shortcut_dirs} empty={t("none")} onChange={(shortcut_dirs) => save({ shortcut_dirs })} />
      </section>
      <section>
        <h2>{t("settings.configs")}</h2><p className="muted">{t("settings.configs_text")}</p>
        <FolderList files items={s.config_paths} empty={t("none")} onChange={(config_paths) => save({ config_paths })} />
        <Toggle label={t("settings.edit")} hint={t("settings.edit_text")} checked={s.edit_config_files} onChange={(edit_config_files) => save({ edit_config_files })} />
      </section>
    </div>
  );
}
