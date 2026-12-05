# Installs the Tracker command-line tool (`tracker`) for the current user on Windows.
#   irm https://tracker.quietbuilds.com/install.ps1 | iex
# Puts tracker.exe in %LOCALAPPDATA%\Programs\tracker-cli and adds that folder to your user PATH.
# No administrator rights needed. Uninstall: irm https://tracker.quietbuilds.com/uninstall.ps1 | iex
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$dir = if ($env:TRACKER_BIN_DIR) { $env:TRACKER_BIN_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\tracker-cli' }
$exe = Join-Path $dir 'tracker.exe'
New-Item -ItemType Directory -Force -Path $dir | Out-Null

Write-Host "Downloading the Tracker command..."
$tmp = "$exe.download"
Invoke-WebRequest -UseBasicParsing -Uri 'https://tracker.quietbuilds.com/download/cli-windows' -OutFile $tmp
Move-Item -Force $tmp $exe

if (-not $env:TRACKER_NO_PATH) {
  # Add to the user PATH (kept as REG_EXPAND_SZ so entries like %USERPROFILE% survive).
  $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
  $path = $key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
  $parts = @($path -split ';' | Where-Object { $_ -ne '' })
  if ($parts -notcontains $dir) {
    $key.SetValue('Path', (($parts + $dir) -join ';'), [Microsoft.Win32.RegistryValueKind]::ExpandString)
    # Tell other programs that the environment changed.
    [Environment]::SetEnvironmentVariable('TRACKER_PATH_REFRESH', $null, 'User')
  }
  if (($env:Path -split ';') -notcontains $dir) { $env:Path = "$env:Path;$dir" }
}

Write-Host "Installed: $exe"
& $exe status --line
Write-Host ""
Write-Host "Done. Open a new terminal to use 'tracker' everywhere. Try: tracker status"
