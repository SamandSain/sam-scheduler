<#
Windows code signing for the SAM release build.

Two ways to use this file:
  1. Dot-source it and call the functions (tools/build-msi.ps1 and the server packaging step do this):
. tools\sign-windows.ps1
       $cfg = Get-SamSigningConfig
       Invoke-SamSign -Config $cfg -Path $file1, $file2
  2. Run it directly on files:
       powershell -File tools\sign-windows.ps1 -Path out\sam-desktop.exe, out\sam-scheduler.exe

Settings live in a file OUTSIDE the repository: -SigningConfig <file>, else the file named by the SAM_SIGNING_CONFIG
environment variable, else windows-signing.json in the signing machine's %LOCALAPPDATA%\SAM Scheduler build folder. If the file is missing, or its mode is "none", nothing is signed and the build says so.
No password, token or key is ever read from or written to a repository file; the Azure sign-in secrets, if used,
come from the signing machine's environment variables.

Modes
  none              Unsigned build (default when the file is missing).
  artifact-signing  Microsoft's Artifact Signing service through signtool and its client dll.
  certificate       A bought certificate whose key sits in a cloud key store or on a hardware token,
                    used by signtool through its thumbprint (the standard client tool must be installed).
#>
[CmdletBinding()]
param(
    [string[]]$Path,
    [string]$SigningConfig
)

$script:SamUnsignedLine = 'Unsigned build: Windows will show an unknown publisher.'

function Get-SamSigningConfig {
    [CmdletBinding()]
    param([string]$SigningConfig)
    $file = $SigningConfig
    if (!$file -and $env:SAM_SIGNING_CONFIG) { $file = $env:SAM_SIGNING_CONFIG }
    if (!$file) {
        $file = Join-Path $env:LOCALAPPDATA 'SAM Scheduler build\windows-signing.json'
    }
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) {
        return [pscustomobject]@{ Mode = 'none'; Source = $file; Settings = $null }
    }
    $settings = Get-Content -LiteralPath $file -Raw | ConvertFrom-Json
    $mode = if ($settings.mode) { [string]$settings.mode } else { 'none' }
    if ($mode -notin @('none', 'artifact-signing', 'certificate')) {
        throw "Signing settings $file : mode must be none, artifact-signing or certificate (found '$mode')."
    }
    [pscustomobject]@{ Mode = $mode; Source = $file; Settings = $settings }
}

function Find-SamSignTool {
    [CmdletBinding()]
    param([string]$Explicit)
    if ($Explicit) {
        if (!(Test-Path -LiteralPath $Explicit -PathType Leaf)) { throw "signtool.exe was not found at $Explicit." }
        return (Get-Item -LiteralPath $Explicit).FullName
    }
    $roots = @("${env:ProgramFiles(x86)}\Windows Kits\10\bin", "$env:ProgramFiles\Windows Kits\10\bin") |
        Where-Object { $_ -and (Test-Path -LiteralPath $_) }
    $found = foreach ($r in $roots) {
        Get-ChildItem -LiteralPath $r -Directory | Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
            Sort-Object { [version]$_.Name } -Descending |
            ForEach-Object { Join-Path $_.FullName 'x64\signtool.exe' } |
            Where-Object { Test-Path -LiteralPath $_ }
    }
    $first = $found | Select-Object -First 1
    if (!$first) {
        throw ('signtool.exe was not found. Install the "Windows SDK Signing Tools for Desktop Apps" component ' +
            '(Visual Studio Installer > Individual components, or the standalone Windows SDK installer, version 10.0.22621 or newer), ' +
            'or give "signtoolPath" in the signing settings.')
    }
    $first
}

function Test-SamSignedByUs {
    # Microsoft's own runtime files are already signed and must never be re-signed.
    param([string]$Path)
    $sig = Get-AuthenticodeSignature -LiteralPath $Path
    -not ($sig.Status -eq 'Valid' -and $sig.SignerCertificate.Subject -match '\bO=Microsoft Corporation(?:,|$)')
}

function Write-SamUnsignedNotice {
    Write-Host $script:SamUnsignedLine -ForegroundColor Yellow
}

