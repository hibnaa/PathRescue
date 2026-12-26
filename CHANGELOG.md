# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-27

First release.

- Finds references to missing files and folders in Claude Code, Codex CLI, Visual Studio Code, Windows shortcuts and JSON, YAML, TOML, INI and XML files.
- Suggests new locations with the evidence for and against each, based on file ids, recorded moves, content, times, folder contents and Git remotes.
- Repairs after approval, with a full preview, backups, automatic rollback on failure, recovery after a crash, and single or bulk restore.
- Follows moves through the Windows change journal without administrator rights, also for moves made while it was closed.
- Interface in English and Turkish, light and dark, fully usable with the keyboard.
- Adapter files for further applications, with Windows Terminal as an example.
- Command line tool with the same engine.
