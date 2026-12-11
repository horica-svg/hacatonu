# LaptopCare

## Reboot reminder with Windows Task Scheduler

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
