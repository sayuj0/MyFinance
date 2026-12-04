$myFinanceRoot = Split-Path $PSScriptRoot -Parent
$myFinanceTooling = Join-Path $myFinanceRoot '.tooling'
$myFinanceNode = Get-ChildItem -LiteralPath $myFinanceTooling -Directory -Filter 'node-v24.*-win-x64' |
    Sort-Object { [version]($_.Name -replace '^node-v(.*)-win-x64$', '$1') } -Descending |
    Select-Object -First 1
if (-not $myFinanceNode) { throw 'Node.js 24 is missing from .tooling.' }
$env:CARGO_HOME = Join-Path $myFinanceTooling 'cargo'
$env:RUSTUP_HOME = Join-Path $myFinanceTooling 'rustup'
$myFinanceCargo = Join-Path $env:CARGO_HOME 'bin'
if (-not (Test-Path -LiteralPath (Join-Path $myFinanceCargo 'cargo.exe'))) {
    throw 'Rust is missing from .tooling.'
}
$env:Path = "$($myFinanceNode.FullName);$myFinanceCargo;$env:Path"
