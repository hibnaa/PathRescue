# Security

## Reporting

Report vulnerabilities through [private vulnerability reporting](https://github.com/hibnaa/PathRescue/security/advisories/new), not in a public issue. Describe the version, the steps and the effect. Do not attach real session logs or settings, because they may contain private data.

This is a volunteer project without guaranteed response times. Fixes are released for the latest version only.

## In scope

- Changing or destroying files without approval, or outside the approved plan
- Losing data during a repair, a restore or a crash
- An adapter file that reads or changes something outside its permitted folders
- Content in scanned files or paths that leads to code execution
- Personal data leaving the computer or appearing in the diagnostics report

## Design

PathRescue runs with the rights of the current user, never asks for administrator rights and makes no network connections. The installer downloads the Microsoft WebView2 runtime if it is missing. See the [security and data integrity audit](docs/SECURITY-AUDIT.md).
