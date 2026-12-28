# Use an isolated local fixture. No Gallery access, real login or changes to PSModulePath.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = Join-Path ([IO.Path]::GetTempPath()) ("gr-module-" + [Guid]::NewGuid().ToString("N"))
$fixture = Join-Path $root 'fixture'
New-Item -ItemType Directory -Path $fixture | Out-Null
$version = (Get-Content "$PSScriptRoot/../crates/grelay-core/powershell/runtime.json" -Raw | ConvertFrom-Json).module
$installer = Join-Path $root 'install-module.ps1'
Copy-Item -LiteralPath "$PSScriptRoot/../crates/grelay-core/powershell/install-module.ps1" -Destination $installer
$pkg = Join-Path $root "graph-$version.nupkg"
$xml = Join-Path $root "graph-$version.xml"
$exe = (Get-Process -Id $PID).Path
function Test-Install([int]$expected) {
    & $exe -NoProfile -NonInteractive -File $installer -Cache $root -Version $version
    if ($LASTEXITCODE -ne $expected) { throw "Installer returned $LASTEXITCODE instead of $expected" }
}
try {
    $src = @"
using System.Management.Automation;
[Cmdlet("Connect","MgGraph")] public class A : PSCmdlet {}
[Cmdlet("Disconnect","MgGraph")] public class B : PSCmdlet {}
[Cmdlet("Get","MgContext")] public class C : PSCmdlet {}
[Cmdlet("Invoke","MgGraphRequest")] public class D : PSCmdlet {}
"@
    Add-Type -TypeDefinition $src -OutputAssembly "$fixture/Fixture.dll"
    "@{RootModule='Fixture.dll';ModuleVersion='$version';CmdletsToExport='*'}" |
        Set-Content "$fixture/Microsoft.Graph.Authentication.psd1" -Encoding ascii
    [IO.Compression.ZipFile]::CreateFromDirectory($fixture,$pkg)
    $template = '<entry xmlns:d="urn:test"><d:PackageHashAlgorithm>SHA512</d:PackageHashAlgorithm><d:PackageHash>{0}</d:PackageHash></entry>'
    ($template -f "broken") | Set-Content $xml -Encoding ascii
    Test-Install 11
    if (Test-Path "$root/modules") { throw "Extraction happened before validation" }
    $hash = [Convert]::ToBase64String([Security.Cryptography.SHA512]::Create().ComputeHash([IO.File]::ReadAllBytes($pkg)))
    ($template -f $hash) | Set-Content $xml -Encoding ascii
    Test-Install 0
    if ((Get-Content -LiteralPath "$root/module.sha512" -Raw) -cne $hash) { throw 'Hash not recorded' }
    Write-Output 'Module metadata, integrity, extraction and import checks passed'
} finally {
    $resolved = [IO.Path]::GetFullPath($root)
    if ([IO.Path]::GetDirectoryName($resolved) -eq [IO.Path]::GetTempPath().TrimEnd([IO.Path]::DirectorySeparatorChar) -and
        [IO.Path]::GetFileName($resolved) -match '^gr-module-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
