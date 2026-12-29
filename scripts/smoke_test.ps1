$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$exePath = Join-Path $repoRoot "target\release\anvil-browser.exe"

if (-not (Test-Path -LiteralPath $exePath)) {
    throw "Release binary not found at: $exePath"
}

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class AnvilSmokeWin32 {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetClassName(IntPtr hWnd, StringBuilder lpClassName, int nMaxCount);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool PostMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    public static IntPtr FindMainWindowForPid(uint targetPid, string expectedClass) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hWnd, lParam) => {
            uint pid;
            GetWindowThreadProcessId(hWnd, out pid);
            if (pid != targetPid) return true;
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
}
"@

$proc = Start-Process -FilePath $exePath -ArgumentList "--private" -PassThru
$targetHwnd = [IntPtr]::Zero

try {
    $deadline = (Get-Date).AddSeconds(8)
    while ((Get-Date) -lt $deadline) {
        if ($proc.HasExited) {
            throw "anvil-browser.exe exited prematurely with code $($proc.ExitCode)"
        }
        $hwnd = [AnvilSmokeWin32]::FindMainWindowForPid([uint32]$proc.Id, "AnvilBrowserMainWindow")
        if ($hwnd -ne [IntPtr]::Zero) {
            $targetHwnd = $hwnd
            break
        }
        Start-Sleep -Milliseconds 100
    }

    if ($targetHwnd -eq [IntPtr]::Zero) {
        throw "Timed out waiting for AnvilBrowserMainWindow (PID $($proc.Id)) within 8 seconds."
    }

    Start-Sleep -Seconds 2
    if ($proc.HasExited) {
        throw "anvil-browser.exe exited during 2-second stability window with code $($proc.ExitCode)"
    }

    $titleSb = New-Object System.Text.StringBuilder 256
    [void][AnvilSmokeWin32]::GetWindowText($targetHwnd, $titleSb, $titleSb.Capacity)
    $rect = New-Object AnvilSmokeWin32+RECT
    [void][AnvilSmokeWin32]::GetWindowRect($targetHwnd, [ref]$rect)

    $w = $rect.Right - $rect.Left
    $h = $rect.Bottom - $rect.Top
    Write-Output "Window detected: PID=$($proc.Id) HWND=$targetHwnd Title='$($titleSb.ToString())' Rect=($($rect.Left),$($rect.Top),${w}x${h})"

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

    Write-Output "Smoke test PASSED: clean exit code 0."
} finally {
    if (-not $proc.HasExited) {
        try { $proc.Kill() } catch {}
    }
}
