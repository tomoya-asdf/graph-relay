# Inventory for the full package only. The runtime and module are already verified.
param([string]$Stage,[string]$Rid,[string]$Version)
$ErrorActionPreference = 'Stop'
$spec = Get-Content -Raw crates/grelay-core/powershell/runtime.json | ConvertFrom-Json
$hash = (Get-Content -LiteralPath "$Stage/module.sha512" -Raw).Trim()
New-Item -ItemType Directory "$Stage/licenses" | Out-Null
Get-ChildItem "$Stage/runtime/powershell" -File | Where-Object Name -Match 'LICENSE|NOTICE' |
    Copy-Item -Destination "$Stage/licenses"
Copy-Item -LiteralPath crates/grelay-core/powershell/Microsoft.Graph.Authentication.txt -Destination "$Stage/licenses"
$files = @(Get-ChildItem -LiteralPath $Stage -File -Recurse -Force | ForEach-Object {
    @{path=[IO.Path]::GetRelativePath($Stage,$_.FullName).Replace('\','/');sha256=(Get-FileHash -LiteralPath $_.FullName).Hash}
})
@{version=$Version;rid=$Rid;powershell=$spec.powershell;module=$spec.module;moduleSha512=$hash;files=$files} |
    ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$Stage/manifest.json" -Encoding utf8NoBOM
