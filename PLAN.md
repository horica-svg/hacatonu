# LaptopCare — Plan

LaptopCare is a Windows-only Rust CLI that checks the health of company laptops
(HP ProBook / EliteBook / ZBook, G8–G11, Windows 10/11) and helps non-technical
employees keep them fast. Goal: fewer "my laptop is slow" tickets to IT.

## Commands

| Command | What it does |
|---|---|
| `laptopcare check [--json <file>]` | Collects diagnostics, applies rules, prints a Romanian summary; optional full JSON report. |
| `laptopcare cleanup [--path <dir>]...` | Dry-run (default). Scans allowlisted locations, scores every file, prints a table sorted by size and totals per category. |
| `laptopcare cleanup --apply [--yes]` | Moves only "safe" items to the Recycle Bin after the user types `DA` (or passes `--yes`). Writes a log. |
| `laptopcare remind [--snooze]` | Shows a reboot reminder notification when due; `--snooze` postpones by 2 hours. Never restarts. |

Global option: `--config <file>` (otherwise `config.toml` next to the executable, otherwise built-in defaults).

## Phases and branches

Each phase is a branch stacked on the previous one (each PR targets the previous
branch, or `main` once that one is merged):

1. `feature/diagnostics` — scaffold, config, monitors, rules, report, `check`.
2. `feature/cleanup` — entropy, scanner, scoring, actions, `cleanup`.
3. `feature/reminder` — reminder state, notifications, `remind`.
4. `feature/tests-docs` — remaining unit tests, integration test, README.

`cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test` must pass before each PR.

## Architecture

Library crate (`src/lib.rs`) + thin binary (`src/main.rs`), so integration tests
can call the cleanup pipeline directly. Module layout follows the brief:
`cli`, `config`, `monitor/{system,disk,battery,processes,startup,updates}`,
`rules`, `cleanup/{scanner,scoring,actions}`, `entropy`, `reminder`, `report`.
Added after phase 4: `monitor/events.rs` (blue screens, unexpected
shutdowns, firmware throttling, WHEA and disk errors from the System event
log; counts, last date and stop code only) and `monitor/thermal.rs`
(ACPI thermal zones via performance counters, readable without admin).
Desktop app: `gui/` (workspace member `laptopcare-gui`, binary
`laptopcare-app`), Tauri 2 with a plain HTML/CSS/JS page in `gui/ui/`. Thin
commands over the library; testable view logic in `gui/src/views.rs`.
Extra internal helpers: `monitor/powershell.rs` (run PowerShell with timeout,
no window), `paths.rs` (AppData locations, allowlist and safety guard).
A second binary, `src/bin/laptopcare-remind.rs`, is a windowless (GUI
subsystem) build of `remind` for Task Scheduler, so no console window flashes.

Every measurement is an `Option`/`"unknown"`-able value: a missing sensor, a
failed PowerShell call or an unsupported query is reported as "necunoscut"
(unknown) and never aborts the run. All Windows-only code is behind
`#[cfg(windows)]` with non-Windows stubs returning unknown, so tests compile anywhere.

## Safety design (hard rules → implementation)

1. **No permanent deletion.** The only removal path is `trash::delete` in
   `cleanup/actions.rs`. No `std::fs::remove_*` anywhere in cleanup code.
   Before applying, the Recycle Bin registry settings are checked; if the bin is
   disabled (`NukeOnDelete` or the `NoRecycleFiles` policy), apply is refused.
   Files larger than half the smallest configured Recycle Bin capacity are
   skipped (Windows would otherwise permanently delete files that do not fit),
   and one run moves at most that much in total. Residual risk: a bin that is
   already nearly full evicts its own oldest items.
2. **Dry-run by default.** Deletion requires `--apply` AND (typing exactly `DA`
   or `--yes`). With `--apply` and no interactive terminal and no `--yes`, abort.
