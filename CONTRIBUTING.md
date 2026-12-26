# Contributing

Bug reports, adapters, translations and fixes are welcome. For larger changes, open an issue first so we can agree on the approach.

## Set up

You need Windows 10/11, Rust 1.89 or later, Node.js 22.18 or later and the Visual Studio C++ build tools.

```powershell
cd apps/desktop
npm ci
npx tauri dev
```

To try things without touching your own profile, point the app at another folder. All application data is then read from there, and PathRescue keeps its own data there too:

```powershell
$env:PATHRESCUE_HOME = "C:\some\empty\folder"
```

## Test

| What | Command |
| --- | --- |
| Core | `cargo test -p pathrescue-core` |
| More random cases | `$env:PROPTEST_CASES = 2000; cargo test -p pathrescue-core --test fuzz` |
| Interface units | `npm test` in `apps/desktop` |
| Real window, end to end | `npx tauri build --debug --no-bundle; npm run e2e` in `apps/desktop` |
| Installed Claude Code and Codex CLIs, on a throw-away profile | `cargo test -p pathrescue-core --test real_apps -- --ignored` |
| Moves between drives | see `crates/core/tests/volumes.rs`; CI creates the drives |
| Lints | `cargo fmt --all --check; cargo clippy --workspace --all-targets -- -D warnings` |

**Never test on real user data.** Use temporary folders and synthetic content, as the existing tests do. Do not commit fixtures copied from your own profile: session logs contain private conversations.

## Rules that protect users

- Adapters only *propose* operations. Only `repair::Engine` writes to files that belong to other applications.
- Do not add an adapter or extend one without checking the format against a real, current version of the application. Record the version in `verified_with` and the findings in `docs/RESEARCH.md`.
- When a layout is not recognised, report it and leave it alone.
- A wrong repair is worse than none. Changes to scoring need a test that shows a wrong candidate is not promoted.
- Code that writes needs a test for failure and for interruption.

## Style

Commit messages use the imperative and explain why when that is not obvious. Texts in the interface live in `apps/desktop/src/i18n.ts`, in English and Turkish; a test checks that both have the same placeholders.

By contributing you agree that your work is licensed under the [MIT license](LICENSE).

After changing dependencies, run `python scripts/third-party-licenses.py`. Publishing a version is described in [docs/RELEASING.md](docs/RELEASING.md).
