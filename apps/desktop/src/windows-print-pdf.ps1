$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Runtime.WindowsRuntime
# The job: {title, path, paper, landscape, width, height, dpi}. The PDF at `path` is SAM's own printout of the view.
$job = [Console]::In.ReadToEnd() | ConvertFrom-Json
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
$null = [Windows.Data.Pdf.PdfDocument, Windows.Data.Pdf, ContentType = WindowsRuntime]
$null = [Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Storage.Streams, ContentType = WindowsRuntime]
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
} | Select-Object -First 1
$asActionTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction'
} | Select-Object -First 1
function Wait-Operation($operation, [Type]$type) {
    $task = $asTask.MakeGenericMethod($type).Invoke($null, @($operation))
    $null = $task.Wait(-1)
    $task.Result
}
function Wait-Action($action) {
    $task = $asActionTask.Invoke($null, @($action))
    $null = $task.Wait(-1)
}
$file = Wait-Operation ([Windows.Storage.StorageFile]::GetFileFromPathAsync([string]$job.path)) ([Windows.Storage.StorageFile])
$pdf = Wait-Operation ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument])
$count = [int]$pdf.PageCount
if ($count -lt 1) { throw 'The printout has no pages.' }
$document = [System.Drawing.Printing.PrintDocument]::new()
$dialog = [System.Windows.Forms.PrintDialog]::new()
$images = @{}
try {
    $document.DocumentName = [string]$job.title
    $document.PrintController = [System.Drawing.Printing.StandardPrintController]::new()
    if ($job.printer) {
        $document.PrinterSettings.PrinterName = [string]$job.printer
        if (-not $document.PrinterSettings.IsValid) { $document.PrinterSettings.PrinterName = ([System.Drawing.Printing.PrinterSettings]::new()).PrinterName }
    }
    $document.PrinterSettings.MinimumPage = 1
    $document.PrinterSettings.MaximumPage = $count
    $document.PrinterSettings.FromPage = 1
    $document.PrinterSettings.ToPage = $count
    $dialog.Document = $document
    $dialog.AllowSomePages = $true
    $dialog.AllowSelection = $false
    $dialog.AllowCurrentPage = $false
    $dialog.AllowPrintToFile = $false
    $dialog.UseEXDialog = $true
    if ($dialog.ShowDialog() -ne [System.Windows.Forms.DialogResult]::OK) {
        [Console]::Out.WriteLine('Cancel')
        exit 0
    }
    $paper = $document.PrinterSettings.PaperSizes | Where-Object { $_.RawKind -eq $job.paper } | Select-Object -First 1
    if ($null -eq $paper) { throw 'The selected printer does not offer the page setup paper size.' }
    $document.DefaultPageSettings.PaperSize = $paper
    $document.DefaultPageSettings.Landscape = [bool]$job.landscape
    $first = 1
    $last = $count
    if ($document.PrinterSettings.PrintRange -eq [System.Drawing.Printing.PrintRange]::SomePages) {
        $first = $document.PrinterSettings.FromPage
        $last = $document.PrinterSettings.ToPage
    }
    if ($first -lt 1 -or $last -lt $first -or $last -gt $count) {
        throw 'Choose a page range within the preview.'
    }
    # Each page of SAM's PDF is drawn at the printer resolution SAM asks for, on the same page size.
    for ($n = $first; $n -le $last; $n++) {
        $page = $pdf.GetPage([uint32]($n - 1))
        try {
            $stream = [Windows.Storage.Streams.InMemoryRandomAccessStream]::new()
            $options = [Windows.Data.Pdf.PdfPageRenderOptions]::new()
            $options.DestinationWidth = [uint32]([double]$job.width / 72.0 * [double]$job.dpi)
            $options.DestinationHeight = [uint32]([double]$job.height / 72.0 * [double]$job.dpi)
            Wait-Action ($page.RenderToStreamAsync($stream, $options))
            $stream.Seek(0)
            $images[$n] = [System.Drawing.Image]::FromStream([System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($stream))
        } finally {
            $page.Dispose()
        }
    }
    $state = @{ Page = $first }
    $pageHandler = {
        param($source, $page)
        $canvas = $page.Graphics
        $canvas.PageUnit = [System.Drawing.GraphicsUnit]::Point
        $canvas.TranslateTransform(-$page.PageSettings.HardMarginX * 0.72, -$page.PageSettings.HardMarginY * 0.72)
        $canvas.DrawImage($images[$state.Page], [single]0, [single]0, [single]$job.width, [single]$job.height)
        $state.Page++
        $page.HasMorePages = $state.Page -le $last
    }.GetNewClosure()
    $document.add_PrintPage($pageHandler)
    $document.Print()
    [Console]::Out.WriteLine("Printed:$($last - $first + 1)")
} finally {
    foreach ($image in $images.Values) { $image.Dispose() }
    $dialog.Dispose()
    $document.Dispose()
}
