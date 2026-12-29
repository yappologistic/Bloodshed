using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

// What the Windows desktop test needs to see. packaging/lint.ps1 compiles it on every push.
public static class Desk {
  delegate bool Each(IntPtr window, IntPtr extra);
  [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
  [DllImport("user32")] static extern bool EnumWindows(Each each, IntPtr extra);
  [DllImport("user32")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder name, int room);
  [DllImport("user32")] static extern bool GetWindowRect(IntPtr window, out RECT box);
  [DllImport("user32")] static extern bool SetProcessDpiAwarenessContext(IntPtr context);
  [DllImport("user32")] static extern int GetSystemMetrics(int what);
  [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr window, int what, out int value, int size);

  public static void Init() { SetProcessDpiAwarenessContext(new IntPtr(-4)); }

  // The largest visible window of a process, or an empty rectangle.
  public static Rectangle Window(int process) {
    var best = Rectangle.Empty;
    EnumWindows((window, extra) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      int cloaked; DwmGetWindowAttribute(window, 14, out cloaked, 4);
      if (owner == process && IsWindowVisible(window) && cloaked == 0) {
        RECT r; GetWindowRect(window, out r);
        var box = Rectangle.FromLTRB(r.L, r.T, r.R, r.B);
        if (box.Width > 100 && box.Height > 40 && box.Width * box.Height > best.Width * best.Height) best = box;
      }
      return true;
    }, IntPtr.Zero);
    return best;
  }

  // Whether a process has a file window of the system open.
  public static bool Asking(int process) {
    bool found = false;
    EnumWindows((window, extra) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      var kind = new StringBuilder(32); GetClassNameW(window, kind, kind.Capacity);
      if (owner == process && IsWindowVisible(window) && kind.ToString() == "#32770") found = true;
      return true;
    }, IntPtr.Zero);
    return found;
  }

  static Bitmap Grab(Rectangle area) {
    // Without transparency: the screen has none, and pure black would come out as a hole.
    var picture = new Bitmap(area.Width, area.Height, System.Drawing.Imaging.PixelFormat.Format24bppRgb);
    using (var g = Graphics.FromImage(picture)) g.CopyFromScreen(area.Left, area.Top, 0, 0, area.Size);
    return picture;
  }

  public static void Shot(string file) {
    using (var picture = Grab(new Rectangle(GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79)))) picture.Save(file);
  }

  public static int Colours(Rectangle area) {
    var seen = new HashSet<int>();
    using (var picture = Grab(area))
      for (int y = 0; y < picture.Height; y += 8)
        for (int x = 0; x < picture.Width; x += 8) seen.Add(picture.GetPixel(x, y).ToArgb());
    return seen.Count;
  }

  // Milliseconds until a window appears and until it holds a picture, each -1 when that never came.
  public static long[] Appear(int process, int enough, int limit) {
    var clock = Stopwatch.StartNew();
    long shown = -1;
    while (clock.ElapsedMilliseconds < limit) {
      var box = Window(process);
      if (!box.IsEmpty) {
        long now = clock.ElapsedMilliseconds;
        if (shown < 0) shown = now;
        if (Colours(box) > enough) return new[] { shown, now };
      }
      Thread.Sleep(10);
    }
    return new long[] { shown, -1 };
  }

  // Memory of a process over its first moments, one line for every step of 8 MB. The milliseconds count
  // from its birth, as in the app's own trace.
  static volatile bool watching;
  static readonly List<string> seen = new List<string>();
  public static void Watch(int process) {
    seen.Clear(); watching = true;
    new Thread(() => {
      try {
        var it = Process.GetProcessById(process);
        long last = 0;
        while (watching && !it.HasExited) {
          it.Refresh();
          long mine = it.PrivateMemorySize64 >> 20;
          if (Math.Abs(mine - last) >= 8) {
            last = mine;
            seen.Add(string.Format("memory {0,6:0} ms {1,4} MB of its own, {2,4} MB resident",
              (DateTime.Now - it.StartTime).TotalMilliseconds, mine, it.WorkingSet64 >> 20));
          }
          Thread.Sleep(20);
        }
      } catch (Exception e) { seen.Add("memory: " + e.Message); }
      watching = false;
    }) { IsBackground = true }.Start();
  }
  public static string[] Watched() { watching = false; Thread.Sleep(100); return seen.ToArray(); }
}
