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

## Android Studio 2026.1.1 and JetBrains IDEs

- `%APPDATA%\Google\AndroidStudio<version>\options\recentProjects.xml` holds the component `RecentProjectsManager`. Each project is the key of an entry in the map `additionalInfo`; `lastOpenedProject` and `lastProjectLocation` are options. Paths use forward slashes, and `$USER_HOME$` stands for the profile folder. The files of versions 2023.2, 2024.2 and 2026.1.1 look alike.
- The field names match `RecentProjectMetaInfo.kt` and `RecentProjectsManagerBase.kt` in the public source of the IntelliJ platform. JetBrains' own IDEs use the same code and keep their files in `%APPDATA%\JetBrains\<product>`. None was installed, so this was **not tried with one**.
- `trusted-paths.xml` lists folders that may run code. It is not touched: trust should be given again by the user.

## Unity Hub 4.0.4

- `%APPDATA%\UnityHub\projects-v1.json` maps each project path to a record that repeats it in `path`. Both change in one edit. `projectDir.json` holds the default folder.
- The editor's own recent list is in the registry, which PathRescue does not edit.

## Blender 4.2 to 5.3

- `%APPDATA%\Blender Foundation\Blender\<version>\config\recent-files.txt` has one path per line. `bookmarks.txt` has the sections `[Bookmarks]` and `[Recent]`, folder paths with a trailing backslash and optional names in lines starting with `!`.
- Paths inside `.blend` files are binary data and not touched. Blender has *File > External Data > Find Missing Files* for them.

## OBS Studio 32.1.2

- `basic\profiles\*\basic.ini` holds the recording folders. OBS escapes backslashes there, so `C:\\new` must not become `C:\new`: OBS would read the `\n` as a line break. PathRescue keeps doubled backslashes doubled.
- `basic\scenes\*.json` holds sources, filters, transitions and scripts. The scenes on the examined PC contained no media, so the field names come from the public source of this version: `file` (image), `local_file` (media), `files[].value` (slide show), `playlist[].value` (VLC), `image_path` (filters), `path` and `track_matte_path` (stinger), `path` (scripts). The repair itself was tested with files written in that form.
- `service.json` contains the stream key and is never opened.

## Playlists

M3U files are one path per line, with comments starting with `#`. XSPF, WPL and ZPL are XML, PLS is INI. They are handled like other plain files: only in the places you choose, and only reported until you allow repairs. Relative entries are left alone.

## Unreal Engine

An installation of Unreal Engine 5.8 without projects or custom builds was available. It contained no paths to examine, so there is no adapter.

## Background process

Windows starts programs listed under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` when the user signs in. That needs no administrator rights and can be switched off in the Task Manager as well.

## Starting

A web view that cannot start (missing runtime, unusable or still occupied data folder) made version 0.1.0 end without a word. The occupied folder was reproduced: error `0x800700AA`, caused by a web view process left over from a killed instance.
