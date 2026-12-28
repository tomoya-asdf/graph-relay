# Windows, after cargo build -p grelay-cli --release --bins --examples
param([int]$Count=25)
$ErrorActionPreference='Stop'
$previous = $env:GRELAY_HOME
$root = Join-Path $PWD "target/bench-$PID"
$env:GRELAY_HOME = Join-Path $root 'state'
$exe = "$root/grelay.exe"
New-Item -ItemType Directory -Force "$root/runtime/powershell","$root/backend","$root/modules/Microsoft.Graph.Authentication" | Out-Null
Set-Content "$root/modules/Microsoft.Graph.Authentication/Microsoft.Graph.Authentication.psd1" "# mock"
Copy-Item target/release/grelay.exe $exe
Copy-Item target/release/examples/mock.exe "$root/runtime/powershell/pwsh.exe"
foreach ($file in 'worker.ps1','transfer.ps1','transport.ps1') {
    Set-Content "$root/backend/$file" '# mock'
}
function Measure-Call([string]$mode) {
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $exe
    $info.Arguments = "get /me --mode $mode"
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $proc = [Diagnostics.Process]::Start($info)
    $peak=0
    while (!$proc.HasExited) {
        try { $proc.Refresh(); $peak=[math]::Max([long]$peak,$proc.WorkingSet64) } catch {}
        [Threading.Thread]::Sleep(1)
    }
    $watch.Stop()
    if ($proc.ExitCode) { throw 'GET failed' }
    $reply=$proc.StandardOutput.ReadToEnd() | ConvertFrom-Json
    [pscustomobject]@{ms=$watch.Elapsed.TotalMilliseconds;cpu=$proc.TotalProcessorTime.TotalMilliseconds;ws=$peak/1MB;worker=$reply.pid}
    $proc.Dispose()
}
try {
    & $exe auth login | Out-Null
    foreach($mode in 'direct','host') {
        $start=0
        if ($mode -eq 'host') {
            $timer=[Diagnostics.Stopwatch]::StartNew()
            $server= & $exe host start | ConvertFrom-Json
            $start=$timer.Elapsed.TotalMilliseconds
        }
        $first=Measure-Call $mode
        $rest=1..$Count | ForEach-Object { Measure-Call $mode }
        $resident=0
        if ($mode -eq 'host') {
            $resident=(Get-Process -Id $server.pid,$first.worker | Measure-Object WorkingSet64 -Sum).Sum/1MB
        }
        [pscustomobject]@{mode=$mode;hostStartMs=$start;firstMs=$first.ms;n=$Count;
            averageMs=($rest | Measure-Object ms -Average).Average;
            cliCpuTotalMs=($rest | Measure-Object cpu -Sum).Sum;
            cliPeakSampleMiB=($rest | Measure-Object ws -Maximum).Maximum;
            residentMiB=$resident;workerCount=($rest.worker|Sort-Object -Unique).Count} | ConvertTo-Json
    }
} finally {
    & $exe host stop | Out-Null
    $env:GRELAY_HOME=$previous
}
