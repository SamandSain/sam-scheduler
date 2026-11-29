[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OpenSsl,
    [Parameter(Mandatory)][string]$RuntimeDirectory,
    [Parameter(Mandatory)][System.Net.IPAddress]$LanAddress
)

$ErrorActionPreference = 'Stop'
$runtime = [IO.Path]::GetFullPath($RuntimeDirectory)
if ([IO.Path]::GetPathRoot($runtime) -ine 'D:\' -or (Test-Path -LiteralPath $runtime)) {
    throw 'Use a new pilot certificate directory on D:.'
}
New-Item -ItemType Directory -Path $runtime | Out-Null
$config = Join-Path $runtime 'openssl.cnf'
$caKey = Join-Path $runtime 'ca-key.pem'
$ca = Join-Path $runtime 'ca.pem'
$serverKey = Join-Path $runtime 'server-key.pem'
$request = Join-Path $runtime 'server.csr'
$certificate = Join-Path $runtime 'server.pem'
@"
[req]
prompt = no
distinguished_name = subject

[subject]
CN = SAM Scheduler LAN Pilot

[ca]
basicConstraints = critical,CA:TRUE
keyUsage = critical,keyCertSign,cRLSign
subjectKeyIdentifier = hash

[server]
basicConstraints = critical,CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = serverAuth
subjectAltName = IP:127.0.0.1,IP:$LanAddress
"@ | Set-Content -LiteralPath $config -Encoding ascii
function Invoke-OpenSsl {
    & $OpenSsl @args
    if ($LASTEXITCODE -ne 0) { throw 'OpenSSL could not create or verify the pilot certificate.' }
}
Invoke-OpenSsl ecparam -name prime256v1 -genkey -noout -out $caKey
Invoke-OpenSsl req -new -x509 -key $caKey -out $ca -days 30 -sha256 -config $config -extensions ca -subj '/CN=SAM Scheduler LAN Pilot Root'
Invoke-OpenSsl ecparam -name prime256v1 -genkey -noout -out $serverKey
Invoke-OpenSsl req -new -key $serverKey -out $request -config $config
Invoke-OpenSsl x509 -req -in $request -CA $ca -CAkey $caKey -CAcreateserial -out $certificate -days 30 -sha256 -extfile $config -extensions server
Invoke-OpenSsl verify -CAfile $ca -verify_ip $LanAddress $certificate
[pscustomobject]@{ Ca = $ca; ServerCertificate = $certificate; ServerKey = $serverKey }
