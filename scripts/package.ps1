# Collects the files of a release in .\release, with checksums, and writes .\release-notes.md.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root
$version = (Get-Content apps/desktop/package.json | ConvertFrom-Json).version
if (Test-Path release) { throw 'The folder "release" already exists.' }
$out = New-Item -ItemType Directory release

Copy-Item "target/release/bundle/nsis/PathRescue_${version}_x64-setup.exe" $out

$portable = New-Item -ItemType Directory "target/portable-$version/PathRescue" -Force
Copy-Item target/release/PathRescue.exe, target/release/pathrescue-cli.exe, LICENSE, THIRD-PARTY-LICENSES.txt $portable
# The marker makes the application keep its data in "data" next to the program.
Set-Content "$portable/portable" 'Delete this file to keep data in %LOCALAPPDATA%\PathRescue Data instead.'
Compress-Archive -Path $portable -DestinationPath "$out/PathRescue_${version}_x64-portable.zip" -Force

$sums = Get-ChildItem $out -File | Sort-Object Name | ForEach-Object {
    "$((Get-FileHash $_ -Algorithm SHA256).Hash.ToLower())  $($_.Name)"
}
$sums | Set-Content "$out/SHA256SUMS.txt"

$changes = [regex]::Match((Get-Content CHANGELOG.md -Raw), "(?ms)^## \[$([regex]::Escape($version))\][^\n]*\n(.*?)(?=^## \[|\z)").Groups[1].Value.Trim()
@"
$changes

### Download

- **PathRescue_${version}_x64-setup.exe** installs for the current user. No administrator rights are needed.
- **PathRescue_${version}_x64-portable.zip** runs from any folder and also contains the command line tool.

**These files are not code signed**, because the project has no certificate. Windows SmartScreen may warn about an unknown publisher. Compare the checksum before you run a file:

``````
$($sums -join "`n")
``````

They were built by GitHub Actions from this tag. ``gh attestation verify <file> --repo hibnaa/PathRescue`` confirms that.
"@ | Set-Content release-notes.md
