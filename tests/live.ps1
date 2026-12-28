# 既存コマンドから Rust の実アカウント試験を呼び出す。
param([Parameter(Mandatory)][string]$Exe,[switch]$DeviceCode)
$ErrorActionPreference = 'Stop'
$arguments = @('xtask','test','live',$Exe)
if ($DeviceCode) { $arguments += '--device-code' }
Push-Location "$PSScriptRoot/.."
try { cargo @arguments; if ($LASTEXITCODE) { throw 'Live test failed' } }
finally { Pop-Location }
