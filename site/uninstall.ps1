# Removes the Tracker command-line tool installed by install.ps1.
#   irm https://tracker.quietbuilds.com/uninstall.ps1 | iex
$ErrorActionPreference = 'Stop'
$dir = if ($env:TRACKER_BIN_DIR) { $env:TRACKER_BIN_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\tracker-cli' }
Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $dir 'tracker.exe')
Remove-Item -Force -ErrorAction SilentlyContinue $dir
if (-not $env:TRACKER_NO_PATH) {
  $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
  $path = $key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
  if ($path) {
    $key.SetValue('Path', (@($path -split ';' | Where-Object { $_ -ne '' -and $_ -ne $dir }) -join ';'), [Microsoft.Win32.RegistryValueKind]::ExpandString)
    [Environment]::SetEnvironmentVariable('TRACKER_PATH_REFRESH', $null, 'User')
  }
}
Write-Host "Removed the Tracker command. The Tracker app is not affected."
