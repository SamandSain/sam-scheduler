# Keep this a plain script: advanced-function binding would consume Cargo's -p flags.
$CargoArguments = $args
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
# Uses the Rust toolchain from SAM_RUST_BIN (a folder holding cargo.exe and rustc.exe) when set, otherwise the one on PATH
# (rustup picks the version pinned in rust-toolchain.toml). All cache and build writes stay in this project's.local folder.
$compilerRoot = $env:SAM_RUST_BIN
$env:CARGO_HOME = Join-Path $projectRoot '.local\cargo'
$env:CARGO_TARGET_DIR = Join-Path $projectRoot '.local\target'
$env:TEMP = Join-Path $projectRoot '.local\tmp'
$env:TMP = $env:TEMP
if ($compilerRoot) {
    $env:RUSTC = Join-Path $compilerRoot 'rustc.exe'
    $env:RUSTDOC = Join-Path $compilerRoot 'rustdoc.exe'
    $env:PATH = $compilerRoot + ';' + $env:PATH
    $cargo = Join-Path $compilerRoot 'cargo.exe'
} else { $cargo = 'cargo' }
$env:CARGO_TERM_COLOR = 'never'
New-Item -ItemType Directory -Force -Path $env:TEMP,$env:CARGO_HOME | Out-Null
Push-Location $projectRoot
try { & $cargo @CargoArguments; $result = $LASTEXITCODE }
finally { Pop-Location }
exit $result
