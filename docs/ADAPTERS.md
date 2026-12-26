# Adapters

An adapter tells PathRescue where an application keeps paths. There are two kinds.

## Adapter files

An adapter file is a TOML document. It describes files and values, and cannot run code. Put it in `%LOCALAPPDATA%\PathRescue Data\adapters` (or `data\adapters` beside the portable version), choose **Reload** under **Applications & adapters**, and switch it on.

[`windows-terminal.toml`](../examples/adapters/windows-terminal.toml) is a complete example.

```toml
schema = 1
id = "my-app"                    # a-z, 0-9 and "-"
name = "My App"
verified_with = "3.2.1"          # the version you checked the layout with
processes = ["MyApp.exe"]        # must be closed before a repair

[[files]]
path = "${APPDATA}/My App/settings.json"
format = "json"                  # json, jsonl, yaml, toml, ini, xml or lines (one path per line)
repair = true                    # false or missing: only report

  [[files.values]]
  select = "/recent/*/folder"
  kind = "dir"                   # any (default), file or dir
  category = "project"           # config (default), project or recent
```

If the application writes a variable instead of the profile folder, add for example `home = "$USER_HOME$"` at the top level. PathRescue then reads and writes such values correctly.

**Paths** start with `${APPDATA}`, `${LOCALAPPDATA}` or `${USERPROFILE}`. `*` matches within one folder level.

**Selectors** address values from the root of the document, separated by `/`. `*` stands for one level and `**` for any number. A trailing `#key` selects a key instead of its value. In keys, write `~1` for `/` and `~0` for `~`.

PathRescue changes a value only if the whole value is an absolute path or a `file:` address. Command lines and sentences that contain a path are left alone.

### What adapter files cannot do

- Run programs or scripts, or access the network
- Leave the three base folders, use `..`, or follow links
- Read places that usually hold secrets, such as `.ssh`, `.aws`, credential stores, browser cookies, `auth.json` or `.env`, not even through a wildcard
- Change anything without a preview, your approval, a backup and verification

They still see the files they name, so read an adapter file before you switch it on.

## Built-in adapters

Android Studio, Unity Hub, Blender and OBS Studio are adapter files that ship with the program, in [`crates/core/adapters`](../crates/core/adapters). They need no switching on. If editing values is enough for an application, a file there plus a test and an entry in [RESEARCH.md](RESEARCH.md) is all it takes.

Applications that need more than editing values, such as renaming session folders or updating a database, get an adapter in Rust. It implements `Adapter` in [`crates/core/src/adapters/mod.rs`](../crates/core/src/adapters/mod.rs):

| Method | Task |
| --- | --- |
| `info` | Name, capability, verified version, programs that must be closed |
| `detect` | Whether the application is present, and where |
| `collect` | All references, with hints such as the Git remote, plus files that could not be read |
| `propose` | Operations for approved relocations. Must not change anything |

`shortcuts.rs` is the simplest one and `claude.rs` a complete one. Requirements for a new adapter:

1. The format was checked against a real, current version, and the findings are in [RESEARCH.md](RESEARCH.md).
2. Unknown layouts are reported as a problem and not touched.
3. Tests cover finding, repairing and restoring on a synthetic profile, and values that must stay unchanged.
