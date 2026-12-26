# PathRescue

**English** · [Türkçe](README.tr.md)

You move or rename a project folder. Claude Code no longer lists its sessions, Codex opens the old location, VS Code shows a dead entry, and a desktop shortcut does nothing. PathRescue finds these broken references, works out where the files went, and repairs the references after you approve each change.

It is a Windows 10/11 desktop application. It works locally: no account, no cloud service, no telemetry.

![List of broken links with the evidence for a new location](docs/images/broken-links.png)

## Install

Download from [Releases](https://github.com/hibnaa/PathRescue/releases):

- `…_x64-setup.exe` installs for the current user, without administrator rights.
- `…_x64-portable.zip` runs from any folder and includes the command line tool.

The files are **not code signed**, because the project has no certificate, so SmartScreen may warn about an unknown publisher. Each release lists SHA-256 checksums and carries a build provenance statement you can check with `gh attestation verify <file> --repo hibnaa/PathRescue`.

## Use

1. Choose the folders where your projects and files live. PathRescue builds a local index of them.
2. Run a scan. It changes nothing.
3. Under **Broken links**, look at the suggested locations and the reasons for them. Approve the right one, or choose a location yourself.
4. Check every change in the **Repair preview**, then repair.
5. If you change your mind, restore the original files under **Repairs & backups**.

PathRescue follows moves while it is open. Under **Settings** you can let a small process continue in the background. It shows an icon in the notification area, reports newly broken links and never repairs anything by itself. It is off by default and not available in the portable version.

PathRescue is most reliable when it has indexed a folder *before* something in it moves. It can also help afterwards, with weaker evidence.

## What it can repair

| Application | References | Verified with |
| --- | --- | --- |
| Claude Code | Session folders, session logs, project settings, prompt history | 2.1.358 |
| Codex CLI | Session logs, session database, trusted projects | 0.180.0 |
| Visual Studio Code | Recently opened, workspace state, profile associations, `.code-workspace` files | 1.151.1 |
| Windows shortcuts | Target, working folder, icon on the desktop, Start menu and taskbar | Windows 11 |
| Android Studio, JetBrains IDEs | Recent and last opened projects | Android Studio 2026.1.1; no JetBrains IDE itself |
| Unity Hub | Project list, default project folder | 4.0.4 |
| Blender | Recent files, bookmarked and recent folders | 4.2 to 5.3 |
| OBS Studio | Images, media, playlists, filters and scripts in scenes, recording folders | 32.1.2 |
| JSON, YAML, TOML, INI, XML, M3U | Any value that is a complete path. Reports only, until you allow repairs | n/a |

More applications can be added with [adapter files](docs/ADAPTERS.md), which are data and cannot run code.

## How it decides

A name alone is never enough. PathRescue compares facts such as the Windows file id, recorded moves, content, size, times, folder contents and the Git remote, and shows which ones match and which contradict.

| Level | Meaning |
| --- | --- |
| Verified | Identity is proven by a file id, a recorded move or identical content |
| Strong | Several independent facts agree and none disagrees |
| Possible | Some facts agree; check it yourself |
| Weak | Little more than a similar name |

These are rules, not probabilities. Only verified, unambiguous matches can be approved in bulk.

## Safety

- Nothing is written before you confirm a plan that lists every old and new value.
- Files are backed up first, checked again right before writing, replaced atomically and verified afterwards. Text files change only in the bytes of the path itself.
- If anything fails, the files of that repair are restored. A repair interrupted by a crash or power loss is detected at the next start.
- Files in use are never forced, and applications that could overwrite a repair must be closed first.

Windows cannot change several files in one indivisible step. For a moment during a repair, some files are new and some are old. The [security and data integrity audit](docs/SECURITY-AUDIT.md) describes what is guaranteed and what is not.

## Known limitations

- A move to another drive is a copy and a delete. The copy gets a new identity, so PathRescue infers such moves unless it remembered the content. For a folder it remembers a few files, which makes a match strong but not proven.
- Files outside the indexed folders cannot be found.
- Text inside conversations is never rewritten. Old paths mentioned in a session stay as they were.
- Data of the Codex desktop application is not touched; only the CLI is supported.
- Read-only files, files with several hard links and links themselves are not edited. Shared Start menu shortcuts need administrator rights, which PathRescue does not ask for.
- Claude Code shortens session folder names for very long paths. PathRescue does not repair to paths that long.
- Applications change their data formats. PathRescue refuses layouts it does not recognise.

## Performance

Indexing 100,000 files took 0.8 seconds and checking them again 0.1 seconds on a desktop PC with a warm file cache. A million files took 65 seconds and 1.1 seconds on a small virtual machine, with at most 82 MB of memory. The application's own process uses about 6 MB of memory, and WebView2 brings the total to about 195 MB. The optional background process needs about 2 MB. Methods and full results are in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

## Command line

```powershell
pathrescue-cli index D:\Projects
pathrescue-cli check
pathrescue-cli repair --adapter claude-code --old D:\Projects\app --new D:\Archive\app
```

`repair` only shows the plan unless you add `--yes`.

## Build

You need Rust 1.89 or later, Node.js 22.18 or later and the Visual Studio C++ build tools.

```powershell
cd apps/desktop
npm ci
npx tauri build
```

[CONTRIBUTING.md](CONTRIBUTING.md) explains tests and development. See also the [architecture](ARCHITECTURE.md), the [research behind it](docs/RESEARCH.md), the [roadmap](ROADMAP.md) and the [changelog](CHANGELOG.md).

## License

[MIT](LICENSE). The licenses of the components inside the program are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt), which is also part of every download.

PathRescue is an independent project. It is not affiliated with Anthropic, OpenAI, Microsoft or the makers of the other applications.
