# windows.ps1 -App bloodshed.exe -Out FOLDER: starts the app on the runner's desktop and uses it the
# way a person would. Fails when its window never appears. Leaves screenshots, a log and, when ffmpeg
# is there, a video.
param([Parameter(Mandatory)][string]$App, [Parameter(Mandatory)][string]$Out, [string]$Version = '1.0.0')
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$App = (Resolve-Path $App).Path
$Out = (Resolve-Path $Out).Path

. "$PSScriptRoot\desk.ps1"
[Desk]::Init()

function Say($text) { Write-Host "==> $text" -ForegroundColor White }
function WaitFor([double]$Seconds, [string]$What, [scriptblock]$Done) {
  $clock = [Diagnostics.Stopwatch]::StartNew()
  while (-not (& $Done)) {
    if ($script:process -and $script:process.HasExited) { throw "the app ended with code $($script:process.ExitCode) while waiting: $What" }
    if ($clock.Elapsed.TotalSeconds -gt $Seconds) { throw "timed out: $What" }
    Start-Sleep -Milliseconds 50
  }
}
# The app is a windowed program, so its output has to be collected through pipes.
function Ctl([string[]]$Words) {
  $info = [Diagnostics.ProcessStartInfo]::new($App)
  $Words | ForEach-Object { $info.ArgumentList.Add($_) }
  $info.RedirectStandardOutput = $true; $info.RedirectStandardError = $true
  $info.StandardOutputEncoding = [Text.Encoding]::UTF8
  $p = [Diagnostics.Process]::Start($info)
  $text = $p.StandardOutput.ReadToEndAsync()
  $problem = $p.StandardError.ReadToEndAsync()
  if (-not $p.WaitForExit(20000)) { $p.Kill(); throw "bloodshed $Words did not return" }
  [pscustomobject]@{ Code = $p.ExitCode; Text = $text.Result.Trim(); Problem = $problem.Result.Trim() }
}
function Window { [Desk]::Window($script:process.Id) }

$process = $null; $video = $null
try {
  Say 'version'
  $v = Ctl '--version'
  Write-Host $v.Text
  if (-not $v.Text.Contains($Version)) { throw "expected $Version, got '$($v.Text)' $($v.Problem)" }
  if ((Ctl 'ctl', 'show').Code -eq 0) { throw 'ctl claims success while nothing runs' }

  if (Get-Command ffmpeg -ErrorAction SilentlyContinue) {
    $info = [Diagnostics.ProcessStartInfo]::new('ffmpeg')
    "-loglevel error -y -f gdigrab -framerate 30 -i desktop -t 60 -c:v libx264 -preset veryfast -pix_fmt yuv420p -vf crop=trunc(iw/2)*2:trunc(ih/2)*2 $Out\video.mp4".Split(' ') | ForEach-Object { $info.ArgumentList.Add($_) }
    $info.RedirectStandardInput = $true
    $video = [Diagnostics.Process]::Start($info)
  }

  Say 'start'
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $process = Start-Process $App -PassThru -RedirectStandardError "$Out\app.log" -RedirectStandardOutput "$Out\app.out.log"
  $null = $process.Handle # Without this, PowerShell forgets the exit code.
  $offset = $clock.ElapsedMilliseconds
  $shown, $drawn = [Desk]::Appear($process.Id, 24, 40000)
  if ($shown -lt 0) { throw 'the window never appeared' }
  if ($drawn -lt 0) { throw "the window appeared after $($shown + $offset) ms and stayed blank" }
  $blank = $drawn - $shown
  Write-Host "window after $($shown + $offset) ms, its picture $blank ms later"
  [Desk]::Shot("$Out\first.png")
  WaitFor -Seconds 20 -What 'the app answers' -Done { (Ctl 'ctl', 'show').Code -eq 0 }
  Start-Sleep -Milliseconds 1500
  [Desk]::Shot("$Out\start.png")
  $box = Window
  $colours = [Desk]::Colours($box)
  Write-Host "$($box.Width)x$($box.Height) window, $colours colours"
  if ($blank -gt 500) { throw "the window was blank for $blank ms; 500 is the most" }

  Say 'query'
  $answer = Ctl 'ctl', 'query', '2+2'
  $answer.Text | Tee-Object "$Out\query.txt"
  if ($answer.Code -ne 0 -or $answer.Text -notmatch '4') { throw "2+2 has no answer. $($answer.Problem)" }
  (New-Object -ComObject WScript.Shell).SendKeys('12*12')
  Start-Sleep 1
  [Desk]::Shot("$Out\typed.png")

  Say 'hide and show'
  $null = Ctl 'ctl', 'hide'
  WaitFor -Seconds 5 -What 'the window hides' -Done { (Window).IsEmpty }
  Start-Sleep -Milliseconds 1500
  $process.Refresh(); $memory = [math]::Round($process.WorkingSet64 / 1MB); $before = $process.TotalProcessorTime
  Start-Sleep 4
  $process.Refresh(); $used = [math]::Round(($process.TotalProcessorTime - $before).TotalMilliseconds)
  Write-Host "hidden: $memory MB in memory, $used ms of CPU in 4 s"
  $null = Ctl 'ctl', 'show'
  WaitFor -Seconds 5 -What 'the window returns' -Done { -not (Window).IsEmpty }
  Start-Sleep 1
  [Desk]::Shot("$Out\again.png")

  Say 'quit'
  $clock.Restart()
  $quit = Ctl 'ctl', 'quit'
  $answered = $clock.ElapsedMilliseconds
  $gone = $process.WaitForExit(5000)
  $ended = $clock.ElapsedMilliseconds
  $code = if ($gone) { $process.ExitCode } else { 'none' }
  Write-Host "ctl quit: exit code $($quit.Code) after $answered ms. The app: exit code $code after $ended ms. $($quit.Problem)"
  if (-not $gone) { throw 'the app did not quit' }
  if ($code -ne 0 -or $quit.Code -ne 0) { throw 'quitting went wrong' }
  if ($ended -gt 1000) { throw "quitting took $ended ms; 1000 is the most" }
  if ($env:GITHUB_STEP_SUMMARY) { "**Windows**: window after $($shown + $offset) ms, picture $blank ms later, quit in $ended ms, $memory MB while hidden, $used ms of CPU in 4 s at rest" >> $env:GITHUB_STEP_SUMMARY }
  Say 'passed'
} catch {
  try { [Desk]::Shot("$Out\failure.png") } catch { Write-Host "no screenshot: $_" }
  if (Test-Path "$Out\app.log") { Write-Host '--- the app''s log'; Get-Content "$Out\app.log" -Tail 60 }
  throw
} finally {
  if ($process -and -not $process.HasExited) { $process.Kill() }
  if ($video -and -not $video.HasExited) { $video.StandardInput.Write('q'); $null = $video.WaitForExit(8000) }
}
