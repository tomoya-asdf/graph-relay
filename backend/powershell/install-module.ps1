# Run only with the verified PowerShell archive. Never search for installed modules.
param([Parameter(Mandatory)][string]$Cache, [Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$env:PSModulePath = Join-Path $PSHOME 'Modules'
$package = Join-Path $Cache "graph-$Version.nupkg"
$metadata = Join-Path $Cache "graph-$Version.xml"
try {
    $xml = [xml]::new()
    $xml.XmlResolver = $null
    $xml.Load($metadata)
    $hash = $xml.SelectSingleNode("//*[local-name()='PackageHash']").InnerText
    $alg = $xml.SelectSingleNode("//*[local-name()='PackageHashAlgorithm']").InnerText
    $hasher = [Security.Cryptography.SHA512]::Create()
    $inputFile = [IO.File]::OpenRead($package)
    try { $actual = [Convert]::ToBase64String($hasher.ComputeHash($inputFile)) }
    finally { $inputFile.Dispose(); $hasher.Dispose() }
    if ($alg -ne 'SHA512' -or $actual -cne $hash) { exit 11 }
} catch { exit 11 }
try {
    $dest = Join-Path $PSScriptRoot 'modules/Microsoft.Graph.Authentication'
    if (!('System.IO.Compression.ZipFile' -as [type])) { Add-Type -AssemblyName System.IO.Compression.FileSystem }
    [IO.Compression.ZipFile]::ExtractToDirectory($package, $dest)
    $psd = Join-Path $dest 'Microsoft.Graph.Authentication.psd1'
    Import-Module -Name $psd -RequiredVersion $Version -ErrorAction Stop
    foreach ($name in 'Connect-MgGraph','Disconnect-MgGraph','Get-MgContext','Invoke-MgGraphRequest') {
        if (!(Get-Command -Module Microsoft.Graph.Authentication -Name $name -CommandType Cmdlet)) { exit 12 }
    }
    [IO.File]::WriteAllText((Join-Path $PSScriptRoot 'module.sha512'),$hash)
} catch { exit 12 }