function Invoke-SamSign {
    <# Signs each file (SHA-256, RFC 3161 timestamp), verifies each with signtool verify /pa and
       Get-AuthenticodeSignature, and throws on any failure. With mode none it prints the unsigned
       notice and returns $false; it returns $true when files were signed. #>
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)]$Config,
        [Parameter(Mandatory)][string[]]$Path
)
    if ($Config.Mode -eq 'none') {
        Write-SamUnsignedNotice
        return $false
    }
    $s = $Config.Settings
    $timestamp = if ($s.timestampUrl) { [string]$s.timestampUrl }
                 elseif ($Config.Mode -eq 'artifact-signing') { 'http://timestamp.acs.microsoft.com' }
                 else { throw "Signing settings $($Config.Source): certificate mode needs timestampUrl (the certificate authority's RFC 3161 server)." }
    $signtool = Find-SamSignTool -Explicit $s.signtoolPath
    $targets = @()
    foreach ($p in $Path) {
        $item = Get-Item -LiteralPath $p
        if ($item.PSIsContainer) { throw "Not a file: $p" }
        if (!(Test-SamSignedByUs $item.FullName)) {
            Write-Host "Skipping $($item.Name): already signed by Microsoft."
            continue
        }
        $targets += $item.FullName
    }
    if (!$targets) { return $true }

    $scratchMeta = $null
    try {
        $common = @('sign', '/v', '/fd', 'SHA256', '/tr', $timestamp, '/td', 'SHA256')
        if ($Config.Mode -eq 'artifact-signing') {
            $a = $s.artifactSigning
            foreach ($k in 'endpoint', 'accountName', 'certificateProfileName', 'dlibPath') {
                if (!$a -or !$a.$k) { throw "Signing settings $($Config.Source): artifactSigning.$k is missing." }
            }
            if (!(Test-Path -LiteralPath $a.dlibPath -PathType Leaf)) {
                throw "Azure.CodeSigning.Dlib.dll not found at $($a.dlibPath). Install the Artifact Signing Client Tools (winget install -e --id Microsoft.Azure.ArtifactSigningClientTools) and put the x64 dll path in artifactSigning.dlibPath."
            }
            $meta = [ordered]@{
                Endpoint               = [string]$a.endpoint
                CodeSigningAccountName = [string]$a.accountName
                CertificateProfileName = [string]$a.certificateProfileName
            }
            if ($a.excludeCredentials) { $meta.ExcludeCredentials = @($a.excludeCredentials) }
            $scratchMeta = Join-Path ([IO.Path]::GetTempPath()) ('sam-signing-' + [Guid]::NewGuid().ToString('N') + '.json')
            ($meta | ConvertTo-Json) | Set-Content -LiteralPath $scratchMeta -Encoding UTF8
            $mode = @('/dlib', (Get-Item -LiteralPath $a.dlibPath).FullName, '/dmdf', $scratchMeta)
        } else {
            $c = $s.certificate
            if (!$c -or !$c.thumbprint) { throw "Signing settings $($Config.Source): certificate.thumbprint is missing." }
            $mode = @('/sha1', ([string]$c.thumbprint -replace '\s', ''))
            if ($c.extraSigntoolArgs) { $mode += @($c.extraSigntoolArgs) }
        }
        foreach ($t in $targets) {
            Write-Host "Signing $t"
            & $signtool @common @mode $t
            if ($LASTEXITCODE -ne 0) { throw "signtool sign failed ($LASTEXITCODE) for $t. Nothing was published." }
            & $signtool verify /pa /q $t
            if ($LASTEXITCODE -ne 0) { throw "signtool verify /pa failed ($LASTEXITCODE) for $t." }
            $sig = Get-AuthenticodeSignature -LiteralPath $t
            if ($sig.Status -ne 'Valid') { throw "Get-AuthenticodeSignature says $($sig.Status) for $t : $($sig.StatusMessage)" }
            if (!$sig.TimeStamperCertificate) { throw "No timestamp on $t." }
            Write-Host "  signed by $($sig.SignerCertificate.Subject)"
        }
        return $true
    } finally {
        if ($scratchMeta -and (Test-Path -LiteralPath $scratchMeta)) { Remove-Item -LiteralPath $scratchMeta -Force }
    }
}

function Invoke-SamSignServer {
    <# For the server packaging step (tools/package-server.ps1 may call this on the built sam-server.exe). #>
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$ServerExe, [string]$SigningConfig)
    $cfg = Get-SamSigningConfig -SigningConfig $SigningConfig
    [void](Invoke-SamSign -Config $cfg -Path $ServerExe)
}

if ($PSCmdlet.MyInvocation.InvocationName -ne '.' -and $Path) {
    $cfg = Get-SamSigningConfig -SigningConfig $SigningConfig
    [void](Invoke-SamSign -Config $cfg -Path $Path)
}
