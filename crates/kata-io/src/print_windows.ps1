$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
try {
    Add-Type -AssemblyName System.Drawing
    $job = [IO.File]::ReadAllText($env:KATA_PRINT_JOB) | ConvertFrom-Json
    $doc = New-Object Drawing.Printing.PrintDocument
    $doc.DocumentName = $job.title
    # The usual one shows a window of its own.
    $doc.PrintController = New-Object Drawing.Printing.StandardPrintController
    $set = $doc.PrinterSettings
    if ($job.printer) { $set.PrinterName = $job.printer }
    if (-not $set.IsValid) { throw 'the printer cannot be found' }
    if ($job.file) {
        $set.PrintToFile = $true
        $set.PrintFileName = $job.file
    }
    $sheets = @($job.sheets)
    if ($job.copies -gt 1) {
        if ($set.MaximumCopies -ge $job.copies) {
            $set.Copies = [int16]$job.copies
            $set.Collate = $job.collate
        } elseif ($job.collate) {
            $sheets = @(for ($n = 0; $n -lt $job.copies; $n++) { $sheets })
        } else {
            $sheets = @(foreach ($s in $sheets) { for ($n = 0; $n -lt $job.copies; $n++) { $s } })
        }
    }
    if ($set.CanDuplex) { $set.Duplex = $job.duplex }
    $page = $doc.DefaultPageSettings
    $page.Color = $job.color
    if ($job.paper) {
        $wanted = $job.paper
        $size = @($set.PaperSizes | Where-Object {
            [Math]::Abs($_.Width - $wanted.width) -le 4 -and
            [Math]::Abs($_.Height - $wanted.height) -le 4
        })[0]
        if (-not $size) {
            $size = New-Object Drawing.Printing.PaperSize 'Custom', $wanted.width, $wanted.height
        }
        $page.PaperSize = $size
    }
    # A list, because the parts below cannot change plain variables of this one.
    $state = @{ at = 0 }
    $doc.add_QueryPageSettings({
        param($from, $e)
        $e.PageSettings.Landscape = $sheets[$state.at].landscape
    })
    $doc.add_PrintPage({
        param($from, $e)
        $sheet = $sheets[$state.at]
        $g = $e.Graphics
        $left = $e.PageSettings.HardMarginX
        $top = $e.PageSettings.HardMarginY
        # Places count from the part of the paper that can be printed on.
        $g.TranslateTransform(-$left, -$top)
        if ($job.whole) { $left = 0; $top = 0 }
        $width = $e.PageBounds.Width - 2 * $left
        $height = $e.PageBounds.Height - 2 * $top
        $g.InterpolationMode = 'HighQualityBicubic'
        foreach ($p in @($sheet.pages)) {
            $cellW = $width / $sheet.columns
            $cellH = $height / $sheet.rows
            $scale = [Math]::Min($cellW / $p.width, $cellH / $p.height)
            $w = $p.width * $scale
            $h = $p.height * $scale
            $x = $left + $cellW * $p.column + ($cellW - $w) / 2
            $y = $top + $cellH * $p.row + ($cellH - $h) / 2
            $image = [Drawing.Image]::FromFile($p.file)
            try {
                $place = New-Object Drawing.RectangleF $x, $y, $w, $h
                $g.DrawImage($image, $place)
            } finally {
                $image.Dispose()
            }
        }
        $state.at++
        $e.HasMorePages = $state.at -lt $sheets.Count
    })
    $doc.Print()
} catch {
    [Console]::Error.WriteLine($_.Exception.GetBaseException().Message)
    exit 1
}
