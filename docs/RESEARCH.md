# Research

What was found out before and during development, and how. Application data was examined on a Windows 11 PC (build 26300) in December 2026. Repairs were tried on throw-away profiles only.

## Similar projects

| Project | Scope |
| --- | --- |
| [ccmv](https://github.com/seflue/ccmv), [claude-mv](https://github.com/justinstimatze/claude-mv), [mvcp](https://github.com/plosson/mvcp), [claude-repath](https://pypi.org/project/claude-repath/) | Command line tools that move a project together with its Claude Code data, or fix it afterwards when told the old and new path |
| codex-relink (npm) | The same for Codex |
| NeatShift, LinkFix, LiNK Fixer, ShortcutFinder | Links or Windows shortcuts only |
| LinkTek LinkFixer | Commercial, links inside office documents |

None of them combines several applications, finds the new location by evidence, or follows moves on its own. The underlying problem is reported in the trackers of [Claude Code](https://github.com/anthropics/claude-code/issues) (33634, 33636, 27473) and [Codex](https://github.com/openai/codex/issues) (17540, 14370).

## Windows

- **Change journal without administrator rights.** `FSCTL_READ_USN_JOURNAL` is denied to normal users. `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL` works, but the records arrive without file names. PathRescue therefore takes the old path from its index and resolves the new one with `OpenFileById` and `GetFinalPathNameByHandle`.
- **File ids** survive renames and moves on one NTFS volume, but not copies or moves between volumes. FAT and exFAT have no lasting ids.
- **Folder times** change on NTFS when something is added to a folder, but not on exFAT (measured on Windows Server through the test volumes in CI). PathRescue therefore reads every folder again on such drives.
- **`IShellLink::SetPath`** also changes the working folder of a shortcut if it was the target's folder. PathRescue sets both explicitly and compares all fields before and after.
- **`ReplaceFile`** keeps permissions, attributes and creation time of the replaced file.

## Claude Code 2.1.358

- Sessions are in `~/.claude/projects/<folder>/<session id>.jsonl`. The folder name is the working directory with every character outside `A-Z a-z 0-9` replaced by `-`; this matched 145 of 146 folders examined. Two different paths can share a folder. PathRescue detects this and leaves such folders alone.
- Each record carries the working directory in `cwd`. `sessions-index.json` holds `fullPath` and `projectPath`.
- `~/.claude.json` keeps project settings under `projects`, usually with forward slashes, and `githubRepoPaths`. `~/.claude/history.jsonl` has a `project` per prompt.
- `claude --resume <id>` finds a session anywhere. The list of sessions and `claude --continue` only look at the current folder, so in a moved project they silently start afresh. After a repair, `--continue` picks up the old session in the new folder. A test with the real program confirms this.
- Very long paths get a shortened, hashed folder name. PathRescue does not create these.

## Codex CLI 0.180.0

- Sessions are logs in `~/.codex/sessions/…/rollout-*.jsonl` plus rows in `state_<n>.sqlite`: `threads.cwd`, often in `\\?\` form, and `project_roots.path`.
- Changing only the database does not last, because Codex takes the folder from the log. Changing both works. A test with the real program lists and resumes a repaired session in the new folder.
- In the log, `session_meta`, `turn_context` and `thread_settings_applied` carry the working directory. Other records are conversation and are not changed.
- `config.toml` stores trust per project path. A repair moves the entry, which the preview points out.
- The desktop application keeps further catalogs (`sqlite/codex*.db`, `.codex-global-state.json`). Their rules are not known, so they are not touched.

## Visual Studio Code 1.151.1

- The list of recent folders moved from `User/globalStorage/state.vscdb` to `~/.vscode-shared/sharedStorage/state.vscdb`. Both are supported.
- Workspace state is in `User/workspaceStorage/<id>`. For a folder, the id is the MD5 of the path with a lower-case drive letter followed by the creation time in milliseconds; this matched 23 of 25 folders examined. PathRescue computes the id for the new location and moves the state there, so open editors and extension data survive.
- `storage.json` associates profiles with folders. `.code-workspace` files are JSON with comments. Absolute folders in them can be repaired; relative ones are only reported.

## Windows Terminal

`settings.json` keeps `startingDirectory`, `backgroundImage` and `icon` per profile. It became the example for adapter files.
