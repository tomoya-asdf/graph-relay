# Explicit opt-in only. Read-only requests, no account identifiers written to logs.
param([Parameter(Mandatory)][string]$Exe,[switch]$DeviceCode)
$ErrorActionPreference = 'Stop'
function Invoke-Check([string[]]$Arguments) {
    $text = & $Exe @Arguments
    if ($LASTEXITCODE) { throw "Failed: $($Arguments[0])" }
    return $text | ConvertFrom-Json
}
if ((Invoke-Check @('host','status')).running) { throw 'Use a separate test session' }
if ((Invoke-Check @('auth','status','--mode','direct')).authenticated) { throw 'Use a signed-out test session' }
$login = @('auth','login','--scopes','User.Read','--mode','direct')
if ($DeviceCode) { $login += '--device-code' }
$null = Invoke-Check $login
$started = $false
try {
    $first = Invoke-Check @('get','/me?$select=id','--mode','direct')
    $second = Invoke-Check @('get','/me?$select=id','--mode','direct')
    if (!$first.id -or $first.id -ne $second.id) { throw 'Direct identity mismatch' }
    $null = Invoke-Check @('host','start')
    $started = $true
    1..2 | ForEach-Object {
        $user = Invoke-Check @('get','/me?$select=id','--mode','host')
        if ($user.id -ne $first.id) { throw 'Host identity mismatch' }
    }
    Write-Output 'Account and cache checks passed'
} finally {
    if ($started) { & $Exe host stop | Out-Null }
    & $Exe auth logout --mode direct | Out-Null
    if ($LASTEXITCODE) { throw 'Check sign-out manually' }
}
