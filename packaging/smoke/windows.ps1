# windows.ps1 -App bloodshed.exe -Out FOLDER: starts the app on the runner's desktop and uses it the
# way a person would. Fails when its window never appears. Leaves screenshots, a log and, when ffmpeg
# is there, a video.
param([Parameter(Mandatory)][string]$App, [Parameter(Mandatory)][string]$Out, [string]$Version = '1.0.0')
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$App = (Resolve-Path $App).Path
$Out = (Resolve-Path $Out).Path

Add-Type -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Collections, System.Runtime, System.Runtime.InteropServices, System.Console -TypeDefinition @'
using System; using System.Collections.Generic; using System.Drawing; using System.Runtime.InteropServices; using System.Text;
public static class Desk {
  public delegate bool Each(IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32")] static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32")] static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint p);
  [DllImport("user32")] static extern bool GetWindowRect(IntPtr w, out RECT r);
  [DllImport("user32")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("user32")] static extern int GetSystemMetrics(int i);
  [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr w, int a, out int v, int n);
  public static void Init() { SetProcessDpiAwarenessContext(new IntPtr(-4)); }
  // The largest visible window of a process, or an empty rectangle.
  public static Rectangle Window(int pid) {
    var best = Rectangle.Empty;
    EnumWindows((w, l) => {
      uint p; GetWindowThreadProcessId(w, out p);
      int cloaked = 0; DwmGetWindowAttribute(w, 14, out cloaked, 4);
      if (p == pid && IsWindowVisible(w) && cloaked == 0) {
        RECT r; GetWindowRect(w, out r);
        var box = Rectangle.FromLTRB(r.L, r.T, r.R, r.B);
        if (box.Width > 100 && box.Height > 40 && box.Width * box.Height > best.Width * best.Height) best = box;
      }
      return true;
    }, IntPtr.Zero);
    return best;
  }
  public static void Shot(string file) {
    using (var b = new Bitmap(GetSystemMetrics(78), GetSystemMetrics(79)))
    using (var g = Graphics.FromImage(b)) {
      g.CopyFromScreen(GetSystemMetrics(76), GetSystemMetrics(77), 0, 0, b.Size);
      b.Save(file);
    }
  }
  public static int Colours(string file, Rectangle area) {
    var seen = new HashSet<int>();
    using (var b = new Bitmap(file)) {
      area.Offset(-GetSystemMetrics(76), -GetSystemMetrics(77));
      area.Intersect(new Rectangle(Point.Empty, b.Size));
      for (int y = area.Top; y < area.Bottom; y += 2) for (int x = area.Left; x < area.Right; x += 2) seen.Add(b.GetPixel(x, y).ToArgb());
    }
    return seen.Count;
  }
}
'@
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
  WaitFor -Seconds 40 -What 'the app answers' -Done { (Ctl 'ctl', 'show').Code -eq 0 }
  WaitFor -Seconds 20 -What 'the window appears' -Done { -not (Window).IsEmpty }
  Write-Host "window after $($clock.ElapsedMilliseconds) ms"
  Start-Sleep -Milliseconds 1500
  [Desk]::Shot("$Out\start.png")
  $box = Window
  $colours = [Desk]::Colours("$Out\start.png", $box)
  Write-Host "$($box.Width)x$($box.Height) window, $colours colours"
  if ($colours -le 24) { throw 'the window is blank' }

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
  $null = Ctl 'ctl', 'quit'
  if (-not $process.WaitForExit(5000)) { throw 'the app did not quit' }
  if ($process.ExitCode -ne 0) { throw "the app ended with code $($process.ExitCode)" }
  if ($env:GITHUB_STEP_SUMMARY) { "**Windows**: $colours colours, $memory MB while hidden, $used ms of CPU in 4 s at rest" >> $env:GITHUB_STEP_SUMMARY }
  Say 'passed'
} catch {
  try { [Desk]::Shot("$Out\failure.png") } catch { Write-Host "no screenshot: $_" }
  if (Test-Path "$Out\app.log") { Write-Host '--- the app''s log'; Get-Content "$Out\app.log" -Tail 60 }
  throw
} finally {
  if ($process -and -not $process.HasExited) { $process.Kill() }
  if ($video -and -not $video.HasExited) { $video.StandardInput.Write('q'); $null = $video.WaitForExit(8000) }
}
