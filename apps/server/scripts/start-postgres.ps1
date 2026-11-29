[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BinDirectory,
    [Parameter(Mandatory)][string]$RuntimeDirectory,
    [ValidateRange(1024, 65535)][int]$Port = 55482
)

$ErrorActionPreference = 'Stop'
$runtime = [IO.Path]::GetFullPath($RuntimeDirectory)
if ([IO.Path]::GetPathRoot($runtime) -ine 'D:\') {
    throw 'Put the dedicated PostgreSQL runtime directory on D:.'
}
$data = Join-Path $runtime 'data'
if (Test-Path -LiteralPath $data) {
    throw 'The data directory already exists. Use pg_ctl with that cluster to start or stop it.'
}
$initdb = Join-Path $BinDirectory 'initdb.exe'
$pgCtl = Join-Path $BinDirectory 'pg_ctl.exe'
$psql = Join-Path $BinDirectory 'psql.exe'
$createdb = Join-Path $BinDirectory 'createdb.exe'
foreach ($program in $initdb, $pgCtl, $psql, $createdb) {
    if (!(Test-Path -LiteralPath $program -PathType Leaf)) {
        throw "Missing PostgreSQL executable $program"
    }
}

New-Item -ItemType Directory -Path $runtime -Force | Out-Null
$log = Join-Path $runtime 'postgres.log'
$passwordFile = Join-Path $runtime ('initdb-' + [guid]::NewGuid().ToString('N'))
$sessionFile = Join-Path $runtime 'sam-database-session.clixml'
$random = [System.Security.Cryptography.RandomNumberGenerator]::Create()
try {
    function New-RandomSecret {
        $bytes = [byte[]]::new(32)
        $random.GetBytes($bytes)
        [BitConverter]::ToString($bytes).Replace('-', '').ToLowerInvariant()
    }
    $adminPassword = New-RandomSecret
    $appPassword = New-RandomSecret
} finally {
    $random.Dispose()
}
try {
    [IO.File]::WriteAllText($passwordFile, $adminPassword, [Text.Encoding]::ASCII)
    & $initdb -D $data -U sam_lab_admin '--auth=scram-sha-256' '--encoding=UTF8' '--locale=C' "--pwfile=$passwordFile"
    if ($LASTEXITCODE -ne 0) { throw 'initdb could not initialize the dedicated cluster.' }
} finally {
    if (Test-Path -LiteralPath $passwordFile) { Remove-Item -LiteralPath $passwordFile }
}
$startLog = Join-Path $runtime 'pg-ctl-start.log'
$startError = Join-Path $runtime 'pg-ctl-start.stderr.log'
# Wait for pg_ctl itself. PostgreSQL can inherit redirected handles, so a
# PowerShell pipeline or a process-tree wait can stay open after pg_ctl exits.
$launchArgs = @('-D', ('"' + $data + '"'), '-l', ('"' + $log + '"'),
    '-o', ('"-h 127.0.0.1 -p ' + $Port + '"'), '-t', '30', '-w', 'start')
$launchConfig = @{
    FilePath = $pgCtl
    ArgumentList = $launchArgs
    WindowStyle = 'Hidden'
    RedirectStandardOutput = $startLog
    RedirectStandardError = $startError
    PassThru = $true
}
$launcher = Start-Process @launchConfig
try {
    # Windows PowerShell needs an open process handle to read the exit code.
    $null = $launcher.Handle
    $launcher.WaitForExit()
    $startExitCode = $launcher.ExitCode
} finally {
    $launcher.Dispose()
}
Get-Content -LiteralPath $startLog
if ($startExitCode -ne 0) { throw "PostgreSQL could not start. See $startError and $log" }

$priorPassword = $env:PGPASSWORD
try {
    $env:PGPASSWORD = $adminPassword
    $sql = "SET log_min_error_statement = 'panic'; CREATE ROLE sam_app WITH LOGIN PASSWORD '$appPassword';"
    $sql | & $psql -X -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -p $Port -U sam_lab_admin -d postgres
    if ($LASTEXITCODE -ne 0) { throw 'Could not create the dedicated database role.' }
    & $createdb -h 127.0.0.1 -p $Port -U sam_lab_admin -O sam_app sam_pilot
    if ($LASTEXITCODE -ne 0) { throw 'Could not create the SAM pilot database.' }
    $dsn = "postgresql://sam_app:${appPassword}@127.0.0.1:$Port/sam_pilot"
    ConvertTo-SecureString -String $dsn -AsPlainText -Force |
        Export-Clixml -LiteralPath $sessionFile
    $env:PGPASSWORD = $appPassword
    & $psql -X -qAt -h 127.0.0.1 -p $Port -U sam_app -d sam_pilot -c 'SELECT current_user, current_database(), version()'
    if ($LASTEXITCODE -ne 0) { throw 'Could not verify the SAM database login.' }
} finally {
    $env:PGPASSWORD = $priorPassword
}
[pscustomobject]@{
    Address = '127.0.0.1'
    Port = $Port
    ProcessId = [int](Get-Content -LiteralPath (Join-Path $data 'postmaster.pid') -TotalCount 1)
    Data = $data
    Log = $log
    ProtectedConnection = $sessionFile
}
