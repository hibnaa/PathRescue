# Architecture

```
apps/desktop/src          React interface (no logic about paths or files)
        │ commands and events
apps/desktop/src-tauri    window, background checks, plan storage        crates/cli
        └───────────────────────────┬────────────────────────────────────────┘
                              crates/core
```

| Part | Module | Task |
| --- | --- | --- |
| Scanner, indexer | `index` | Walks chosen folders in parallel and keeps one row per entry in SQLite |
| Change tracker | `tracker` | Recognises moves by file id and replays the USN change journal |
| File identity | `identity`, `git` | Remembers ids, sizes, times, partial content hashes, folder contents, samples of files in folders and Git remotes |
| Matching | `matcher` | Collects candidates, scores evidence, assigns a level |
| Broken path detection | `analysis` | Runs adapters, checks paths, asks for matches, builds plans |
| Adapters | `adapters` | Know where an application keeps paths and what has to change |
| Formats | `formats`, `paths` | Edit JSON, JSONL, YAML, TOML, INI, XML and lists of lines in place; read and write path spellings |
| Repair, backup, rollback | `repair` | The only code that changes files of other applications |
| Diagnostics | `diagnostics` | Report without personal data |
| Platform | `platform` | Windows calls behind a small interface; `generic.rs` marks what other systems need |

## Index

An entry stores its parent's id, not its full path. Moving a folder with a million files therefore changes one row. An unchanged folder is recognised by its modification time and not listed again, except on FAT and exFAT, which do not update that time. Files edited in place do not change their folder's time, so their stored size can be out of date; matching always checks the disk before it relies on a value.

Links and junctions are recorded but not followed, which rules out loops. Memory stays bounded because entries are written in batches.

## Following moves

NTFS keeps a file's id across renames and moves on the same volume. PathRescue reads the change journal with `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`. Without administrator rights Windows leaves out the names, so the old path comes from the index and the new one from opening the file by id. The journal is persistent, so moves made while PathRescue was closed are found later, unless the journal has wrapped around; a scan then compares ids instead.

On FAT and exFAT, and between drives, there is no lasting id. An equal item that appears while another vanishes is recorded as *inferred* and never counts as proof.

### In the background

`PathRescue.exe --background` is the same program without a window or web view, only an icon in the notification area. It is started by the switch in the settings, by the `Run` key of the current user after signing in, and with the window. It pauses while a window is open, polls the journal, checks references only when something moved, and ends when the switch is turned off. Named mutexes derived from the data folder keep it single and tell it whether a window is open. The uninstaller removes the `Run` entry. Portable copies and test profiles never write it.

## Matching

Each fact adds or removes points. The level follows from points and two flags: *proven* (file id, recorded move, equal content of a file) and *contradiction*. Equal files inside a folder give many points but no proof, because the folder may be an old copy. A contradiction blocks Verified. If the two best candidates have the same level and nearly the same points, the result is ambiguous and nothing is preselected.

Once one item of a moved folder is matched, its siblings get the same relocation as a candidate, but it still has to exist.

## Repair

1. **Plan.** Adapters return operations: edit text, shortcut or database cells, create, move or remove an empty folder. The engine records a hash of each file. The interface only ever holds the plan's id.
2. **Preflight.** Hashes unchanged, applications closed, files not locked, read-only, linked or hard-linked, targets free.
3. **Prepare.** Copies all files, then writes the plan with a checksum and flushes both.
4. **Apply.** Writes the intention to a journal and flushes it before each step. Text goes to a temporary file, is parsed again and compared with the original (only approved values may differ), then replaces the original with `ReplaceFile`, which keeps permissions and creation time. Database cells change in one SQLite transaction.
5. **Verify** and mark as committed. On any error, everything begun is undone in reverse order.

Restoring uses the same journal, so an interrupted repair and a finished one are undone by the same code. If a file has changed since the repair, only PathRescue's own values are reverted. If that is not possible, the file is left alone and reported.

One repair or restore runs at a time across all PathRescue processes.

## Interface

React without a state library. The list of broken links draws only visible rows. The window has permission to listen to events, open the system's file dialog and call the listed commands, and nothing else.
