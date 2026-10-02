<#
.SYNOPSIS
  Fetch NES test ROMs into tools/tests (gitignored).

  - christopherpow/nes-test-roms -> $NES_TESTS_DIR/nes-test-roms  (blargg suites, nestest, mmc3_test_2,
                                                                  sprite tests, dmc_dma_during_read4, ...)
  - 100thCoin/AccuracyCoin       -> $NES_TESTS_DIR/AccuracyCoin
  - SingleStepTests/65x02        -> $NES_TESTS_DIR/65x02          (nes6502 JSON, large; only with -SingleStep)

.PARAMETER TestsDir
  Defaults to $env:NES_TESTS_DIR, else <repo>/tools/tests.
#>
[CmdletBinding()]
param(
    [string]$TestsDir = $(if ($env:NES_TESTS_DIR) { $env:NES_TESTS_DIR } else { Join-Path $PSScriptRoot '..\tools\tests' }),
    [switch]$SingleStep
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $TestsDir | Out-Null
$TestsDir = (Resolve-Path $TestsDir).Path

function Clone-OrPull($url, $dest, [switch]$Sparse, [string]$SparsePath) {
    if (Test-Path (Join-Path $dest '.git')) {
        Write-Host "updating $dest"
        git -C $dest pull -q --ff-only
    } elseif ($Sparse) {
        Write-Host "cloning $url ($SparsePath) -> $dest"
        git clone -q --depth 1 --filter=blob:none --sparse $url $dest
        git -C $dest sparse-checkout set $SparsePath
    } else {
        Write-Host "cloning $url -> $dest"
        git clone -q --depth 1 $url $dest
    }
}

Clone-OrPull 'https://github.com/christopherpow/nes-test-roms.git' (Join-Path $TestsDir 'nes-test-roms')
Clone-OrPull 'https://github.com/100thCoin/AccuracyCoin.git'       (Join-Path $TestsDir 'AccuracyCoin')
if ($SingleStep) {
    Clone-OrPull 'https://github.com/SingleStepTests/65x02.git' (Join-Path $TestsDir '65x02') -Sparse -SparsePath 'nes6502'
}

Write-Host ""
Write-Host "done. set:  `$env:NES_TESTS_DIR = `"$TestsDir`""
