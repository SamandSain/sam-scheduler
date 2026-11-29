param([string]$Workspace)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
$executable = Join-Path $projectRoot '.local\target\release\sam-desktop.exe'
if (-not (Test-Path -LiteralPath $executable)) { throw 'Build first: .\tools\cargo.ps1 build --locked --release -p sam-desktop' }
if (-not $Workspace) { $Workspace = Join-Path $projectRoot '.local\workspaces\sam-scheduler.db' }
$env:TEMP = Join-Path $projectRoot '.local\tmp'
$env:TMP = $env:TEMP
New-Item -ItemType Directory -Force -Path $env:TEMP | Out-Null
# This launcher opens the interactive application explicitly requested by its caller.
Start-Process -FilePath $executable -ArgumentList '--workspace',('"' + $Workspace + '"') -WorkingDirectory $projectRoot
