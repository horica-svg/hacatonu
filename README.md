# LaptopCare

LaptopCare is a small Windows command-line tool that checks the health of a
company laptop and helps employees keep it fast, without needing technical
knowledge. It is meant to reduce "my laptop is slow" tickets to IT.

Target devices: Windows 10 and 11 on HP ProBook, EliteBook and ZBook
(G8–G11). So far it has been run on one HP EliteBook 6 G1i with Windows 11
only. On any model, anything it cannot measure is shown as *necunoscut*
(unknown) and the tool carries on.

All messages shown to employees are in Romanian.

## What it does

| Command | What it does |
|---|---|
| `laptopcare check` | Checks RAM, free disk space, disk health, battery wear, uptime, pending Windows updates, startup programs, recent blue screens and system errors, and temperature, and explains in plain Romanian what to do. |
| `laptopcare cleanup` | Looks for temporary files that can be removed and shows how much space they take. **Changes nothing** (simulation). |
| `laptopcare cleanup --apply` | Moves only the files marked *sigur* (safe) to the **Recycle Bin**, after you type `DA`. |
| `laptopcare remind` | Shows a notification asking for a restart when one is needed. Never restarts by itself. |

## Desktop app for employees

`laptopcare-app.exe` is a simple window (Romanian) with three big steps:
**Verifică laptopul**, **Eliberează spațiu** and **Repornire**. It runs exactly
the same checks and safety rules as the command line: results are shown as
cards (OK / Info / Atenție / Critic, always with a symbol and text, never
colour alone), technical details are folded under *Detalii pentru IT*, and
moving files to the Recycle Bin requires typing `DA` in a confirmation
dialog. The word is checked again in Rust before anything is moved, and only
the scan the user saw is applied, once, within 15 minutes.

Accessibility: large text (zoom with Ctrl and +), full keyboard use with a
visible focus outline, status messages announced to screen readers, buttons
and the confirmation field exposed through Windows UI Automation (verified
with UI Automation on Windows 11), high-contrast mode support.

It uses Tauri 2 with WebView2, which ships with Windows 11 and with Edge on
Windows 10. The page is plain HTML/CSS/JavaScript in `gui/ui/` (no npm, no
framework) and is embedded in the executable.

```powershell
cargo build --release -p laptopcare-gui   # -> target\release\laptopcare-app.exe
```

## Privacy / Confidențialitate

### Ce date colectează LaptopCare

LaptopCare citește doar informații tehnice despre laptop, local, pe laptop:

- producătorul și modelul laptopului;
- versiunea Windows, numele procesorului, memoria RAM totală și folosită;
- de cât timp este pornit laptopul și ora ultimei porniri;
- dacă Windows așteaptă o repornire pentru actualizări;
- spațiul total și liber pe fiecare unitate de stocare;
- starea de sănătate raportată de Windows pentru fiecare disc;
- capacitatea inițială și capacitatea actuală a bateriei (din `powercfg /batteryreport`);
- numele și consumul de memorie/procesor ale celor mai active 5 programe;
- lista programelor care pornesc automat (nume și comandă de pornire);
- din jurnalul de sistem Windows (System), pe ultimele 30 de zile, doar
  **numărul** de: blue screen-uri, opriri neașteptate, încetiniri ale
  procesorului, erori hardware și erori de disc, plus data și codul de eroare
  ale ultimului blue screen. Textul evenimentelor nu este citit;
- temperatura curentă a zonelor termice ale laptopului;
- pentru curățare: doar **numele, calea, extensia, mărimea și data modificării**
  fișierelor din folderele temporare permise.

### Ce nu face niciodată

- **Nu citește conținutul niciunui fișier.** Folosește doar informațiile din
  lista de fișiere (nume, mărime, dată).
- **Nu șterge definitiv nimic.** Fișierele sunt mutate în Coșul de reciclare
  și pot fi recuperate oricând de acolo.
- **Nu șterge nimic fără confirmarea ta** (`--apply` și scrierea cuvântului `DA`).
- **Nu atinge** folderele Documente, Desktop, Descărcări (Downloads) sau
  OneDrive. Le poate doar lista, dacă tu ceri explicit cu `--path`.
- Nu înregistrează tastele apăsate, nu face capturi de ecran, nu citește
  istoricul browserului, e-mailurile sau documentele tale.
- Nu urmează scurtături, legături simbolice sau junction-uri.
- Nu repornește niciodată laptopul singur; doar îți amintește.
- **Nu trimite nimic pe internet.** Toate datele rămân pe laptop. Un raport
  JSON se creează doar dacă îl ceri cu `--json`, în fișierul ales de tine.

### Fișiere create de LaptopCare

