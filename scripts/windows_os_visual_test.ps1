# Test visivo OS reale su runner Windows: avvia app-desktop come farebbe
# l'utente (nessun flag screenshot), verifica assenza di finestra console,
# cattura lo schermo con System.Drawing, simula hover mouse sulla prima
# scheda (SendInput via user32 mouse_event) e ricattura.
# Uso: windows_os_visual_test.ps1 <exe> <fixture-dir> <out-dir>
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$Fixture,
    [Parameter(Mandatory = $true)][string]$OutDir
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class Win32 {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, IntPtr extra);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
}
"@

New-Item -ItemType Directory -Force $OutDir | Out-Null
$proc = Start-Process -FilePath $Exe -ArgumentList '--folder', $Fixture -PassThru
try {
    # Attendi finestra principale visibile.
    $deadline = (Get-Date).AddSeconds(60)
    while (-not $proc.MainWindowHandle -or $proc.MainWindowHandle -eq 0) {
        if ($proc.HasExited) { throw "app uscita subito con codice $($proc.ExitCode)" }
        if ((Get-Date) -gt $deadline) { throw 'finestra principale non apparsa in 60s' }
        Start-Sleep -Milliseconds 500
        $proc.Refresh()
    }
    Start-Sleep -Seconds 3  # scan + miniature
    $hwnd = $proc.MainWindowHandle
    [Win32]::ShowWindow($hwnd, 3) | Out-Null  # SW_MAXIMIZE
    [Win32]::SetForegroundWindow($hwnd) | Out-Null
    Start-Sleep -Seconds 2

    # Nessuna finestra console del processo: enumera top-level visibili.
    $consoleFound = $false
    $titles = @()
    $cb = [Win32+EnumProc]{
        param($h, $l)
        $pidOfWin = 0
        [Win32]::GetWindowThreadProcessId($h, [ref]$pidOfWin) | Out-Null
        if ($pidOfWin -eq $proc.Id -and [Win32]::IsWindowVisible($h)) {
            $cls = New-Object Text.StringBuilder 256
            [Win32]::GetClassName($h, $cls, 256) | Out-Null
            $txt = New-Object Text.StringBuilder 256
            [Win32]::GetWindowText($h, $txt, 256) | Out-Null
            $script:titles += "$($cls.ToString()) :: $($txt.ToString())"
            if ($cls.ToString() -eq 'ConsoleWindowClass') { $script:consoleFound = $true }
        }
        return $true
    }
    [Win32]::EnumWindows($cb, [IntPtr]::Zero) | Out-Null
    Write-Host "Finestre visibili del processo: $($titles -join ' | ')"
    if ($consoleFound) { throw 'FINESTRA CONSOLE RILEVATA accanto alla GUI' }
    Write-Host 'OK nessuna finestra console'

    function Save-Screen([string]$Path) {
        $bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds
        $bmp = New-Object Drawing.Bitmap $bounds.Width, $bounds.Height
        $gfx = [Drawing.Graphics]::FromImage($bmp)
        $gfx.CopyFromScreen($bounds.Location, [Drawing.Point]::Empty, $bounds.Size)
        $bmp.Save($Path, [Drawing.Imaging.ImageFormat]::Png)
        $gfx.Dispose(); $bmp.Dispose()
        Write-Host "screenshot OS: $Path ($($bounds.Width)x$($bounds.Height))"
    }

    Save-Screen (Join-Path $OutDir '03-os-grid.png')

    # Hover mouse reale sulla scheda video (terza: audio, immagine, video
    # in ordine alfabetico): coordinate relative alla finestra massimizzata.
    $rect = New-Object Win32+RECT
    [Win32]::GetWindowRect($hwnd, [ref]$rect) | Out-Null
    # Centro immagine terza scheda: x 368..536, y circa 157..252
    # (barra titolo + pannello superiore + miniatura 95 px).
    $x = $rect.L + 452
    $y = $rect.T + 205
    [Win32]::mouse_event(0x8001, [int]($x * 65535 / [Windows.Forms.Screen]::PrimaryScreen.Bounds.Width), [int]($y * 65535 / [Windows.Forms.Screen]::PrimaryScreen.Bounds.Height), 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 2600  # frame hover avanzato, diverso da thumbnail
    Save-Screen (Join-Path $OutDir '04-os-hover.png')
    # Il ciclo hover (5 frame, 0,6 s ciascuno) puo' ricadere sul frame
    # blu della thumbnail statica: se lo shot e' identico alla griglia,
    # ricattura dopo 700 ms sul frame successivo del ciclo.
    $gridHash = (Get-FileHash (Join-Path $OutDir '03-os-grid.png')).Hash
    $hoverHash = (Get-FileHash (Join-Path $OutDir '04-os-hover.png')).Hash
    if ($gridHash -eq $hoverHash) {
        Write-Host 'hover coincidente con thumbnail: ricattura sul frame successivo'
        Start-Sleep -Milliseconds 700
        Save-Screen (Join-Path $OutDir '04-os-hover.png')
    }
}
finally {
    if (-not $proc.HasExited) { $proc.Kill() }
}
Write-Host 'OS visual test completato'
