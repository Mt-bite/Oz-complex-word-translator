param(
  [int]$IgnorePid = 0,
  [switch]$CompileOnly
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$code = @'
using System;
using System.Collections.Generic;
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

  [DllImport("user32.dll", CharSet = CharSet.Auto)]
  private static extern int GetClassName(IntPtr hWnd, StringBuilder lpClassName, int nMaxCount);

  [DllImport("user32.dll")]
  private static extern short GetAsyncKeyState(int vKey);

  [DllImport("user32.dll")]
  private static extern uint GetClipboardSequenceNumber();

  [DllImport("user32.dll", SetLastError = true)]
  private static extern uint SendInput(uint nInputs, INPUT[] pInputs, int cbSize);

  private const uint INPUT_KEYBOARD = 1;
  private const uint KEYEVENTF_KEYUP = 0x0002;
  private const ushort VK_SHIFT = 0x10;
  private const ushort VK_CONTROL = 0x11;
  private const ushort VK_MENU = 0x12;
  private const ushort VK_LWIN = 0x5B;
  private const ushort VK_RWIN = 0x5C;
  private const ushort VK_C = 0x43;

  [StructLayout(LayoutKind.Sequential)]
  private struct MOUSEINPUT {
    public int dx;
    public int dy;
    public uint mouseData;
    public uint dwFlags;
    public uint time;
    public IntPtr dwExtraInfo;
  }

  [StructLayout(LayoutKind.Sequential)]
  private struct KEYBDINPUT {
    public ushort wVk;
    public ushort wScan;
    public uint dwFlags;
    public uint time;
    public IntPtr dwExtraInfo;
  }

  [StructLayout(LayoutKind.Sequential)]
  private struct HARDWAREINPUT {
    public uint uMsg;
    public ushort wParamL;
    public ushort wParamH;
  }

  [StructLayout(LayoutKind.Explicit)]
  private struct InputUnion {
    [FieldOffset(0)] public MOUSEINPUT mi;
    [FieldOffset(0)] public KEYBDINPUT ki;
    [FieldOffset(0)] public HARDWAREINPUT hi;
  }

  [StructLayout(LayoutKind.Sequential)]
  private struct INPUT {
    public uint type;
    public InputUnion u;
  }

  private static readonly HashSet<string> _copyBlockedProcs = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
    "windowsterminal", "wt", "cmd", "powershell", "pwsh", "conhost", "mintty",
    "alacritty", "wezterm-gui", "kitty", "hyper", "putty", "blender", "explorer"
  };

  private static readonly HashSet<string> _copyBlockedClasses = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
    "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"
  };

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

          int downX = _hasDown ? _downX : x;
          int downY = _hasDown ? _downY : y;
          _hasDown = false;
          _lastUpTicks = nowTicks;
          _lastUpX = x;
          _lastUpY = y;

          if (isDrag || isDoubleClick) {
            int seq = Interlocked.Increment(ref _seq);
            ThreadPool.QueueUserWorkItem(_ => TryReadSelection(seq, x, y, downX, downY));
          }
        }
      }
    }
    return CallNextHookEx(_hookId, nCode, wParam, lParam);
  }

  private static bool IsPointOnIgnoredProcess(int x, int y) {
    if (_ignorePid <= 0) return false;
    try {
      AutomationElement ptEl = AutomationElement.FromPoint(new System.Windows.Point(x, y));
      if (ptEl != null && ptEl.Current.ProcessId == _ignorePid) return true;
    } catch {}
    return false;
  }

  private static bool TryReadUiaSelection(int cursorX, int cursorY, int downX, int downY, ref string selected, ref int outX, ref int outY, ref int outBottom) {
    AutomationElement ptEl = null;
    try { ptEl = AutomationElement.FromPoint(new System.Windows.Point(cursorX, cursorY)); } catch {}
    if (ReadFromElementOrAncestors(ptEl, ref selected, ref outX, ref outY, ref outBottom)) return true;

    if (downX != cursorX || downY != cursorY) {
      AutomationElement downEl = null;
      try { downEl = AutomationElement.FromPoint(new System.Windows.Point(downX, downY)); } catch {}
      if (downEl != null && downEl != ptEl && ReadFromElementOrAncestors(downEl, ref selected, ref outX, ref outY, ref outBottom)) {
        return true;
      }
    }

    AutomationElement el = null;
    try { el = AutomationElement.FocusedElement; } catch {}
    if (el != null && el != ptEl && ReadFromElementOrAncestors(el, ref selected, ref outX, ref outY, ref outBottom)) {
      return true;
    }

    return ReadFromForegroundDocuments(cursorX, cursorY, ref selected, ref outX, ref outY, ref outBottom);
  }

  private static bool IsModifierHeld() {
    int[] keys = { VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN };
    foreach (int vk in keys) {
      if ((GetAsyncKeyState(vk) & 0x8000) != 0) return true;
    }
    return false;
  }

  private static bool CanUseCopyFallback(IntPtr fg, uint fgPid) {
    if (fg == IntPtr.Zero || fgPid == 0) return false;
    if (_ignorePid > 0 && (int)fgPid == _ignorePid) return false;
    if (IsModifierHeld()) return false;
    StringBuilder cls = new StringBuilder(64);
    if (GetClassName(fg, cls, cls.Capacity) > 0 && _copyBlockedClasses.Contains(cls.ToString())) return false;
    try {
      using (Process p = Process.GetProcessById((int)fgPid)) {
        if (_copyBlockedProcs.Contains(p.ProcessName)) return false;
      }
    } catch {
      return false;
    }
    return true;
  }

  private static string TryReadViaClipboardCopy(int seq, IntPtr fg, uint fgPid) {
    if (!CanUseCopyFallback(fg, fgPid)) return null;
    string copied = null;
    Thread sta = new Thread(() => {
      try {
        if (seq != Volatile.Read(ref _seq)) return;
        if (Clipboard.ContainsFileDropList() || Clipboard.ContainsImage()) return;

        bool hadText = Clipboard.ContainsText(TextDataFormat.UnicodeText);
        string prevText = null;
        if (hadText) {
          try { prevText = Clipboard.GetText(TextDataFormat.UnicodeText); } catch { return; }
        }

        uint seqBefore = GetClipboardSequenceNumber();
        INPUT[] inputs = new INPUT[4];
        inputs[0].type = INPUT_KEYBOARD;
        inputs[0].u.ki.wVk = VK_CONTROL;
        inputs[1].type = INPUT_KEYBOARD;
        inputs[1].u.ki.wVk = VK_C;
        inputs[2].type = INPUT_KEYBOARD;
        inputs[2].u.ki.wVk = VK_C;
        inputs[2].u.ki.dwFlags = KEYEVENTF_KEYUP;
        inputs[3].type = INPUT_KEYBOARD;
        inputs[3].u.ki.wVk = VK_CONTROL;
        inputs[3].u.ki.dwFlags = KEYEVENTF_KEYUP;

        if (SendInput(4, inputs, Marshal.SizeOf(typeof(INPUT))) != 4) return;

        bool changed = false;
        for (int i = 0; i < 12; i++) {
          Thread.Sleep(10);
          if (GetClipboardSequenceNumber() != seqBefore) {
            changed = true;
            break;
          }
        }
        if (!changed) return;

        for (int attempt = 0; attempt < 3; attempt++) {
          try {
            if (Clipboard.ContainsText(TextDataFormat.UnicodeText)) {
              copied = Clipboard.GetText(TextDataFormat.UnicodeText);
            }
            break;
          } catch {
            Thread.Sleep(8);
          }
        }

        for (int attempt = 0; attempt < 3; attempt++) {
          try {
            if (hadText && prevText != null) Clipboard.SetText(prevText, TextDataFormat.UnicodeText);
            else Clipboard.Clear();
            break;
          } catch {
            Thread.Sleep(8);
          }
        }
      } catch {}
    });
    sta.SetApartmentState(ApartmentState.STA);
    sta.IsBackground = true;
    sta.Start();
    sta.Join(400);
    return copied;
  }

  private static void TryReadSelection(int seq, int cursorX, int cursorY, int downX, int downY) {
    try {
      if (IsPointOnIgnoredProcess(downX, downY) || IsPointOnIgnoredProcess(cursorX, cursorY)) return;
      Thread.Sleep(75);
      if (seq != Volatile.Read(ref _seq)) return;

      IntPtr fg = GetForegroundWindow();
      uint fgPid = 0;
      if (fg != IntPtr.Zero) {
        GetWindowThreadProcessId(fg, out fgPid);
        if (_ignorePid > 0 && (int)fgPid == _ignorePid) return;
      }

      string selected = null;
      int outX = cursorX;
      int outY = cursorY;
      int outBottom = cursorY;

      bool found = TryReadUiaSelection(cursorX, cursorY, downX, downY, ref selected, ref outX, ref outY, ref outBottom);

      if (!found) {
        Thread.Sleep(45);
        if (seq != Volatile.Read(ref _seq)) return;
        found = TryReadUiaSelection(cursorX, cursorY, downX, downY, ref selected, ref outX, ref outY, ref outBottom);
      }

      if (!found) {
        string clip = TryReadViaClipboardCopy(seq, fg, fgPid);
        if (!string.IsNullOrWhiteSpace(clip)) {
          selected = clip;
          outX = (downX + cursorX) / 2;
          int minY = Math.Min(downY, cursorY);
          int maxY = Math.Max(downY, cursorY);
          outY = minY - 12;
          outBottom = maxY + 12;
          found = true;
        }
      }

      if (!found || string.IsNullOrWhiteSpace(selected)) return;
      EmitJson(selected, outX, outY, outBottom);
    } catch {
      // Ignore transient UIA failures from closing windows or non-UIA controls.
    }
  }

  private static bool ReadFromElementOrAncestors(AutomationElement start, ref string selected, ref int outX, ref int outY, ref int outBottom) {
    if (start == null) return false;
    AutomationElement cur = start;
    for (int depth = 0; depth < 40 && cur != null; depth++) {
      try {
        if (Automation.Compare(cur, AutomationElement.RootElement)) break;
        if (_ignorePid > 0 && cur.Current.ProcessId == _ignorePid) return false;
      } catch {
        break;
      }
      if (ReadFromElement(cur, ref selected, ref outX, ref outY, ref outBottom)) return true;
      try {
        cur = TreeWalker.RawViewWalker.GetParent(cur);
      } catch {
        break;
      }
    }
    return false;
  }

  private static bool ReadFromForegroundDocuments(int cursorX, int cursorY, ref string selected, ref int outX, ref int outY, ref int outBottom) {
    IntPtr fg = GetForegroundWindow();
    if (fg == IntPtr.Zero) return false;
    AutomationElement root = null;
    try { root = AutomationElement.FromHandle(fg); } catch {}
    if (root == null) return false;
    try {
      if (_ignorePid > 0 && root.Current.ProcessId == _ignorePid) return false;
      Condition cond = new OrCondition(
        new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Document),
        new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Pane),
        new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Edit)
      );
      AutomationElementCollection docs = root.FindAll(TreeScope.Descendants, cond);
      if (docs == null) return false;
      System.Windows.Point pt = new System.Windows.Point(cursorX, cursorY);
      foreach (AutomationElement doc in docs) {
        try {
          if (doc.Current.IsOffscreen) continue;
          Rect rect = doc.Current.BoundingRectangle;
          if (!rect.IsEmpty && !rect.Contains(pt)) continue;
        } catch {}
        if (ReadFromElement(doc, ref selected, ref outX, ref outY, ref outBottom)) return true;
      }
    } catch {}
    return false;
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
      TextPatternRange picked = null;
      string txt = null;
      foreach (TextPatternRange range in ranges) {
        if (range == null) continue;
        string candidate = range.GetText(120);
        if (!string.IsNullOrWhiteSpace(candidate)) {
          picked = range;
          txt = candidate;
          break;
        }
      }
      if (picked == null || string.IsNullOrWhiteSpace(txt)) return false;

      selected = txt;
      try {
        Rect[] rects = picked.GetBoundingRectangles();
        if (rects != null && rects.Length > 0) {
          bool hasRect = false;
          double minTop = double.MaxValue;
          double maxBottom = double.MinValue;
          double centerX = outX;
          foreach (Rect r in rects) {
            if (r.IsEmpty || r.Width <= 1 || r.Height <= 1) continue;
            if (r.Left < -8000 || r.Top < -8000 || r.Left > 16000 || r.Top > 16000) continue;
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
