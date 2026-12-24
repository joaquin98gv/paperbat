<#
.SYNOPSIS
  Reproducible benchmark suite for Quinti CLI (Windows x64 --release).
.DESCRIPTION
  Generates a fresh 10-page sample PDF in a temporary directory, warms the OS file
  cache once, then measures the median wall-clock latency across 3 runs for each
  pure-Rust PDF operation.
.EXAMPLE
  .\docs\bench.ps1
  .\docs\bench.ps1 -Bin .\target\release\quinti.exe
#>
param(
    [string]$Bin = ""
)

$ErrorActionPreference = "Stop"

if (-not $Bin) {
    $candidates = @(
        (Join-Path $PSScriptRoot "..\release\quinti-cli.exe"),
        (Join-Path $PSScriptRoot "..\target\release\quinti.exe")
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) { $Bin = (Resolve-Path $c).Path; break }
    }
}

if (-not $Bin -or -not (Test-Path $Bin)) {
    throw "Could not find quinti binary. Build with 'cargo build --release -p quinti-cli' or pass -Bin <path>."
}

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("quinti-bench-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $tmp | Out-Null

try {
    $sample10 = Join-Path $tmp "sample10.pdf"
    $sample5  = Join-Path $tmp "sample5.pdf"
    & $Bin sample -o $sample10 --pages 10 | Out-Null
    & $Bin sample -o $sample5  --pages 5  | Out-Null

    function Measure-Median {
        param(
            [string]$Label,
            [scriptblock]$Action,
            [int]$Runs = 3
        )
        # Warm-up run
        & $Action | Out-Null
        $times = @()
        for ($i = 0; $i -lt $Runs; $i++) {
            $sw = [System.Diagnostics.Stopwatch]::StartNew()
            & $Action | Out-Null
            $sw.Stop()
            $times += [math]::Round($sw.Elapsed.TotalMilliseconds, 1)
        }
        $sorted = $times | Sort-Object
        $median = $sorted[[int][math]::Floor($sorted.Count / 2)]
        [pscustomobject]@{
            Operation = $Label
            MedianMs  = $median
            RunsMs    = ($times -join ", ")
        }
    }

    $imgDir = Join-Path $tmp "pages"
    New-Item -ItemType Directory -Path $imgDir | Out-Null

    $results = @(
        (Measure-Median "Inspect 10-page PDF (JSON)" {
            & $Bin inspect $sample10 --json
        })
        (Measure-Median "Preflight print audit (10 pages)" {
            & $Bin preflight $sample10 --json
        })
        (Measure-Median "Export 10-page PDF -> Word (.docx)" {
            & $Bin export-docx $sample10 -o (Join-Path $tmp "out.docx")
        })
        (Measure-Median "Export 10-page PDF -> Markdown (.md)" {
            & $Bin export-md $sample10 -o (Join-Path $tmp "out.md")
        })
        (Measure-Median "Render page 1 to 150 DPI PNG (hayro)" {
            & $Bin to-images $sample10 -o $imgDir --format png --dpi 150 --pages "1"
        })
        (Measure-Median "Offline extractive summary (10 pages)" {
            & $Bin summary $sample10 --json
        })
        (Measure-Median "Merge 15 pages (10 + 5)" {
            & $Bin merge -o (Join-Path $tmp "merged.pdf") $sample10 $sample5
        })
        (Measure-Median "Compress 10-page PDF (balanced)" {
            & $Bin compress $sample10 -o (Join-Path $tmp "compressed.pdf") --preset balanced
        })
        (Measure-Median "AES-256 encrypt 10-page PDF" {
            & $Bin protect $sample10 -p "bench-pass" -o (Join-Path $tmp "locked.pdf")
        })
    )

    Write-Output "Quinti CLI Benchmark (median of 3 runs, Windows x64 --release)"
    Write-Output "Binary: $Bin ($([math]::Round((Get-Item $Bin).Length / 1MB, 2)) MB)"
    Write-Output ""
    $results | Format-Table -AutoSize
}
finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