3. **Allowlist only.** The allowlist is hard-coded (not configurable):
   `%TEMP%`, `C:\Windows\Temp`, browser caches under `%LOCALAPPDATA%`
   (Chrome / Edge / Brave profile `Cache`, `Code Cache`, `GPUCache`; Firefox
   `cache2`), `C:\Windows\SoftwareDistribution\Download`, `%LOCALAPPDATA%\CrashDumps`.
   A guard (`paths::is_deletable`) rejects any path outside the allowlist, any path
   with `..`, and any path inside Documents, Desktop, Downloads or OneDrive
   (even if an environment variable was redirected there). The guard is
   re-checked immediately before every single move to the Recycle Bin.
   `--path` folders are scanned and listed, but their items are never deletion
   candidates.
4. **Metadata only.** The scanner reads path, name, extension, size and
   modified time from directory listings. File contents are never opened for
   reading. The lock check opens a handle with `DELETE` access only (no read
   access) and exclusive sharing, then closes it immediately.
5. **No user content collection.** No keystrokes, screenshots, browsing history
   or document contents. Process names, startup item names and disk/battery
   figures only.
6. **Last-modified time** is used, never last-access.
7. **No symlinks/junctions.** `walkdir` with `follow_links(false)` plus an explicit
   `FILE_ATTRIBUTE_REPARSE_POINT` check on every entry; reparse points
   (symlinks, junctions, OneDrive placeholders) are skipped and never descended.

## Scoring (configurable weights in `config.toml`)

| Signal | Default |
|---|---|
| In a known cache/temp location | +40 |
| Temp-like extension (`.tmp .log .etl .cache .dmp`) | +20 |
| Modified > 90 days ago | +15 |
| Generated-looking name (Shannon entropy of stem > 3.5 bits/char) | +10 |
| User document / archive / database extension (`.docx .xlsx .pdf .pptx .pst .kdbx .psd .zip`) | excluded completely |
| Locked by another process | skipped |

Classes: 75–100 safe, 50–74 review, < 50 keep. Only "safe" is deleted.
Config may **add** excluded extensions but cannot remove the built-in ones.

**Note on defaults:** the brief started with `safe_min = 80`, but the maximum
score is 40+20+15+10 = 85 and a real dry run found 0 safe files, so the owner
lowered `safe_min` to 75: a file in an allowlisted folder with a temp-like
extension, unmodified for more than 90 days, is safe.

## Assumptions

- Runs as the logged-in user (not admin). Admin-only queries (e.g.
  `Get-StorageReliabilityCounter`, some files in `C:\Windows\Temp`) degrade to
  "unknown" / "no access".
- Battery report is written by `powercfg` to `%LOCALAPPDATA%\LaptopCare\battery-report.xml`
  and overwritten on each run (we never delete it); only `DesignCapacity` and
  `FullChargeCapacity` are parsed (simple tag extraction, no XML crate).
- Pending reboot: `WindowsUpdate\Auto Update\RebootRequired` (as specified),
  plus `Component Based Servicing\RebootPending` as a second common signal.
- Startup items: HKCU/HKLM `Run` (+ `WOW6432Node` on HKLM) and the user
  Startup folder; items disabled in Task Manager (`StartupApproved`) are shown
  but not counted towards the "more than 5" rule.
- State, logs and battery report live in `%LOCALAPPDATA%\LaptopCare\`.
- User-facing text in Romanian; code, comments, commits in English.
- Fast Startup means "Shut down" does not reset uptime; messages say
  "Repornește" (restart), never "Oprește".

## Crates

| Crate | Why |
|---|---|
| `clap` (derive) | Command-line parsing. |
| `sysinfo` | OS, CPU, RAM, uptime, disks, processes without unsafe code. |
| `serde`, `serde_json` | JSON report, PowerShell JSON parsing, state/log files. |
| `toml` | Parse `config.toml`. |
| `chrono` | Timestamps and date math for reminders, logs and file age. |
| `walkdir` | Recursive directory walk with symlink-following disabled. |
| `trash` | Move files to the Recycle Bin (never permanent delete). |
| `winreg` (Windows only) | Read Run keys, reboot flags, Recycle Bin settings. |
| `notify-rust` (Windows only) | Windows toast notifications for reminders. |
| `anyhow` | Error propagation in the binary and I/O paths. |
| `tempfile` (dev only) | Temporary folders in tests. |

`thiserror` is not used: `anyhow` is sufficient for a CLI and keeps
dependencies minimal.
