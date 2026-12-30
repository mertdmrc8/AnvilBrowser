$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$exePath = Join-Path $repoRoot "target\release\anvil-browser.exe"

if (-not (Test-Path -LiteralPath $exePath)) {
    throw "Release binary not found at: $exePath"
}

Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class AnvilSmokeWin32 {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    private const uint TH32CS_SNAPPROCESS = 0x00000002;
    private static readonly IntPtr INVALID_HANDLE_VALUE = new IntPtr(-1);

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct PROCESSENTRY32W {
        public uint dwSize;
        public uint cntUsage;
        public uint th32ProcessID;
        public IntPtr th32DefaultHeapID;
        public uint th32ModuleID;
        public uint cntThreads;
        public uint th32ParentProcessID;
        public int pcPriClassBase;
        public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
        public string szExeFile;
    }

    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetClassName(IntPtr hWnd, StringBuilder lpClassName, int nMaxCount);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool PostMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr CreateToolhelp32Snapshot(uint dwFlags, uint th32ProcessID);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool Process32FirstW(IntPtr hSnapshot, ref PROCESSENTRY32W lppe);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool Process32NextW(IntPtr hSnapshot, ref PROCESSENTRY32W lppe);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CloseHandle(IntPtr hObject);

    public static IntPtr FindMainWindowForPid(uint targetPid, string expectedClass) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hWnd, lParam) => {
            uint pid;
            GetWindowThreadProcessId(hWnd, out pid);
            if (pid != targetPid) return true;
            if (!IsWindowVisible(hWnd)) return true;
            var cls = new StringBuilder(128);
            GetClassName(hWnd, cls, cls.Capacity);
            if (cls.ToString() == expectedClass) {
                found = hWnd;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    public static uint[] GetDescendantProcessIdsByName(uint rootPid, string targetExeName) {
        var childrenMap = new Dictionary<uint, List<uint>>();
        var names = new Dictionary<uint, string>();

        IntPtr snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if (snap == INVALID_HANDLE_VALUE) {
            return new uint[0];
        }
        try {
            var pe = new PROCESSENTRY32W();
            pe.dwSize = (uint)Marshal.SizeOf(typeof(PROCESSENTRY32W));
            if (Process32FirstW(snap, ref pe)) {
                do {
                    names[pe.th32ProcessID] = pe.szExeFile ?? "";
                    List<uint> list;
                    if (!childrenMap.TryGetValue(pe.th32ParentProcessID, out list)) {
                        list = new List<uint>();
                        childrenMap[pe.th32ParentProcessID] = list;
                    }
                    list.Add(pe.th32ProcessID);
                } while (Process32NextW(snap, ref pe));
            }
        } finally {
            CloseHandle(snap);
        }

        var visited = new HashSet<uint>();
        var queue = new Queue<uint>();
        var matches = new List<uint>();
        queue.Enqueue(rootPid);
        visited.Add(rootPid);

        while (queue.Count > 0) {
            uint current = queue.Dequeue();
            List<uint> children;
            if (!childrenMap.TryGetValue(current, out children)) continue;
            foreach (uint child in children) {
                if (!visited.Add(child)) continue;
                queue.Enqueue(child);
                string exe;
                if (names.TryGetValue(child, out exe) &&
                    string.Equals(exe, targetExeName, StringComparison.OrdinalIgnoreCase)) {
                    matches.Add(child);
                }
            }
        }
        return matches.ToArray();
    }
}
"@

$launchTime = (Get-Date).AddSeconds(-1)
$proc = Start-Process -FilePath $exePath -ArgumentList "--private" -PassThru
$targetHwnd = [IntPtr]::Zero
$cleanExit = $false
$wv2Pids = @()

try {
    $deadline = (Get-Date).AddSeconds(8)
    while ((Get-Date) -lt $deadline) {
        if ($proc.HasExited) {
            throw "anvil-browser.exe exited prematurely with code $($proc.ExitCode)"
        }
        $hwnd = [AnvilSmokeWin32]::FindMainWindowForPid([uint32]$proc.Id, "AnvilBrowserPrivateWindow")
        if ($hwnd -eq [IntPtr]::Zero) {
            $hwnd = [AnvilSmokeWin32]::FindMainWindowForPid([uint32]$proc.Id, "AnvilBrowserMainWindow")
        }
        if ($hwnd -ne [IntPtr]::Zero) {
            $targetHwnd = $hwnd
            break
        }
        Start-Sleep -Milliseconds 100
    }

    if ($targetHwnd -eq [IntPtr]::Zero) {
        throw "Timed out waiting for visible AnvilBrowserPrivateWindow/AnvilBrowserMainWindow (PID $($proc.Id)) within 8 seconds."
    }

    $wv2Deadline = (Get-Date).AddSeconds(6)
    while ((Get-Date) -lt $wv2Deadline) {
        if ($proc.HasExited) {
            throw "anvil-browser.exe exited while waiting for WebView2 runtime with code $($proc.ExitCode)"
        }
        $wv2Pids = @([AnvilSmokeWin32]::GetDescendantProcessIdsByName([uint32]$proc.Id, "msedgewebview2.exe"))
        if ($wv2Pids.Count -gt 0) {
            break
        }
        Start-Sleep -Milliseconds 200
    }

    if ($wv2Pids.Count -eq 0) {
        throw "No msedgewebview2.exe child process detected for AnvilBrowser PID $($proc.Id) within 6 seconds."
    }

    Start-Sleep -Seconds 2
    if ($proc.HasExited) {
        throw "anvil-browser.exe exited during 2-second stability window with code $($proc.ExitCode)"
    }
    if (-not [AnvilSmokeWin32]::IsWindowVisible($targetHwnd)) {
        throw "AnvilBrowserMainWindow HWND $targetHwnd is no longer visible after stability window."
    }

    $wv2Pids = @([AnvilSmokeWin32]::GetDescendantProcessIdsByName([uint32]$proc.Id, "msedgewebview2.exe"))
    if ($wv2Pids.Count -eq 0) {
        throw "WebView2 child process exited unexpectedly during stability window for PID $($proc.Id)."
    }

    $titleSb = New-Object System.Text.StringBuilder 256
    [void][AnvilSmokeWin32]::GetWindowText($targetHwnd, $titleSb, $titleSb.Capacity)
    $rect = New-Object AnvilSmokeWin32+RECT
    [void][AnvilSmokeWin32]::GetWindowRect($targetHwnd, [ref]$rect)

    $w = $rect.Right - $rect.Left
    $h = $rect.Bottom - $rect.Top
    Write-Output "Window detected (visible): PID=$($proc.Id) HWND=$targetHwnd Title='$($titleSb.ToString())' Rect=($($rect.Left),$($rect.Top),${w}x${h}) WebView2Children=$($wv2Pids.Count)"

    if ($w -le 0 -or $h -le 0) {
        throw "Invalid window dimensions: ${w}x${h}"
    }

    # WM_CLOSE = 0x0010
    $posted = [AnvilSmokeWin32]::PostMessage($targetHwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $posted) {
        throw "PostMessage(WM_CLOSE) failed for HWND $targetHwnd"
    }

    $exited = $proc.WaitForExit(5000)
    if (-not $exited) {
        throw "Process PID $($proc.Id) did not exit within 5 seconds after WM_CLOSE."
    }

    $exitCode = $proc.ExitCode
    if ($exitCode -ne 0) {
        throw "Process exited with non-zero code: $exitCode"
    }

    $cleanExit = $true
    Write-Output "Smoke test PASSED: visible window, $($wv2Pids.Count) WebView2 child process(es), clean exit code 0."
} finally {
    if (-not $proc.HasExited) {
        try {
            & taskkill.exe /T /F /PID $proc.Id 2>&1 | Out-Null
        } catch {}
    }
    if (-not $cleanExit -and $wv2Pids.Count -gt 0) {
        foreach ($childPid in $wv2Pids) {
            try {
                $childProc = Get-Process -Id $childPid -ErrorAction SilentlyContinue
                if ($childProc -and $childProc.ProcessName -eq "msedgewebview2" -and $childProc.StartTime -ge $launchTime) {
                    & taskkill.exe /T /F /PID $childPid 2>&1 | Out-Null
                }
            } catch {}
        }
    }
}
