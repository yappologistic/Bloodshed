# windows-installer.ps1 -Setup setup.exe -Out FOLDER: installs for this user, uses the app, updates in
# place while it runs, uninstalls, and checks that nothing is left.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Out, [string]$Version = '1.0.0')
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$folder = "$env:LOCALAPPDATA\Programs\Bloodshed"
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Bloodshed.lnk"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Bloodshed'
$id = 'io.github.yappologistic.Bloodshed'
function Check($What, $Ok) { if (-not $Ok) { throw "not true: $What" }; Write-Host "ok: $What" }
function Run($File, $Words) { $p = Start-Process $File $Words -PassThru; $null = $p.Handle; if (-not $p.WaitForExit(120000)) { throw "$File did not finish" }; $p.ExitCode }
function Login { (Get-ItemProperty $run -ErrorAction SilentlyContinue).PSObject.Properties[$id] }

Check 'setup finishes' ((Run $Setup '/S') -eq 0)
foreach ($file in 'bloodshed.exe', 'bloodshed_engine.dll', 'Uninstall.exe', 'LICENSE.txt', 'THIRD_PARTY_LICENSES.txt') { Check "$file is there" (Test-Path "$folder\$file") }
Check 'the Start Menu has it' (Test-Path $menu)
Check 'Windows lists the version' ((Get-ItemProperty $entry).DisplayVersion -eq $Version)
Check 'it does not start at login unless asked' ($null -eq (Login))

& "$PSScriptRoot\windows.ps1" -App "$folder\bloodshed.exe" -Out $Out -Version $Version

$process = Start-Process "$folder\bloodshed.exe" -PassThru
Start-Sleep 5
Check 'an update over a running copy finishes' ((Run $Setup '/S /LOGIN') -eq 0)
Check 'the running copy was asked to quit' ($process.WaitForExit(1000))
Check 'an update does not switch start at login on' ($null -eq (Login))
# What the app's own switch writes.
$atLogin = "`"$folder\bloodshed.exe`" --background"
if (-not (Test-Path $run)) { $null = New-Item $run }
Set-ItemProperty -Path $run -Name $id -Value $atLogin
Check 'another update finishes' ((Run $Setup '/S') -eq 0)
Check 'an update keeps start at login as it was' ((Login).Value -eq $atLogin)

# The uninstaller copies itself elsewhere and returns at once, unless told where it lives.
function Uninstall { Check 'uninstall finishes' ((Run "$folder\Uninstall.exe" "/S /PURGE _?=$folder") -eq 0); Remove-Item "$folder\Uninstall.exe", $folder -ErrorAction SilentlyContinue }
Uninstall
Check 'a first install finishes' ((Run $Setup '/S /LOGIN') -eq 0)
Check 'start at login is on when asked, out of sight' ((Login).Value -eq $atLogin)
Uninstall
foreach ($path in $folder, $menu, $entry, "HKCU:\Software\Classes\AppUserModelId\$id", "$env:LOCALAPPDATA\Bloodshed", "$env:APPDATA\Bloodshed") { Check "$path is gone" (-not (Test-Path $path)) }
Check 'start at login is gone' ($null -eq (Login))
