# Notes for coding agents

- `crates/core` holds all logic, `crates/cli` and `apps/desktop/src-tauri` are thin front ends, `apps/desktop/src` is the React interface. Read [ARCHITECTURE.md](ARCHITECTURE.md) first.
- **Never run PathRescue repairs, tests or experiments against the real user profile.** Use `Env::at(<temp dir>)`, `PATHRESCUE_HOME`, or `--home` with `--data-dir`.
- Only `crates/core/src/repair.rs` may write to files of other applications. Adapters return `Op`s.
- Do not guess data formats. Verify them against the installed application and write down what you found in `docs/RESEARCH.md`.
- The web view gets no file system, shell or network permission. New backend functions are added to `build.rs`, `main.rs` and `capabilities/main.json`, and take ids rather than operations.
- Every interface text needs English and Turkish in `apps/desktop/src/i18n.ts`.
- Before you finish: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p pathrescue-core`, and in `apps/desktop` `npm test`, `npx tauri build --debug --no-bundle`, `npm run e2e`.
- `PATHRESCUE_TEST_CRASH`, `PATHRESCUE_TEST_PROCESSES` and the explicit handling of `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` work in debug builds only. Keep it that way.
- Benchmarks and screenshots in the docs come from real runs (`crates/core/examples/bench.rs`, `apps/desktop/e2e`). Do not edit numbers by hand.
