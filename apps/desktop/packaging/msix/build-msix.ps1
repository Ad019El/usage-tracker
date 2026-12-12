<#
.SYNOPSIS
  Builds the unsigned Microsoft Store package (.msix) of Tracker ("QuietBuilds Usage Tracker")
  from already-built executables. Used by .github/workflows/store.yml; runs on Windows with the
  winapp CLI (https://github.com/microsoft/winappCli) on PATH.

.DESCRIPTION
  1. Renders Package.appxmanifest.template with the Partner Center identity values.
  2. Stages tracker-desktop.exe (built with TRACKER_STORE=1, without TRACKER_UPDATER) next to
     the manifest. The CLI is not packaged (see the manifest template).
  3. `winapp manifest update-assets` generates every logo the manifest references from the
     existing gauge icon (apps/desktop/src-tauri/icons/source.png).
  4. `winapp pack <staging> --no-sign` writes the .msix. The Store signs it on submission.

  The identity values are on Partner Center > the app > Product management > Product identity
  (see docs/STORE.md). -AllowPlaceholders packs with obvious placeholder values instead, to test
  the build; such a package is named *_NOT-FOR-UPLOAD.msix and Partner Center will reject it.

.EXAMPLE
  ./build-msix.ps1 -DesktopExe target/release/tracker-desktop.exe `
    -IdentityName 12345QuietBuilds.QuietBuildsUsageTracker -Publisher "CN=00000000-0000-0000-0000-000000000000" `
    -PublisherDisplayName quietbuilds -OutDir dist/store
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory)] [string] $DesktopExe,
  [Parameter(Mandatory)] [string] $OutDir,
  [string] $IdentityName = "",
  [string] $Publisher = "",
  [string] $PublisherDisplayName = "",
  # Four-part version with the last part 0 (the Store reserves it). Default: the app version from
  # tauri.conf.json plus ".0", e.g. 0.1.4 -> 0.1.4.0.
  [string] $Version = "",
  [switch] $AllowPlaceholders
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$here = $PSScriptRoot
$repo = Resolve-Path (Join-Path $here "../../../..")
$icon = Join-Path $repo "apps/desktop/src-tauri/icons/source.png"

function Fail([string] $msg) { Write-Error $msg; exit 1 }
function Run([string] $exe, [string[]] $argv) {
  Write-Host "> $exe $($argv -join ' ')"
  & $exe @argv
  if ($LASTEXITCODE -ne 0) { Fail "$exe failed with exit code $LASTEXITCODE" }
}

# --- identity ------------------------------------------------------------------------------
$placeholder = $false
if (-not $IdentityName -or -not $Publisher -or -not $PublisherDisplayName) {
  if (-not $AllowPlaceholders) {
    Fail ("Missing Store identity. Set the repository variables MSIX_IDENTITY_NAME, MSIX_PUBLISHER " +
      "and MSIX_PUBLISHER_DISPLAY_NAME (values from Partner Center > Product identity; see " +
      "docs/STORE.md), or pass -AllowPlaceholders to build a test package.")
  }
  $placeholder = $true
  if (-not $IdentityName) { $IdentityName = "PLACEHOLDER.QuietBuildsUsageTracker" }
  if (-not $Publisher) { $Publisher = "CN=PLACEHOLDER-PUBLISHER" }
  if (-not $PublisherDisplayName) { $PublisherDisplayName = "PLACEHOLDER publisher" }
  Write-Warning "Using placeholder identity values: this package cannot be uploaded to the Store."
}
# Package name rules: 3-50 characters, letters, digits, dots and dashes.
if ($IdentityName -notmatch '^[A-Za-z0-9.-]{3,50}$') { Fail "Package/Identity/Name '$IdentityName' is not a valid package name." }
if ($Publisher -notmatch '^CN=') { Fail "Package/Identity/Publisher must start with 'CN=' (got '$Publisher')." }

# --- version -------------------------------------------------------------------------------
if (-not $Version) {
  $conf = Get-Content (Join-Path $repo "apps/desktop/src-tauri/tauri.conf.json") -Raw | ConvertFrom-Json
  $Version = "$($conf.version).0"
}
if ($Version -notmatch '^\d{1,5}\.\d{1,5}\.\d{1,5}\.0$') {
  Fail "Version '$Version' must have four parts and end in .0 (the Store reserves the last part)."
}

# --- stage ---------------------------------------------------------------------------------
foreach ($f in @($DesktopExe, $icon)) { if (-not (Test-Path $f)) { Fail "Not found: $f" } }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
$stage = Join-Path $OutDir "staging"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Path $stage | Out-Null
Copy-Item $DesktopExe (Join-Path $stage "tracker-desktop.exe")

function XmlEscape([string] $s) { [System.Security.SecurityElement]::Escape($s) }
$manifest = Get-Content (Join-Path $here "Package.appxmanifest.template") -Raw
$manifest = $manifest.Replace("{{IDENTITY_NAME}}", (XmlEscape $IdentityName)).
  Replace("{{PUBLISHER}}", (XmlEscape $Publisher)).
  Replace("{{PUBLISHER_DISPLAY_NAME}}", (XmlEscape $PublisherDisplayName)).
  Replace("{{VERSION}}", $Version)
if ($manifest -match '\{\{[A-Z_]+\}\}') { Fail "Unreplaced token in manifest: $($Matches[0])" }
$null = [xml] $manifest  # fails here if the result is not well-formed XML
$manifestPath = Join-Path $stage "Package.appxmanifest"
[System.IO.File]::WriteAllText($manifestPath, $manifest, (New-Object System.Text.UTF8Encoding $false))

# --- logos from the ring icon, then pack ---------------------------------------------------
Run "winapp" @("manifest", "update-assets", $icon, "--manifest", $manifestPath)

$suffix = if ($placeholder) { "_NOT-FOR-UPLOAD" } else { "" }
$msix = "QuietBuildsUsageTracker_$($Version)_x64$suffix.msix"
Push-Location $OutDir
try {
  Run "winapp" @("pack", $stage, "--manifest", $manifestPath, "--no-sign", "--output", $msix)
} finally {
  Pop-Location
}
$out = Join-Path $OutDir $msix
if (-not (Test-Path $out)) { Fail "winapp pack did not write $out" }
Write-Host "Wrote $out"
if ($env:GITHUB_OUTPUT) {
  "msix=$out" | Out-File -FilePath $env:GITHUB_OUTPUT -Append -Encoding utf8
  "version=$Version" | Out-File -FilePath $env:GITHUB_OUTPUT -Append -Encoding utf8
  "placeholder=$($placeholder.ToString().ToLower())" | Out-File -FilePath $env:GITHUB_OUTPUT -Append -Encoding utf8
}
