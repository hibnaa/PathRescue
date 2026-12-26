import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";

export type Level = "weak" | "possible" | "strong" | "verified";
export type Category = "session" | "project" | "shortcut" | "workspace" | "config" | "recent";
export interface Failure { code: string; message: string }
export interface Evidence { fact: string; points: number; detail?: string }
export interface Candidate { path: string; level: Level; points: number; evidence: Evidence[] }
export interface Matches { candidates: Candidate[]; ambiguous: boolean }
export interface Issue {
  id: string; adapter: string; path: string; status: "broken" | "offline"; category: Category; count: number;
  repairable: boolean; is_dir: boolean | null; places: { source: string; locator: string }[]; matches: Matches;
}
export interface Problem { path: string; code: string; message: string }
export interface Analysis {
  issues: Issue[]; finished_at: number; cancelled: boolean;
  adapters: { id: string; references: number; broken: number; problems: Problem[] }[];
}
export interface Settings {
  theme: "system" | "light" | "dark"; language: "system" | "en" | "tr"; roots: string[]; excludes: string[];
  disabled_adapters: string[]; enabled_adapters: string[]; shortcut_dirs: string[]; config_paths: string[];
  edit_config_files: boolean; watch: boolean; watch_interval_secs: number; background: boolean; check_network: boolean;
}
export interface Fix { old: string; new: string }
export type RepairState = "prepared" | "committed" | "incomplete" | "rolled_back" | "conflicted" | "damaged";
export interface Record_ {
  id: string; created_at: number; adapter: string; state: RepairState; fixes: Fix[]; ops: number; files: string[];
  conflicts: string[]; backup_bytes: number;
}
export interface Status {
  version: string; settings: Settings; running: boolean; paused: boolean; has_analysis: boolean;
  index: { roots: { path: string; scanned_at: number | null }[]; entries: number; moves: number; db_bytes: number };
  last_check: { finished_at: number; broken: number; references: number } | null;
  interrupted: Record_[]; volumes: { root: string; file_system: string; persistent_ids: boolean }[];
  can_run_in_background: boolean;
}
export interface AdapterStatus {
  id: string; name: string; capability: "repair" | "scan_only"; verified_with: string; processes: string[];
  builtin: boolean; enabled: boolean; detection: { installed: boolean; version: string | null; locations: string[] };
}
export interface Step {
  kind: "edit" | "shortcut" | "database" | "create_folder" | "remove_folder" | "move"; path: string; to?: string;
  total: number; hidden: number; rows: { place: string; old: string; new: string; times: number }[];
}
export interface Preview {
  id: string; adapter: string; fixes: Fix[]; notes: { code: string; arg: string }[]; steps: Step[];
  files: number; values: number; blocked_by: string[]; error: Failure | null;
}
export interface Move {
  id: number; old_path: string; new_path: string; is_dir: boolean; method: string; cross_volume: boolean; detected_at: number;
}
export type Progress =
  | { step: "indexing"; detail: { dirs: number; entries: number; unchanged_dirs: number; current: string } }
  | { step: "reading"; adapter: string }
  | { step: "checking" | "matching"; done: number; total: number };

export const api = {
  status: () => invoke<Status>("status"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  adapters: () => invoke<{ adapters: AdapterStatus[]; problems: Problem[] }>("adapters"),
  startCheck: (full = false) => invoke<void>("start_check", { full }),
  control: (action: "pause" | "resume" | "cancel") => invoke<void>("control", { action }),
  analysis: () => invoke<Analysis | null>("analysis"),
  suggest: (path: string) => invoke<Matches>("suggest", { path }),
  pathKind: (path: string) => invoke<string | null>("path_kind", { path }),
  preview: (choices: { adapter: string; old: string; new: string }[]) => invoke<Preview[]>("preview", { choices }),
  apply: (ids: string[]) =>
    invoke<{ adapter: string; record: Record_ | null; error: Failure | null }[]>("apply", { ids }),
  history: () => invoke<Record_[]>("history"),
  restore: (ids: string[]) =>
    invoke<{ id: string; record: Record_ | null; error: Failure | null }[]>("restore", { ids }),
  forget: (id: string) => invoke<void>("forget", { id }),
  moves: () => invoke<Move[]>("moves"),
  clearMoves: () => invoke<void>("clear_moves"),
  diagnostics: () => invoke<string>("diagnostics"),
  reveal: (path: string) => invoke<void>("reveal", { path }),
  openAdapterFolder: () => invoke<void>("open_adapter_folder"),
  on: <T,>(event: string, f: (payload: T) => void) => listen<T>(event, (e) => f(e.payload)),
  pick: (directory: boolean) => open({ directory, multiple: false }) as Promise<string | null>,
};

export const asFailure = (e: unknown): Failure =>
  e && typeof e === "object" && "code" in e ? (e as Failure) : { code: "unknown", message: String(e) };
