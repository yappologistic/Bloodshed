# Builds the release program and puts it beside its engine in target\package\windows-x86_64.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\..\.."
Set-Location $root
# The engine's default needs a 2013 processor. Bloodshed is meant to run on weak machines too.
$env:BLOOD_CPU = 'x86-64-v2'
# The C runtime goes inside, so nobody has to install a redistributable first.
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
if ($env:RELEASE -eq '1' -and -not (Test-Path 'packaging\icon\bloodshed.ico')) { throw 'a release needs packaging\icon\bloodshed.ico' }
cargo build --release --locked -p bloodshed --target x86_64-pc-windows-msvc
if ($LASTEXITCODE) { throw 'the build failed' }

$out = 'target\package\windows-x86_64'
New-Item -ItemType Directory -Force $out | Out-Null
$built = 'target\x86_64-pc-windows-msvc\release'
Copy-Item "$built\bloodshed.exe" $out -Force
# Cargo keeps the engine in the build script's own folder. The newest one belongs to this build.
$engine = Get-ChildItem $built -Recurse -Filter bloodshed_engine.dll | Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $engine) { throw 'bloodshed_engine.dll was not built' }
Copy-Item $engine.FullName $out -Force

# Anything else it links must be part of Windows itself.
$tools = Get-ChildItem "${env:ProgramFiles}\Microsoft Visual Studio", "${env:ProgramFiles(x86)}\Microsoft Visual Studio" -Recurse -Filter dumpbin.exe -ErrorAction SilentlyContinue |
  Where-Object FullName -like '*Hostx64\x64*' | Select-Object -First 1
if ($tools) {
  foreach ($file in 'bloodshed.exe', 'bloodshed_engine.dll') {
    $needs = & $tools.FullName /nologo /dependents "$out\$file" | Select-String '^\s+(\S+\.dll)\s*$' | ForEach-Object { $_.Matches[0].Groups[1].Value }
    "$file needs: $($needs -join ', ')"
    $odd = $needs | Where-Object { $_ -match '^(vcruntime|msvcp|ucrtbased|concrt)' }
    if ($odd) { throw "$file needs $($odd -join ', '), which Windows does not have" }
  }
}
$version = & { & "$out\bloodshed.exe" --version | Out-String }
"built $($version.Trim())"
