[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$WixDll,
    [Parameter(Mandatory)][string]$ReleaseDir,
    [Parameter(Mandatory)][string]$Runtime,
    [Parameter(Mandatory)][ValidatePattern('^\d{1,3}\.\d{1,3}\.\d{1,5}$')][string]$Version,
    [Parameter(Mandatory)][string]$Output,
    # WixToolset.Util.wixext 6.0.2 (util:CloseApplication: refuse while SAM runs). The default is the copy checked
    # against nuget.org's catalog hash (verification.json beside it), so existing callers need no new argument.
    [string]$UtilExtension = (Join-Path $PSScriptRoot '../.local/wix/wix-util-6.0.2/wixext6/WixToolset.Util.wixext.dll'),
    # A company's own version (crates/own): its name, its own upgrade code (made once with New-Guid and kept, or the next version does not
    # take the place of this one) and its full version, for example 0.5.7-maple.1. -Version stays the three numbers of the SAM it is made from.
    [ValidatePattern('^[^"<>&\[\]{}\\]{2,60}$')][string]$Company,
    [guid]$CompanyCode = [guid]::Empty,
    [ValidatePattern('^\d+\.\d+\.\d+-[a-z0-9]+\.\d+$')][string]$CompanyVersion,
    # Signing settings kept outside the repository (see tools\sign-windows.ps1). With no file the build is unsigned and says so.
    [string]$SigningConfig
)

$ErrorActionPreference = 'Stop'
$signingConfigFile = $SigningConfig # dot-sourcing a script with a param block resets same-named variables
. (Join-Path $PSScriptRoot 'sign-windows.ps1')
$signCfg = Get-SamSigningConfig -SigningConfig $signingConfigFile
$repo = Split-Path -Parent $PSScriptRoot
$wix = (Get-Item -LiteralPath $WixDll).FullName
$util = Get-Item -LiteralPath $UtilExtension -ErrorAction SilentlyContinue
if (!$util -or $util.PSIsContainer) {
    throw "WixToolset.Util.wixext.dll was not found at $UtilExtension. Give -UtilExtension (WiX 6.0.2's Util extension)."
}
$parts = [version]$Version
if ($parts.Major -gt 255 -or $parts.Minor -gt 255 -or $parts.Build -gt 65535) {
    throw 'Windows Installer versions must be within 255.255.65535.'
}

$files = [ordered]@{
    Desktop = Join-Path $ReleaseDir 'sam-desktop.exe'
    Cli = Join-Path $ReleaseDir 'sam-scheduler.exe'
    Server = Join-Path $ReleaseDir 'sam-server.exe'
    Runtime = $Runtime
    # sam-desktop.exe and sam-scheduler.exe import VCRUNTIME140_1.dll as well (closeout: a clean guest could not start them).
    Runtime1 = Join-Path (Split-Path -Parent $Runtime) 'vcruntime140_1.dll'
}
$defines = @('-d', "Version=$Version", '-d', "RepoRoot=$repo", '-d', ('ArtDir=' + (Join-Path $repo 'packaging\wix\art')))
if ($Company -or $CompanyVersion -or $CompanyCode -ne [guid]::Empty) {
    if (!$Company -or !$CompanyVersion -or $CompanyCode -eq [guid]::Empty) { throw 'A company''s own version needs all three: -Company, -CompanyCode and -CompanyVersion.' }
    if ($CompanyCode -eq [guid]'C53332C3-DFC7-43AE-96CE-BD86C72A1460') { throw 'This is the upgrade code of the general SAM Scheduler. Make one for the company with New-Guid.' }
    if (!$CompanyVersion.StartsWith("$Version-")) { throw "-CompanyVersion must begin with $Version-." }
    $defines += @('-d', "Company=$Company", '-d', "CompanyCode=$($CompanyCode.ToString().ToUpperInvariant())", '-d', "CompanyVersion=$CompanyVersion")
}
foreach ($name in $files.Keys) {
    $inputFile = Get-Item -LiteralPath $files[$name]
    if ($inputFile.PSIsContainer -or !$inputFile.Length) {
        throw "Invalid package input: $($files[$name])"
    }
    $defines += @('-d', "$name=$($inputFile.FullName)")
}
$signature = Get-AuthenticodeSignature -LiteralPath $Runtime
$signature1 = Get-AuthenticodeSignature -LiteralPath $files.Runtime1
if ($signature1.Status -ne 'Valid' -or $signature1.SignerCertificate.Subject -notmatch '\bO=Microsoft Corporation(?:,|$)') {
    throw 'vcruntime140_1.dll beside the runtime must be the signed Microsoft x64 Visual C++ Redistributable file.'
}
if ([IO.Path]::GetFileName($Runtime) -ine 'vcruntime140.dll' -or
    $signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '\bO=Microsoft Corporation(?:,|$)') {
    throw 'Use the signed Microsoft x64 Visual C++ Redistributable vcruntime140.dll.'
}

$out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if ([IO.Path]::GetExtension($out) -ine '.msi' -or (Test-Path -LiteralPath $out)) {
    throw 'Choose a new output path ending in .msi.'
}
$outDir = Split-Path -Parent $out
$scratch = Join-Path $outDir ('.msi-build-' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($scratch)
$stagedMsi = Join-Path $scratch ([IO.Path]::GetFileName($out))
# Sam.wxs is the package; SamUI.wxs is the setup wizard.
$source = Join-Path $repo 'packaging\wix\Sam.wxs'
$ui = Join-Path $repo 'packaging\wix\SamUI.wxs'

try {
    if ($signCfg.Mode -ne 'none') {
        # Sign copies of the programs we build (never the Microsoft runtime files) before they go into the MSI.
        $signedDir = Join-Path $scratch 'signed'
        [void][IO.Directory]::CreateDirectory($signedDir)
        $toSign = @()
        foreach ($name in 'Desktop', 'Cli', 'Server') {
            $copy = Join-Path $signedDir ([IO.Path]::GetFileName($files[$name]))
            Copy-Item -LiteralPath $files[$name] -Destination $copy
            $toSign += $copy
            for ($i = 0; $i -lt $defines.Count; $i++) {
                if ($defines[$i] -like "$name=*") { $defines[$i] = "$name=$copy" }
            }
        }
        [void](Invoke-SamSign -Config $signCfg -Path $toSign)
    } else {
        Write-SamUnsignedNotice
    }
    & dotnet $wix build -arch x64 -ext $util.FullName @defines -intermediatefolder $scratch -pdbtype none -out $stagedMsi $source $ui
    if ($LASTEXITCODE -ne 0) { throw "WiX build failed with exit code $LASTEXITCODE." }
    if ($signCfg.Mode -ne 'none') {
        # The installer itself, signed last; a failure leaves no MSI behind.
        try { [void](Invoke-SamSign -Config $signCfg -Path $stagedMsi) }
        catch { throw "The MSI was not signed, so it was not written: $($_.Exception.Message)" }
    }
    [IO.File]::Move($stagedMsi, $out)
    Get-FileHash -LiteralPath $out -Algorithm SHA256
} finally {
    # WiX can leave cabinets or intermediate databases after a failed build.
    $resolvedScratch = (Resolve-Path -LiteralPath $scratch).ProviderPath
    if ($resolvedScratch -eq $scratch -and (Split-Path -Parent $resolvedScratch) -eq $outDir) {
        Remove-Item -LiteralPath $resolvedScratch -Recurse -Force
    }
}
