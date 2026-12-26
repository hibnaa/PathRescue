# Benchmarks

All numbers come from the programs named here and were not edited. Your results depend on the disk, the antivirus software and the state of the file cache.

## Core

`cargo run --release --example bench -p pathrescue-core -- <files>` creates small synthetic files, 20 per folder, and measures the operations below. Every tenth file is called `README.md` or `index.txt`, so many share a name. The files were just created and are in the **file cache**; the first index after a restart takes longer, depending on the disk.

<!-- core -->
|  | Desktop PC | GitHub runner |
| --- | --- | --- |
| Files and folders | 105,203 | 1,052,021 |
| First index | 829 ms | 65.17 s |
| Scan again, nothing changed | 109 ms | 1.05 s |
| Scan again, reading every folder | 483 ms | 3.86 s |
| Ask the change journal 100 times, nothing changed | 23 ms | 25 ms |
| Recover 100 moved folders | 263 ms | 43 ms |
| Look up 1,000 paths in the database | 94 ms | 56 ms |
| Find new locations for 1,000 broken links | 599 ms | 310 ms |
| Repair 200 session logs of 1 MB | 6.71 s | 7.35 s |
| Restore them | 2.61 s | 3.64 s |
| Read / written during the first index | 15 / 30 MB | 450 / 300 MB |
| Peak memory while indexing and searching | 30 MB | 82 MB |
| Database | 15 MB | 149 MB |
<!-- /core -->

- *First index* on the runner: the processor was busy for 19 of the 65 seconds, the rest was waiting for its slow disk.
- *Broken links*: half of them point into folders that were moved, the other half to files that never existed. All links into moved folders were matched with proof.
- *Repair*: 1,000 values in each file, including backup, journal, verification and flushing to disk.
- *Read* and *written* are what the process transferred, not necessarily what reached the disk.

An early version needed 25 seconds for 1,000 links with only 10,000 files, because it opened every file with a matching name. It now ranks them in the index first and checks only the best on disk.

## Application

`node e2e/measure.ts <PathRescue.exe>` in `apps/desktop` starts the program on a synthetic profile with 10,000 indexed files. Measured with the published version 0.1.0 on the desktop PC below, on 27 December 2026.

| Measurement | Result |
| --- | --- |
| First start with a new profile, until content is visible | 0.71 s |
| Repeated start, median of 5 | 0.69 s |
| Idle CPU of the PathRescue process, share of one core, five windows of 6 s | 0% in all |
| … including WebView2 | 0–0.48%, mean 0.10% |
| Idle CPU of the PathRescue process while following moves every 5 s | 0–0.24%, mean 0.10% |
| … including WebView2 | 0.24–0.96%, mean 0.57% |
| Private memory of the PathRescue process | 6 MB |
| … including WebView2 | 193–196 MB |
| Installer size | 3.3 MB |

CPU time is counted in steps of 15.6 ms, so 0.26% is a single step. An earlier run of the same measurement gave the opposite order for the two WebView2 rows, so their difference is noise. "First start" does not mean a start right after booting Windows, which was not measured.

## Computers

- **Desktop PC**: AMD Ryzen 5 5600 (12 threads), 32 GB RAM, NTFS, Windows 11 build 26300, Microsoft Defender active
- **GitHub runner** (`windows-latest`, shared virtual machine): AMD EPYC 9V74, 4 logical processors, NTFS. [Workflow run](https://github.com/hibnaa/PathRescue/actions/runs/51998203604). A million files were created there and not on the desktop PC, because the NTFS file table never shrinks again.

## Background process

Release build of 0.2.0 on the desktop PC, following one folder tree with 87,715 entries for a minute, checking every 15 seconds, while nothing moved: 2 MB of private memory (13 MB working set), 0.09 s of processor time in 60 s, no child processes.
