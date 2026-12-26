# Installs, starts, uses and uninstalls the packages in -Folder. Meant for disposable CI machines.
param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This script is only meant for CI machines.' }
$work = New-Item -ItemType Directory (Join-Path $env:RUNNER_TEMP "smoke-$(Get-Random)")

foreach ($line in Get-Content "$Folder/SHA256SUMS.txt") {
    $hash, $name = $line -split '\s+', 2
    if ((Get-FileHash "$Folder/$name").Hash -ne $hash) { throw "$name does not match its checksum" }
}

# A synthetic profile with a moved Claude Code project.
$home_ = Join-Path $work 'home'; $files = Join-Path $work 'files'
$old = Join-Path $files 'project'; $new = Join-Path $files 'archive\project'
New-Item -ItemType Directory "$old\src", "$files\archive" | Out-Null
1..5 | ForEach-Object { Set-Content "$old\src\$_.txt" "content $_" }
$encoded = $old -replace '[^A-Za-z0-9]', '-'
$session = "$home_\.claude\projects\$encoded\s1.jsonl"
New-Item -ItemType Directory (Split-Path $session) -Force | Out-Null
[IO.File]::WriteAllText($session, (@{ type = 'user'; cwd = $old; sessionId = 's1' } | ConvertTo-Json -Compress) + "`n")

function Test-Window([string]$exe) {
    $env:PATHRESCUE_HOME = $home_
    $p = Start-Process $exe -PassThru
    try {
        $until = (Get-Date).AddSeconds(40)
        do { Start-Sleep -Milliseconds 300; $p.Refresh() } until ($p.HasExited -or $p.MainWindowHandle -ne 0 -or (Get-Date) -gt $until)
        if ($p.HasExited) { throw "$exe exited with $($p.ExitCode)" }
        if ($p.MainWindowTitle -ne 'PathRescue') { throw "$exe shows no window" }
        Start-Sleep 3
        if (-not $p.Responding) { throw "$exe does not respond" }
        if (-not $p.CloseMainWindow() -or -not $p.WaitForExit(15000)) { throw "$exe did not close" }
    } finally { if (-not $p.HasExited) { $p.Kill() }; $env:PATHRESCUE_HOME = $null }
    Write-Host "ok: $exe starts, shows its window and closes"
}

# Portable version and command line tool.
Expand-Archive (Get-Item "$Folder/*portable.zip") $work
$app = Join-Path $work 'PathRescue'
Test-Window "$app\PathRescue.exe"
if (-not (Test-Path "$app\data")) { throw 'the portable version did not keep its data beside the program' }
$cli = { & "$app\pathrescue-cli.exe" --home $home_ --data-dir "$work\cli" @args; if ($LASTEXITCODE -gt 1) { throw "command failed: $args" } }
& $cli index $files
& $cli check
Move-Item $old $new
& $cli index
$found = & $cli find $old | Out-String
if ($found -notmatch [regex]::Escape($new)) { throw "the moved folder was not found: $found" }
& $cli repair --adapter claude-code --old $old --new $new
if (-not (Test-Path $session)) { throw 'a dry run changed something' }
& $cli repair --adapter claude-code --old $old --new $new --yes
$repaired = "$home_\.claude\projects\$($new -replace '[^A-Za-z0-9]', '-')\s1.jsonl"
if ((Get-Content $repaired | ConvertFrom-Json).cwd -ne $new) { throw 'the session was not repaired' }
$id = (& $cli --json history | ConvertFrom-Json)[0].id
& $cli restore $id
if ((Get-Content $session | ConvertFrom-Json).cwd -ne $old) { throw 'the session was not restored' }
Write-Host 'ok: index, find, dry run, repair and restore'

# Installer. Data and backups must survive uninstalling.
$data = New-Item -ItemType Directory "$env:LOCALAPPDATA\PathRescue Data\backups" -Force
Set-Content "$data\keep.txt" 'x'
$setup = Get-Item "$Folder/*setup.exe"
if ((Start-Process $setup '/S' -Wait -PassThru).ExitCode) { throw 'the installer failed' }
$key = Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PathRescue
$dir = $key.InstallLocation.Trim('"')
foreach ($d in $dir, $app) {
    if (-not (Test-Path "$d\THIRD-PARTY-LICENSES.txt")) { throw "$d lacks the third-party licenses" }
}
Test-Window "$dir\PathRescue.exe"
# What the switch for following in the background writes. Uninstalling must not leave it behind.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if (-not (Test-Path $run)) { New-Item $run -Force | Out-Null }
Set-ItemProperty $run PathRescue "`"$dir\PathRescue.exe`" --background"
if ((Start-Process "$dir\uninstall.exe" '/S' -Wait -PassThru).ExitCode) { throw 'the uninstaller failed' }
$until = (Get-Date).AddSeconds(30)
while ((Test-Path "$dir\PathRescue.exe") -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 300 }
if (Test-Path "$dir\PathRescue.exe") { throw 'the program is still there after uninstalling' }
if (Test-Path $dir) { throw "left behind: $(Get-ChildItem $dir -Recurse -Name)" }
if (-not (Test-Path "$data\keep.txt")) { throw 'uninstalling removed the backups' }
if ((Get-Item $run).GetValue('PathRescue')) { throw 'uninstalling left the autostart entry behind' }
Write-Host 'ok: installs, starts and uninstalls, and keeps backups'
