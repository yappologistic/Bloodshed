# The pinned Rust and Blood on Windows. The versions are the ones in packaging/lib.sh.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$pins = @{}
Get-Content "$PSScriptRoot\lib.sh" | Select-String '^(RUST|BLOOD)_VERSION=(.+)$' | ForEach-Object { $pins[$_.Matches[0].Groups[1].Value] = $_.Matches[0].Groups[2].Value }
rustup toolchain install $pins.RUST --profile minimal -c clippy -c rustfmt --no-self-update
if ($LASTEXITCODE) { throw 'Rust did not install' }

$bin = "$env:LOCALAPPDATA\Programs\Blood\bin"
if (-not (Test-Path "$bin\blood.exe") -or -not ((& "$bin\blood.exe" --version) -like "blood $($pins.BLOOD) *")) {
  $script = Join-Path ([IO.Path]::GetTempPath()) 'install-blood.ps1'
  Invoke-WebRequest "https://raw.githubusercontent.com/anomalyco/blood/v$($pins.BLOOD)/tools/install/install.ps1" -OutFile $script
  & $script -Version $pins.BLOOD
}
if ($env:GITHUB_PATH) { $bin >> $env:GITHUB_PATH }
if ($env:GITHUB_ENV) { "RUSTUP_TOOLCHAIN=$($pins.RUST)" >> $env:GITHUB_ENV }
& "$bin\blood.exe" --version
