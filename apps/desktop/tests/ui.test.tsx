import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { Issue } from "../src/api";
import { dictionaries, makeT } from "../src/i18n";
import { filterIssues, isClear } from "../src/pages/Links";
import { canApply } from "../src/pages/Preview";
import { align, baseName, parentName } from "../src/paths";
import { PathDiff } from "../src/ui";

afterEach(cleanup);

const issue = (o: Partial<Issue> = {}): Issue => ({
  id: "1", adapter: "claude-code", path: "C:\\İş\\Proje", status: "broken", category: "session", count: 1, repairable: true, is_dir: true, places: [],
  matches: { ambiguous: false, candidates: [{ path: "C:\\Yeni\\Proje", level: "verified", points: 100, evidence: [] }] }, ...o,
});

describe("path alignment", () => {
  it("separates what changed from what stayed", () => {
    expect(align("C:\\a\\b\\c", "c:\\a\\x\\y\\c")).toEqual({ head: ["C:", "a"], old: ["b"], new: ["x", "y"], tail: ["c"] });
  });
  it("handles pure insertion, removal and identical paths", () => {
    expect(align("C:\\a\\a", "C:\\a\\a\\a")).toEqual({ head: ["C:", "a", "a"], old: [], new: ["a"], tail: [] });
    expect(align("C:\\a\\b", "C:\\b").old).toEqual(["a"]);
    expect(align("C:\\a", "C:\\a")).toEqual({ head: ["C:", "a"], old: [], new: [], tail: [] });
  });
  it("keeps server names whole", () => {
    expect(align("\\\\srv\\s\\a", "D:\\a").old).toEqual(["\\\\srv", "s"]);
    expect([baseName("\\\\srv\\s\\a"), parentName("C:\\x\\a")]).toEqual(["a", "C:\\x"]);
  });
  it("renders both complete paths", () => {
    render(<PathDiff from={"C:\\a\\b"} to={"D:\\a\\b"} />);
    expect([...document.querySelectorAll(".path")].map((e) => e.textContent)).toEqual(["C:\\a\\b", "D:\\a\\b"]);
    expect(screen.getByText("C:\\").className).toBe("changed");
  });
});

describe("approving in bulk", () => {
  it("only covers verified, unambiguous, repairable links", () => {
    expect(isClear(issue())).toBe(true);
    expect(isClear(issue({ repairable: false }))).toBe(false);
    const c = issue().matches.candidates;
    expect(isClear(issue({ matches: { ambiguous: true, candidates: c } }))).toBe(false);
    expect(isClear(issue({ matches: { ambiguous: false, candidates: [{ ...c[0], level: "strong" }] } }))).toBe(false);
    expect(isClear(issue({ matches: { ambiguous: false, candidates: [] } }))).toBe(false);
  });
  it("never applies a plan with an error, a running program or no steps", () => {
    const p = { id: "x", adapter: "a", fixes: [], notes: [], files: 1, values: 1, blocked_by: [], error: null, steps: [{ kind: "edit" as const, path: "p", total: 1, hidden: 0, rows: [] }] };
    expect(canApply(p)).toBe(true);
    expect(canApply({ ...p, blocked_by: ["claude.exe"] })).toBe(false);
    expect(canApply({ ...p, error: { code: "in_use", message: "" } })).toBe(false);
    expect(canApply({ ...p, steps: [] })).toBe(false);
    expect(canApply({ ...p, id: "" })).toBe(false);
  });
});

it("filters by text, application, level and type", () => {
  const all = [issue(), issue({ id: "2", adapter: "vscode", path: "D:\\x", category: "recent", matches: { ambiguous: false, candidates: [] } })];
  const f = { q: "", app: "", level: "", kind: "" };
  expect(filterIssues(all, f)).toHaveLength(2);
  expect(filterIssues(all, { ...f, q: "proje" }).map((i) => i.id)).toEqual(["1"]);
  expect(filterIssues(all, { ...f, level: "none" }).map((i) => i.id)).toEqual(["2"]);
  expect(filterIssues(all, { ...f, app: "vscode", kind: "session" })).toEqual([]);
});

describe("translations", () => {
  it("use the same placeholders in both languages", () => {
    const vars = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
    for (const [k, v] of Object.entries(dictionaries.en)) expect(vars(dictionaries.tr[k as keyof typeof dictionaries.tr]), k).toEqual(vars(v));
  });
  it("format numbers and sizes for the language", () => {
    expect(makeT("tr").t("overview.broken", { n: 12345 })).toBe("12.345 bozuk bağlantı");
    expect([1, 2].map((n) => makeT("en").t("links.sessions", { n }))).toEqual(["1 session", "2 sessions"]);
    expect(makeT("en").bytes(1536)).toBe("1.5 KB");
  });
});
