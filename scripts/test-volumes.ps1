# Creates throw-away volumes V: (NTFS) and W: (exFAT) for tests/volumes.rs. Needs administrator
# rights and is meant for disposable CI machines only.
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This script is only meant for CI machines.' }
$commands = foreach ($v in @(@('V', 'ntfs'), @('W', 'exfat'))) {
    $file = Join-Path $env:RUNNER_TEMP "$($v[0]).vhdx"
    "create vdisk file=`"$file`" maximum=256 type=expandable"
    'attach vdisk'
    'create partition primary'
    "format fs=$($v[1]) quick"
    "assign letter=$($v[0])"
}
$script = Join-Path $env:RUNNER_TEMP 'volumes.txt'
$commands | Set-Content $script
diskpart /s $script
foreach ($d in 'V:\', 'W:\') { if (-not (Test-Path $d)) { throw "$d was not created" } }