Toate în `%LOCALAPPDATA%\LaptopCare\`:

| Fișier | Conținut |
|---|---|
| `battery-report.xml` | Raportul generat de `powercfg`; rescris la fiecare verificare. |
| `cleanup-log.jsonl` | Pentru fiecare fișier mutat sau sărit: data, calea, mărimea, scorul, rezultatul. |
| `reminder-state.json` | Ora următorului memento de repornire. |

## Installation

Build (requires the Rust toolchain, `x86_64-pc-windows-msvc`):

```powershell
cargo build --release
```

Copy to the laptop, e.g. `C:\Program Files\LaptopCare\`:

- `target\release\laptopcare.exe` — the command-line tool;
- `target\release\laptopcare-remind.exe` — windowless reminder for Task Scheduler;
- `target\release\laptopcare-app.exe` — desktop app for employees (build with `cargo build --release --workspace`);
- optionally `config.toml` (start from `config.example.toml`).

Optionally add the folder to `PATH` so employees can type `laptopcare`.
No administrator rights are needed to run it.

## Usage

### `laptopcare check`

```powershell
laptopcare check
laptopcare check --json C:\Temp\laptop-report.json
```

Prints a Romanian summary and a list of findings, each with a severity
(`OK`, `INFO`, `ATENȚIE`, `CRITIC`), an explanation and a suggested action.

| Rule | Severity |
|---|---|
| RAM used above 85 % (names the application using the most memory) | warning |
| Free space below 10 % / below 5 % on a fixed drive | warning / critical |
| Running for more than 7 days without a restart, or Windows update waiting for a restart | warning |
| More than 5 enabled startup programs (programs disabled in Task Manager are not counted) | info |
| Disk reported as failing or predicted to fail | critical |
| Battery wear above 40 % | info |
| Blue screens in the last 30 days: 1 or more / 3 or more (shows date and stop code of the last one) | warning / critical |
| 3 or more unexpected shutdowns in the last 30 days (Kernel-Power 41) | warning |
| Hardware errors (WHEA) or disk / file-system errors in the last 30 days | warning |
| CPU slowed down by firmware in the last 30 days (Kernel-Processor-Power 37, usually heat or a weak charger) | info |
| Hottest thermal zone at 95 °C or more, or the laptop slowing itself down to cool right now | warning |

Temperature is a snapshot taken during the check. Modern laptop CPUs reach
about 90 °C under moderate load without any problem (observed on the test
laptop at ~30 % CPU), so the default threshold is 95 °C. The laptop actively
throttling itself is reported regardless of the threshold.
Event log counts and temperatures need no administrator rights.

`--json` writes every measurement and finding (machine-readable, for IT).
Unknown values are `null` in JSON.

### `laptopcare cleanup`

```powershell
laptopcare cleanup                       # simulation: shows what could be removed
laptopcare cleanup --all                 # show every file, not only the 30 largest
laptopcare cleanup --json C:\Temp\plan.json
laptopcare cleanup --path D:\Proiecte    # also list this folder (never cleaned)
laptopcare cleanup --apply               # move "safe" files to the Recycle Bin; asks you to type DA
laptopcare cleanup --apply --yes         # same, without asking (for IT scripts)
```

Only these locations are ever cleaned (the list is built in and cannot be
changed by configuration):

- `%TEMP%`
- `C:\Windows\Temp`
- browser caches under `%LOCALAPPDATA%` (Chrome, Edge, Brave: `Cache`,
  `Code Cache`, `GPUCache` of each profile; Firefox: `cache2`)
- `C:\Windows\SoftwareDistribution\Download`
- `%LOCALAPPDATA%\CrashDumps`

Each file gets a safety score:

| Signal | Points |
|---|---|
| In one of the locations above | +40 |
| Temporary-file extension (`.tmp .log .etl .cache .dmp`) | +20 |
| Last modified more than 90 days ago | +15 |
| Name looks generated (Shannon entropy of the name above 3.5 bits/character) | +10 |
| Document, archive, mailbox, password vault or database extension (`.docx .xlsx .pdf .pptx .pst .kdbx .psd .zip` and similar) | excluded completely |
| Open in another program | skipped |

75–100 is *sigur* (safe), 50–74 *de verificat* (review), below 50 *păstrat*
(keep). **Only safe files are ever moved.** With the default weights a file
is safe when it is in one of the locations above, has a temporary-file
extension and has not been modified for more than 90 days (40 + 20 + 15 = 75).
Weights and thresholds can be tuned in `config.toml`.

Before each file is moved, LaptopCare checks again that it is inside an
allowed location and outside Documents/Desktop/Downloads/OneDrive (their real
locations are read from Windows, so redirection into OneDrive is covered),
that it is still a regular file with the same size and date, and that no
program has it open. If the Recycle Bin is turned off, nothing is moved.
Files larger than half the Recycle Bin capacity are skipped (Windows would
delete them permanently instead of recycling them), and a single run moves at
most half the capacity in total. If the Recycle Bin is already nearly full,
Windows may still make room by emptying its oldest items, as it always does;
empty or check the Recycle Bin first if that matters.

Exit codes: `0` success, `1` error (nothing moved), `2` some files could not be moved.

### `laptopcare remind`

```powershell
laptopcare remind            # show the reminder if a restart is due
laptopcare remind --snooze   # postpone the next reminder by 2 hours
laptopcare remind --test     # show the notification now, to check it works
```

A restart is due when the laptop has run for more than 7 days or Windows is
waiting for a restart. After a reminder, the next one comes after 4 hours
(configurable). The message says *Repornește* (restart) on purpose: with
Windows Fast Startup, *Shut down* does not clear memory or finish updates.

### Configuration

Global option `--config <file>`; otherwise `config.toml` next to
`laptopcare.exe`; otherwise built-in defaults. See `config.example.toml` for
every setting with its default. If the `config.toml` next to the executable is
invalid, LaptopCare warns and uses the defaults (an explicitly passed
`--config` file must be valid).

## Task Scheduler setup (reboot reminder)

`laptopcare remind` shows a Windows notification
(„Repornește laptopul pentru a aplica actualizările și a elibera memoria.”)
when the laptop has been running for more than 7 days or Windows is waiting
for a restart. It never restarts the computer by itself.

For scheduled use, register **`laptopcare-remind.exe`**, not `laptopcare.exe`:
it runs the same check but is a windowless program, so no black console
window flashes on the employee's screen every 4 hours.

### All users of the laptop (IT deployment, administrator PowerShell)

Runs at every logon and then every 4 hours, in the session of whoever is
logged on, with normal (non-administrator) rights:

```powershell
$exe = 'C:\Program Files\LaptopCare\laptopcare-remind.exe'
$action = New-ScheduledTaskAction -Execute $exe
$trigger = New-ScheduledTaskTrigger -AtLogOn
$trigger.Repetition = (New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Hours 4)).Repetition
$principal = New-ScheduledTaskPrincipal -GroupId 'S-1-5-32-545' -RunLevel Limited
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -ExecutionTimeLimit (New-TimeSpan -Minutes 5) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName 'LaptopCare Reminder' -TaskPath '\LaptopCare\' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Description 'Amintește repornirea laptopului. Nu repornește niciodată singur.'
```

`S-1-5-32-545` is the built-in *Users* group, written as a SID so the command
also works on Windows installed in Romanian (where the group is called
*Utilizatori*).

### Only the current user (no administrator rights needed)

```powershell
$exe = 'C:\Program Files\LaptopCare\laptopcare-remind.exe'
$me = "$env:USERDOMAIN\$env:USERNAME"
$action = New-ScheduledTaskAction -Execute $exe
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $me
$trigger.Repetition = (New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Hours 4)).Repetition
$principal = New-ScheduledTaskPrincipal -UserId $me -LogonType Interactive -RunLevel Limited
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -ExecutionTimeLimit (New-TimeSpan -Minutes 5) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName 'LaptopCare Reminder' -Action $action -Trigger $trigger -Principal $principal -Settings $settings
```

### Snooze shortcut for employees

The notification cannot carry a button, so give employees a Start menu
shortcut that postpones the next reminder by 2 hours (no console window):

```powershell
$exe = 'C:\Program Files\LaptopCare\laptopcare-remind.exe'
$lnk = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\LaptopCare - Amână mementoul.lnk")
$lnk.TargetPath = $exe
$lnk.Arguments = '--snooze'
$lnk.Save()
```

### Check, test and remove

```powershell
laptopcare remind --test                       # show the notification now
Start-ScheduledTask -TaskPath '\LaptopCare\' -TaskName 'LaptopCare Reminder'
Get-ScheduledTaskInfo -TaskPath '\LaptopCare\' -TaskName 'LaptopCare Reminder'
Unregister-ScheduledTask -TaskPath '\LaptopCare\' -TaskName 'LaptopCare Reminder' -Confirm:$false
```

(For the per-user variant, omit `-TaskPath '\LaptopCare\'`.)

## Development

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --test recycle_bin -- --ignored   # optional: uses the real Recycle Bin with a test file, then restores it
```

Windows-specific code is behind `#[cfg(windows)]`, so the crate also
type-checks on other platforms (`cargo check --target x86_64-unknown-linux-gnu`).
See `PLAN.md` for the design and the safety rules.
