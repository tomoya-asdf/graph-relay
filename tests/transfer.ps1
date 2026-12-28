# 実際の HTTP 要求をメモリ内で受け取り、中断後の範囲を検査する。
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../crates/grelay-core/powershell/worker.ps1"
Add-Type -TypeDefinition @'
using System;
using System.Net.Http;
using System.Threading;
using System.Threading.Tasks;
public class TransferFixture : HttpMessageHandler {
    public int Calls;
    protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct) {
        if (request.Headers.Authorization != null) throw new Exception("unexpected token");
        if (request.RequestUri.Host=="graph.microsoft.com")
            return Task.FromResult(new HttpResponseMessage { Content = new ByteArrayContent(new byte[6000000]) });
        if (request.Method==HttpMethod.Get)
            return Task.FromResult(new HttpResponseMessage { Content = new StringContent("{\"nextExpectedRanges\":[\"5242880-\"]}") });
        var range=request.Content.Headers.ContentRange;
        if (range.Length!=5242881 || range.From!=(Calls==0?0:5242880) ||
            range.To-range.From+1!=request.Content.Headers.ContentLength) throw new Exception("wrong range");
        if (++Calls==2) throw new HttpRequestException("interrupted");
        return Task.FromResult(new HttpResponseMessage((System.Net.HttpStatusCode)(Calls==1?202:201)) {
            Content = new StringContent("{\"nextExpectedRanges\":[\"5242880-\"]}")
        });
    }
}
'@
function Set-SafeTransport {}
function Send-Graph($p) { @{status=200;bodyJson='{"uploadUrl":"https://x.up.1drv.com/mock"}'} }
function Write-Frame($v) { if ($v.progress -ne 5MB) { throw 'wrong progress' } }
$fixture = [TransferFixture]::new()
$script:client = [Net.Http.HttpClient]::new($fixture)
$dir = [IO.Directory]::CreateTempSubdirectory('gr-')
$p = @{path='/me/drive/items/test/createUploadSession';state="$dir/job";version='v1.0';generation='1'}
$source = [IO.MemoryStream]::new([byte[]]::new(5242881))
try {
    try { Send-FileChunks $p $source $script:client; throw 'no interruption' }
    catch { if ($fixture.Calls -ne 2 -or !$_.Exception.Message.Contains('interrupted')) { throw } }
    $p.generation='2'
    try { Send-FileChunks $p $source $script:client; throw 'wrong session accepted' }
    catch { if ($_.Exception.Message -ne 'different upload') { throw } }
    $p.generation='1'
    $done = Send-FileChunks $p $source $script:client
    if (!$done.complete -or $fixture.Calls -ne 3 -or [IO.File]::Exists($p.state)) { throw 'resume' }
    $p.file="$dir/output"
    $p.path='/me/drive/items/test/content'
    if ((Receive-File $p).bytes -ne 6000000) { throw 'stream' }
    Write-Output 'Transfer checks passed'
} finally {
    $source.Dispose()
    $script:client.Dispose()
    $dir.Delete($true)
}
