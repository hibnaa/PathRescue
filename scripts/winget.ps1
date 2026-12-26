# Writes the winget manifests of a published version to .\target\winget and validates them.
# Submitting them to microsoft/winget-pkgs is a separate step, see docs/RELEASING.md.
param([string]$Version = (Get-Content "$PSScriptRoot/../apps/desktop/package.json" | ConvertFrom-Json).version)
$ErrorActionPreference = 'Stop'
$id = 'hibnaa.PathRescue'
$schema = '1.10.0'
$release = "https://github.com/hibnaa/PathRescue/releases/download/v$Version"
$file = "PathRescue_${Version}_x64-setup.exe"
$sums = (Invoke-WebRequest "$release/SHA256SUMS.txt" -UseBasicParsing).Content
if ($sums -is [byte[]]) { $sums = [Text.Encoding]::UTF8.GetString($sums) }
$hash = [regex]::Match($sums, "([0-9a-f]{64})\s+$([regex]::Escape($file))").Groups[1].Value.ToUpper()
if (-not $hash) { throw "no checksum for $file" }
$date = (Invoke-RestMethod "https://api.github.com/repos/hibnaa/PathRescue/releases/tags/v$Version").published_at
$date = ([datetime]$date).ToString('yyyy-MM-dd')

$out = Join-Path (Split-Path $PSScriptRoot) "target/winget/manifests/h/hibnaa/PathRescue/$Version"
New-Item -ItemType Directory $out -Force | Out-Null
function Write-Manifest([string]$name, [string]$type, [string]$body) {
    $text = "# yaml-language-server: `$schema=https://aka.ms/winget-manifest.$type.$schema.schema.json`n" +
        "PackageIdentifier: $id`nPackageVersion: $Version`n$body`nManifestType: $type`nManifestVersion: $schema`n"
    [IO.File]::WriteAllText("$out/$name.yaml", $text.Replace("`r", ''))
}
Write-Manifest $id version 'DefaultLocale: en-US'
Write-Manifest "$id.installer" installer @"
InstallerType: nullsoft
Scope: user
MinimumOSVersion: 10.0.17763.0
UpgradeBehavior: install
ReleaseDate: $date
Installers:
- Architecture: x64
  InstallerUrl: $release/$file
  InstallerSha256: $hash
  ProductCode: PathRescue
"@
Write-Manifest "$id.locale.en-US" defaultLocale @"
PackageLocale: en-US
Publisher: PathRescue contributors
PublisherUrl: https://github.com/hibnaa
PackageName: PathRescue
PackageUrl: https://github.com/hibnaa/PathRescue
License: MIT
LicenseUrl: https://github.com/hibnaa/PathRescue/blob/v$Version/LICENSE
ShortDescription: Finds and safely repairs references that broke because files or folders were moved or renamed.
Tags:
- broken-links
- moved-files
- repair
- shortcuts
ReleaseNotesUrl: https://github.com/hibnaa/PathRescue/releases/tag/v$Version
"@
Write-Manifest "$id.locale.tr-TR" locale @"
PackageLocale: tr-TR
Publisher: PathRescue contributors
PackageName: PathRescue
License: MIT
ShortDescription: Dosya veya klasör taşındığında ya da adı değiştiğinde bozulan bağlantıları bulur ve güvenle onarır.
"@
winget validate --manifest $out --disable-interactivity
if ($LASTEXITCODE) { throw 'winget rejects the manifests' }
Write-Host $out
