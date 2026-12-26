# Releasing

1. Set the version in `apps/desktop/package.json`, `Cargo.toml` and `crates/cli/Cargo.toml`, and describe it in `CHANGELOG.md`.
2. After changing dependencies, run `python scripts/third-party-licenses.py`.
3. Push, wait for CI, and start the **Release** workflow by hand. That is a rehearsal: it builds, installs, starts and uninstalls everything without publishing.
4. Push a tag such as `v0.2.0`. The same workflow then publishes.
5. For winget, run `scripts/winget.ps1`. It writes manifests for the published version to `target/winget` and validates them. Submit the folder as a pull request to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs); the first one requires accepting Microsoft's contributor agreement.
