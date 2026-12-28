# Requires Windows Explorer's Compressed Folders shell extension.
param([string]$Directory = "$PSScriptRoot/../dist")
$ErrorActionPreference = 'Stop'
$archives = @(Get-ChildItem -LiteralPath $Directory -File -Filter 'GraphRelay-*.zip')
if (!$archives.Count) { throw 'No GraphRelay ZIP files found' }
$shell = New-Object -ComObject Shell.Application
foreach ($archive in $archives) {
    $folder = $shell.NameSpace($archive.FullName)
    if (!$folder -or !$folder.Items().Count) { throw "Explorer sees an empty ZIP: $archive" }
    $payload = if ($archive.Name -like '*-clients.zip') { 'clients/python/graphrelay.py' } else { 'grelay.exe' }
    foreach ($path in @('README.md','LICENSE','docs/cli.md',$payload)) {
        $current = $folder
        foreach ($component in $path.Split('/')) {
            $item = $current.ParseName($component)
            if (!$item) { throw "Explorer cannot find $path in $archive" }
            if ($item.IsFolder) { $current = $item.GetFolder }
        }
        if ($item.IsFolder -or $item.Size -le 0) { throw "Empty file $path in $archive" }
    }
    Write-Output "$($archive.Name): $($folder.Items().Count) top-level entries visible in Explorer"
}
