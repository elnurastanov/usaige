# Installs the latest Usaige release on Windows 10/11.
#
#   irm https://raw.githubusercontent.com/elnurastanov/usaige/main/install.ps1 | iex
#
# What it does: downloads the installer (.exe) from the GitHub release, compares it with the SHA-256 GitHub shows
# for it, runs the installer silently for your user only (no administrator rights; the app goes to
# %LOCALAPPDATA%\Usaige) and starts Usaige. Nothing else is changed.
#
# Why: Usaige isn't code-signed, so an installer downloaded in a browser gets a SmartScreen warning. Files
# downloaded by PowerShell aren't marked as "downloaded from the internet", so the installer runs without it. This
# means you trust this script and the GitHub release instead of Microsoft's check; read the script before running it.
#
# Options (environment variables, e.g. $env:USAIGE_VERSION = "0.3.0" before running):
#   USAIGE_VERSION   install this version instead of the latest

& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue' # the progress bar makes downloads in Windows PowerShell 5.1 very slow
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

  $repo = 'elnurastanov/usaige'
  function Say($text) { Write-Host $text -ForegroundColor Cyan }

  try {
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -and $env:PROCESSOR_ARCHITEW6432 -ne 'AMD64') {
      if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') {
        Write-Host 'Usaige is built for x64; Windows 11 on ARM runs it with emulation.'
      } else {
        throw 'Usaige needs 64-bit Windows.'
      }
    }

    # Version: latest release unless USAIGE_VERSION is set.
    if ($env:USAIGE_VERSION) {
      $tag = 'v' + ($env:USAIGE_VERSION -replace '^v', '')
      $release = Invoke-RestMethod -UseBasicParsing "https://api.github.com/repos/$repo/releases/tags/$tag"
    } else {
      $release = Invoke-RestMethod -UseBasicParsing "https://api.github.com/repos/$repo/releases/latest"
      $tag = $release.tag_name
    }
    if ($tag -notmatch '^v\d+\.\d+\.\d+$') { throw "Unexpected version: $tag" }
    $version = $tag.Substring(1)
    $name = 'Usaige.exe'
    $base = "https://github.com/$repo/releases/download/$tag"

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('usaige-install-' + [Guid]::NewGuid())
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
      $exe = Join-Path $tmp $name
      Say "Downloading $name..."
      try {
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$name" -OutFile $exe
      } catch {
        throw "Release $tag has no $name. Windows builds may not be released yet: https://github.com/$repo/releases"
      }
      # GitHub made this checksum when the file was uploaded: "sha256:..."
      $digest = ($release.assets | Where-Object { $_.name -eq $name }).digest
      if ("$digest" -notmatch '^sha256:[0-9a-f]{64}$') { throw "GitHub shows no checksum for $name." }
      $expected = $digest.Substring(7)
      $actual = (Get-FileHash -Algorithm SHA256 $exe).Hash.ToLowerInvariant()
      if ($expected -ne $actual) {
        throw 'Checksum mismatch: the download is damaged or was changed.'
      }

      # Quit a running copy first.
      Get-Process -Name usaige -ErrorAction SilentlyContinue | Stop-Process -Force
      Start-Sleep -Milliseconds 500

      Say "Installing Usaige $version..."
      $setup = Start-Process -FilePath $exe -ArgumentList '/S' -Wait -PassThru
      if ($setup.ExitCode -ne 0) { throw "The installer failed (exit code $($setup.ExitCode))." }
    } finally {
      Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }

    # Where the installer put it: its uninstall entry, else the per-user default.
    $app = $null
    $entry = Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall' -ErrorAction SilentlyContinue |
      Get-ItemProperty -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq 'Usaige' } | Select-Object -First 1
    if ($entry -and $entry.InstallLocation) { $app = Join-Path ($entry.InstallLocation.Trim('"')) 'usaige.exe' }
    if (-not $app -or -not (Test-Path $app)) { $app = Join-Path $env:LOCALAPPDATA 'Usaige\usaige.exe' }
    if (Test-Path $app) { Start-Process -FilePath $app }

    Say "Done. Usaige $version is installed. It runs in the tray (click ^ in the taskbar if you don't see it)."
  } catch {
    Write-Host "Error: $($_.Exception.Message)" -ForegroundColor Red
  }
}
