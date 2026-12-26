"""Fills the table in docs/BENCHMARKS.md from results of the bench example.

python scripts/benchmark-table.py "Desktop PC=result.json" "GitHub runner=other.json"
"""
import json
import re
import sys

ROWS = [
    ("First index", "first_index"),
    ("Scan again, nothing changed", "rescan_unchanged"),
    ("Scan again, reading every folder", "rescan_full"),
    ("Ask the change journal 100 times, nothing changed", "poll_without_changes_x100"),
    ("Recover 100 moved folders", "recover_100_moved_folders"),
    ("Look up 1,000 paths in the database", "lookup_1000_paths"),
    ("Find new locations for 1,000 broken links", "match_1000_broken_links"),
    ("Repair 200 session logs of 1 MB", "repair_200_logs_of_1_mb"),
    ("Restore them", "restore_200_logs_of_1_mb"),
]


def ms(v):
    return f"{v / 1000:,.2f} s" if v >= 1000 else f"{v:,.0f} ms"


runs = [(a.split("=", 1)[0], json.load(open(a.split("=", 1)[1], encoding="utf-8-sig"))) for a in sys.argv[1:]]
line = lambda cells: "| " + " | ".join(cells) + " |"
out = [line([""] + [n for n, _ in runs]), line(["---"] * (len(runs) + 1))]
out.append(line(["Files and folders"] + [f"{d['entries']:,}" for _, d in runs]))
out += [line([label] + [ms(d[key]["ms"]) for _, d in runs]) for label, key in ROWS]
idx = lambda d, k: d["first_index"][k]
out.append(line(["Read / written during the first index"] + [f"{idx(d, 'read_mb'):,.0f} / {idx(d, 'written_mb'):,.0f} MB" for _, d in runs]))
out.append(line(["Peak memory while indexing and searching"] + [f"{d['match_1000_broken_links']['peak_mb']:,.0f} MB" for _, d in runs]))
out.append(line(["Database"] + [f"{d['database_mb']:,.0f} MB" for _, d in runs]))
path = "docs/BENCHMARKS.md"
text = open(path, encoding="utf-8").read()
block = "<!-- core -->\n" + "\n".join(out) + "\n<!-- /core -->"
text = re.sub(r"<!-- core -->(.*<!-- /core -->)?", lambda _: block, text, count=1, flags=re.S)
open(path, "w", encoding="utf-8", newline="\n").write(text)
