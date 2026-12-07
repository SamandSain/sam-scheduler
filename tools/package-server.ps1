# Lays out the SAM Scheduler Server release zip from a built sam-server.exe (r25-server-setup). Run by the release
# commented, the guide for IT, the Linux service unit, the license and the third-party notices, and a manifest with the
# SHA-256 of each file. Signing sam-server.exe is a separate step that happens before this one.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Server,
    [Parameter(Mandatory)][string]$Release,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$BuildProvenanceSha256,
    [Parameter(Mandatory)][string]$Output,
    [string]$Runtime
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
$source = Split-Path -Parent $PSScriptRoot
$files = [ordered]@{
    'sam-server.exe'       = $Server
    'server.conf.example'  = Join-Path $source 'packaging\server\server.conf.example'
    'SERVER-SETUP.md'      = Join-Path $source 'docs\SERVER-SETUP.md'
    'sam-server.service'   = Join-Path $source 'packaging\server\sam-server.service'
    'THIRD-PARTY-NOTICES.md' = Join-Path $source 'THIRD-PARTY-NOTICES.md'
    'LICENSE'              = Join-Path $source 'LICENSE'
}
if ($Runtime) {
    $signature = Get-AuthenticodeSignature -LiteralPath $Runtime
    if ([IO.Path]::GetFileName($Runtime) -ine 'vcruntime140.dll' -or
        $signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '\bO=Microsoft Corporation(?:,|$)') {
        throw 'Use the signed Microsoft x64 Visual C++ Redistributable vcruntime140.dll.'
    }
    $files['vcruntime140.dll'] = $Runtime
}
$hashes = [ordered]@{}
foreach ($name in $files.Keys) {
    $file = Get-Item -LiteralPath $files[$name]
    if ($file.PSIsContainer -or !$file.Length) { throw "Invalid package input $name." }
    $hashes[$name] = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
}
$exeSignature = Get-AuthenticodeSignature -LiteralPath $Server
$manifest = [ordered]@{
    format = 1
    kind = 'sam-server'
    release = $Release
    build_provenance_sha256 = $BuildProvenanceSha256.ToLowerInvariant()
    server_signature = [string]$exeSignature.Status
    files = $hashes
}
$utf8 = [Text.UTF8Encoding]::new($false)
$fixedDate = [DateTimeOffset]::new(2000,1,1,0,0,0,[TimeSpan]::Zero)
$out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if (Test-Path -LiteralPath $out) { throw "$out already exists; a release package is never replaced." }
$pending = "$out.part"
$handle = [IO.File]::Open($pending,[IO.FileMode]::CreateNew)
try {
    $zip = [IO.Compression.ZipArchive]::new($handle,[IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($name in $files.Keys) {
            $entry = $zip.CreateEntry($name,[IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime = $fixedDate
            $entryStream = $entry.Open()
            try {
                $inputStream = [IO.File]::OpenRead((Get-Item -LiteralPath $files[$name]).FullName)
                try { $inputStream.CopyTo($entryStream) } finally { $inputStream.Dispose() }
            } finally { $entryStream.Dispose() }
        }
        $entry = $zip.CreateEntry('MANIFEST.json',[IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = $fixedDate
        $entryStream = $entry.Open()
        try {
            $bytes = $utf8.GetBytes(($manifest | ConvertTo-Json -Depth 4))
            $entryStream.Write($bytes,0,$bytes.Length)
        } finally { $entryStream.Dispose() }
    } finally { $zip.Dispose() }
} catch {
    $handle.Dispose()
    Remove-Item -LiteralPath $pending -Force -ErrorAction SilentlyContinue
    throw
}
$handle.Dispose()
Move-Item -LiteralPath $pending -Destination $out
Write-Output "Wrote $out ($((Get-Item -LiteralPath $out).Length) bytes) with $($files.Count + 1) files. Server signature: $($exeSignature.Status)."
