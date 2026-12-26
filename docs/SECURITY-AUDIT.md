# Security and data integrity audit

A review by the developers of versions 0.1.0 and 0.2.0, not by an independent party.

## What a repair guarantees

| Claim | How it is ensured | Test |
| --- | --- | --- |
| Nothing changes without approval | Only `Engine::apply` writes; it accepts a plan by id from the last preview | `app.spec.ts`: preview and cancelled dialog leave files identical |
| Only approved values change | The new text is parsed again and compared with the original, value by value | `fuzz.rs`: damaged documents in seven formats |
| Restoring brings back the exact bytes | Copies are checked against the hash taken for the preview | `fuzz.rs`: random repairs; `repair.rs` |
| An interruption at any step can be undone | Every step is written to a journal and flushed before it happens | `repair.rs`: the process is killed at each step; `app.spec.ts`: restart and restore |
| Later changes are not overwritten | Before writing and restoring, files are compared with their recorded hashes | `repair.rs` |
| Permissions, attributes and times stay | `ReplaceFile`, and modification times of session logs are set again | `repair.rs` |
| Damaged backups are not used | The plan, each journal line and each copy have checksums | `fuzz.rs`: random damage |

## What it does not guarantee

- **No atomicity across files.** Between the first and the last file of a repair, an application could see a mixture. PathRescue therefore insists that the known programs are closed. It recognises them by the name of the executable, so a renamed one is missed.
- **A program that replaces a whole file** instead of writing to it could do so in the instant between the last check and the replacement, and lose its change. Ordinary writing is locked out from the check until the new file is in place.
- **Flushing depends on the hardware.** Drives that report data as written too early can lose the last steps in a power cut.
- Interruptions were tested by killing the process, not by cutting the power.

## Privacy

- PathRescue contains no code for network connections. The window's content policy blocks external addresses.
- The index, the settings and the backups are in `%LOCALAPPDATA%\PathRescue Data`, protected like the rest of the profile. Uninstalling does not remove them. **Backups contain copies of session logs** and stay until you delete them.
- The diagnostics report is built from counts, versions and codes. Error texts pass a filter that hides paths, addresses and e-mail addresses.

## Attack surface

- **Scanned content** is untrusted. Parsers have limits on size and depth and are tested with random input. Paths from files are never executed; "Show in Explorer" only selects an existing item, and paths with characters that could break out of the argument are rejected.
- **The web view** may listen to events, open the file dialog and call 18 commands. It has no access to files, the shell or the network. It refers to repairs by id and cannot supply operations.
- **Adapter files** are limited to three base folders and known formats. They are off until switched on, except those that ship with the program.
- **The background process** is off by default, has no web view and never repairs. Switching it on adds one value to the `Run` key of the current user; switching it off or uninstalling removes it. This and the applications you allow a repair for are the only things PathRescue changes outside its own folder.
- **Network paths** are not contacted unless you allow it, since merely touching one can send credentials to a server.
- **Privileges**: the application and the installer run as the current user.
- `PATHRESCUE_HOME` redirects the profile folder. Whoever can set it already controls the user's processes. The test hooks for crashes and process lists are not part of release builds.

## Findings

| Finding | Effect | Fix |
| --- | --- | --- |
| A damaged plan file made restoring panic; a flipped character could have changed a target path | Restore fails, or could address a wrong file | Checksums; damaged records are shown and never used |
| A wildcard in an adapter file could expand into a folder such as `.ssh` | Values from a sensitive folder could be read | The expanded path is checked, not just the pattern |
| XML and YAML had no limit on nesting | A hostile file could use up memory and time | Limited to 256 levels, like JSON |
| The bundled SQLite had a known vulnerability (RUSTSEC-2026-0459) | Medium severity | Updated |
| Setting a shortcut's target silently changed its working folder | Wrong working folder | Set and verified explicitly |
| Repeated scans of FAT and exFAT drives missed new files | Moves to USB drives were not found | Folders on these drives are always read |
| Backups were stored in the folder the program is installed to | Deleting that folder by hand would have deleted the backups | Separate folder; the release test checks that data survives uninstalling |
| A recently opened `.code-workspace` on a network share was opened without permission | Windows could send credentials to that server | Checked before opening; tested with a real share |
| The program ended without a message when the web view could not start (0.1.0) | Looks as if nothing happened | A message names the cause and the remedy |
| Doubled backslashes in INI files were rewritten as single ones (0.1.0) | A program that unescapes them, such as OBS, could read a wrong path | The spelling is kept |
| After a restore, the overview still showed the results of the repaired state | Misleading "no broken links" | Results are discarded |

## Dependencies

`cargo audit` and `npm audit` report no known vulnerabilities as of 27 December 2026. CI repeats both on every change and weekly. `scripts/third-party-licenses.py` lists the license of every shipped component and stops at one that has not been reviewed; CI checks that the list is current. GitHub Actions are pinned to commits, and only the release job has write access.

## Signing

Releases are not code signed. They carry SHA-256 checksums and a GitHub build provenance attestation.
