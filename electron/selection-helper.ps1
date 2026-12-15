param(
  [int]$IgnorePid = 0,
  [switch]$CompileOnly
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$code = @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Text;
using System.Windows.Forms;

public static class OzSelectionMonitor {
  private const int WH_MOUSE_LL = 14;
  private const int WM_LBUTTONDOWN = 0x0201;
  private const int WM_LBUTTONUP = 0x0202;

  private delegate IntPtr LowLevelMouseProc(int nCode, IntPtr wParam, IntPtr lParam);

  [StructLayout(LayoutKind.Sequential)]
  private struct POINT {
    public int x;
    public int y;
  }

  [StructLayout(LayoutKind.Sequential)]
  private struct MSLLHOOKSTRUCT {
    public POINT pt;
    public uint mouseData;
    public uint flags;
    public uint time;
    public IntPtr dwExtraInfo;
  }

  [DllImport("user32.dll", SetLastError = true)]
  private static extern IntPtr SetWindowsHookEx(int idHook, LowLevelMouseProc lpfn, IntPtr hMod, uint dwThreadId);

  [DllImport("user32.dll", SetLastError = true)]
  [return: MarshalAs(UnmanagedType.Bool)]
  private static extern bool UnhookWindowsHookEx(IntPtr hhk);

  [DllImport("user32.dll")]
  private static extern IntPtr CallNextHookEx(IntPtr hhk, int nCode, IntPtr wParam, IntPtr lParam);

  [DllImport("kernel32.dll", CharSet = CharSet.Auto, SetLastError = true)]
  private static extern IntPtr GetModuleHandle(string lpModuleName);

  [DllImport("user32.dll")]
  private static extern uint GetDoubleClickTime();

  [DllImport("user32.dll")]
  private static extern IntPtr GetForegroundWindow();

  [DllImport("user32.dll")]
  private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

  private static LowLevelMouseProc _proc;
  private static IntPtr _hookId = IntPtr.Zero;
  private static int _ignorePid;
  private static int _downX;
  private static int _downY;
  private static bool _hasDown;
  private static long _lastUpTicks;
  private static int _lastUpX;
  private static int _lastUpY;
  private static int _seq;
  private static readonly object _outLock = new object();

  public static void Run(int ignorePid) {
    _ignorePid = ignorePid;
    _proc = HookCallback;
    using (Process curProcess = Process.GetCurrentProcess())
    using (ProcessModule curModule = curProcess.MainModule) {
      _hookId = SetWindowsHookEx(WH_MOUSE_LL, _proc, GetModuleHandle(curModule.ModuleName), 0);
    }
    if (_hookId == IntPtr.Zero) {
      throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
    }
    System.Threading.Timer parentWatch = null;
    if (ignorePid > 0) {
      parentWatch = new System.Threading.Timer(_ => {
        try {
          using (Process p = Process.GetProcessById(ignorePid)) {
            if (p.HasExited) Environment.Exit(0);
          }
        } catch {
          Environment.Exit(0);
        }
      }, null, 1000, 1000);
    }
    try {
      Application.Run();
    } finally {
      if (parentWatch != null) parentWatch.Dispose();
      UnhookWindowsHookEx(_hookId);
    }
  }

  private static IntPtr HookCallback(int nCode, IntPtr wParam, IntPtr lParam) {
    if (nCode >= 0) {
      int msg = wParam.ToInt32();
      if (msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP) {
        MSLLHOOKSTRUCT info = (MSLLHOOKSTRUCT)Marshal.PtrToStructure(lParam, typeof(MSLLHOOKSTRUCT));
        if (msg == WM_LBUTTONDOWN) {
          _downX = info.pt.x;
          _downY = info.pt.y;
          _hasDown = true;
        } else if (msg == WM_LBUTTONUP) {
          int x = info.pt.x;
          int y = info.pt.y;
          long nowTicks = Stopwatch.GetTimestamp();
          double dragDist = _hasDown ? Math.Sqrt(Math.Pow(x - _downX, 2) + Math.Pow(y - _downY, 2)) : 0;
          double dblDist = Math.Sqrt(Math.Pow(x - _lastUpX, 2) + Math.Pow(y - _lastUpY, 2));
          double elapsedMs = _lastUpTicks > 0 ? (nowTicks - _lastUpTicks) * 1000.0 / Stopwatch.Frequency : double.MaxValue;
          bool isDoubleClick = elapsedMs <= GetDoubleClickTime() && dblDist <= 8.0;
          bool isDrag = _hasDown && dragDist >= 6.0;

          _hasDown = false;
          _lastUpTicks = nowTicks;
          _lastUpX = x;
          _lastUpY = y;

          if (isDrag || isDoubleClick) {
            int seq = Interlocked.Increment(ref _seq);
            ThreadPool.QueueUserWorkItem(_ => TryReadSelection(seq, x, y));
          }
        }
      }
    }
    return CallNextHookEx(_hookId, nCode, wParam, lParam);
  }

  private static void TryReadSelection(int seq, int cursorX, int cursorY) {
    try {
      Thread.Sleep(45);
      if (seq != Volatile.Read(ref _seq)) return;

      if (_ignorePid > 0) {
        IntPtr fg = GetForegroundWindow();
        if (fg != IntPtr.Zero) {
          uint fgPid;
          GetWindowThreadProcessId(fg, out fgPid);
          if ((int)fgPid == _ignorePid) return;
        }
      }

      string selected = null;
      int outX = cursorX;
      int outY = cursorY;
      int outBottom = cursorY;

      AutomationElement el = null;
      try { el = AutomationElement.FocusedElement; } catch {}
      if (!ReadFromElement(el, ref selected, ref outX, ref outY, ref outBottom)) {
        AutomationElement ptEl = null;
        try { ptEl = AutomationElement.FromPoint(new System.Windows.Point(cursorX, cursorY)); } catch {}
        if (ptEl != null && ptEl != el) {
          ReadFromElement(ptEl, ref selected, ref outX, ref outY, ref outBottom);
        }
      }

      if (string.IsNullOrWhiteSpace(selected)) return;
      EmitJson(selected, outX, outY, outBottom);
    } catch {
      // Ignore transient UIA failures from closing windows or non-UIA controls.
    }
  }

  private static bool ReadFromElement(AutomationElement el, ref string selected, ref int outX, ref int outY, ref int outBottom) {
    if (el == null) return false;
    try {
      if (_ignorePid > 0 && el.Current.ProcessId == _ignorePid) return false;
      object patternObj;
      if (!el.TryGetCurrentPattern(TextPattern.Pattern, out patternObj)) return false;
      TextPattern tp = patternObj as TextPattern;
      if (tp == null) return false;
      TextPatternRange[] ranges = tp.GetSelection();
      if (ranges == null || ranges.Length == 0) return false;
      string txt = ranges[0].GetText(120);
      if (string.IsNullOrWhiteSpace(txt)) return false;

      selected = txt;
      try {
        Rect[] rects = ranges[0].GetBoundingRectangles();
        if (rects != null && rects.Length > 0) {
          bool hasRect = false;
          double minTop = double.MaxValue;
          double maxBottom = double.MinValue;
          double centerX = outX;
          foreach (Rect r in rects) {
            if (r.IsEmpty || r.Width <= 0) continue;
            if (!hasRect) {
              centerX = r.Left + r.Width / 2.0;
              hasRect = true;
            }
            if (r.Top < minTop) minTop = r.Top;
            if (r.Bottom > maxBottom) maxBottom = r.Bottom;
          }
          if (hasRect) {
            outX = (int)Math.Round(centerX);
            outY = (int)Math.Round(minTop);
            outBottom = (int)Math.Round(maxBottom);
          }
        }
      } catch {}
      return true;
    } catch {
      return false;
    }
  }

  private static string EscapeJson(string s) {
    StringBuilder sb = new StringBuilder(s.Length + 8);
    foreach (char ch in s) {
      switch (ch) {
        case '\\': sb.Append("\\\\"); break;
        case '"': sb.Append("\\\""); break;
        case '\n': sb.Append("\\n"); break;
        case '\r': sb.Append("\\r"); break;
        case '\t': sb.Append("\\t"); break;
        default:
          if (ch < 32) sb.AppendFormat("\\u{0:X4}", (int)ch);
          else sb.Append(ch);
          break;
      }
    }
    return sb.ToString();
  }

  private static void EmitJson(string text, int x, int y, int bottom) {
    string line = "{\"text\":\"" + EscapeJson(text) + "\",\"x\":" + x + ",\"y\":" + y + ",\"bottom\":" + bottom + "}";
    lock (_outLock) {
      Console.Out.WriteLine(line);
      Console.Out.Flush();
    }
  }
}
'@

Add-Type -TypeDefinition $code -ReferencedAssemblies @('UIAutomationClient', 'UIAutomationTypes', 'System.Windows.Forms', 'WindowsBase')

if (-not $CompileOnly) {
  [OzSelectionMonitor]::Run($IgnorePid)
}
