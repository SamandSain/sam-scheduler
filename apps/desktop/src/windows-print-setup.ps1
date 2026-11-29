# File > Print Setup (r17): Windows' own Print Setup box (comdlg32 PrintDlg with PD_PRINTSETUP), the box the reference opens.
# Input on stdin: {"printer": name or null, "landscape": bool, "paper": Windows paper number or 0}.
# Output: "Cancel", or {"printer", "landscape", "paper", "paperName"} as chosen.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SamPrintSetup {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public class PRINTDLG {
        public int lStructSize;
        public IntPtr hwndOwner;
        public IntPtr hDevMode;
        public IntPtr hDevNames;
        public IntPtr hDC;
        public int Flags;
        public short nFromPage;
        public short nToPage;
        public short nMinPage;
        public short nMaxPage;
        public short nCopies;
        public IntPtr hInstance;
        public IntPtr lCustData;
        public IntPtr lpfnPrintHook;
        public IntPtr lpfnSetupHook;
        public IntPtr lpPrintTemplateName;
        public IntPtr lpSetupTemplateName;
        public IntPtr hPrintTemplate;
        public IntPtr hSetupTemplate;
    }
    [DllImport("comdlg32.dll", CharSet = CharSet.Unicode, EntryPoint = "PrintDlgW")]
    public static extern bool PrintDlg([In, Out] PRINTDLG pd);
    [DllImport("kernel32.dll")]
    public static extern IntPtr GlobalFree(IntPtr handle);
}
'@
$job = [Console]::In.ReadToEnd() | ConvertFrom-Json
$settings = New-Object System.Drawing.Printing.PrinterSettings
if ($job.printer) {
    $settings.PrinterName = [string]$job.printer
    if (-not $settings.IsValid) { $settings = New-Object System.Drawing.Printing.PrinterSettings }
}
$page = $settings.DefaultPageSettings
$page.Landscape = [bool]$job.landscape
if ($job.paper) {
    foreach ($size in $settings.PaperSizes) {
        if ($size.RawKind -eq [int]$job.paper) { $page.PaperSize = $size; break }
    }
}
$dialog = New-Object SamPrintSetup+PRINTDLG
$dialog.lStructSize = [System.Runtime.InteropServices.Marshal]::SizeOf($dialog)
$dialog.hDevMode = $settings.GetHdevmode($page)
$dialog.hDevNames = $settings.GetHdevnames()
$dialog.Flags = 0x40 # PD_PRINTSETUP
if (-not [SamPrintSetup]::PrintDlg($dialog)) {
    [void][SamPrintSetup]::GlobalFree($dialog.hDevMode)
    [void][SamPrintSetup]::GlobalFree($dialog.hDevNames)
    [Console]::Out.Write('Cancel')
    exit 0
}
$settings.SetHdevnames($dialog.hDevNames)
$settings.SetHdevmode($dialog.hDevMode)
$chosen = $settings.DefaultPageSettings
$chosen.SetHdevmode($dialog.hDevMode)
[void][SamPrintSetup]::GlobalFree($dialog.hDevMode)
[void][SamPrintSetup]::GlobalFree($dialog.hDevNames)
[Console]::Out.Write((ConvertTo-Json -Compress @{
    printer = $settings.PrinterName
    landscape = [bool]$chosen.Landscape
    paper = [int]$chosen.PaperSize.RawKind
    paperName = [string]$chosen.PaperSize.PaperName
}))
