function Assert-TransferUri($uri) {
    # Graph の最初の転送先だけを使い、Cookie・認証情報・Graph ヘッダーを送らない。
    if (!$uri -or !$uri.IsAbsoluteUri -or $uri.Scheme -ne 'https' -or !$uri.IsDefaultPort -or $uri.UserInfo -or $uri.Fragment -or
        $uri.IdnHost -notmatch '^[a-z0-9.-]+\.(sharepoint\.com|1drv\.com|onedrive\.live\.com)$') { throw 'download location' }
}
# 事前認証 URL は Graph が発行した HTTPS の転送先だけに限定する。
function New-TransferClient {
    $handler = [Net.Http.HttpClientHandler]::new()
    $handler.AllowAutoRedirect = $false
    $handler.UseCookies = $false
    $client = [Net.Http.HttpClient]::new($handler)
    $client.MaxResponseContentBufferSize = 2MB
    return $client
}
function Receive-File($p) {
    Set-SafeTransport
    $uri = [uri]::new("https://graph.microsoft.com/$($p.version)$($p.path)")
    $mode = [Net.Http.HttpCompletionOption]::ResponseHeadersRead
    $response = $script:client.GetAsync($uri,$mode).GetAwaiter().GetResult()
    $client = $null
    try {
        if ([int]$response.StatusCode -eq 302) {
            $location = $response.Headers.Location
            Assert-TransferUri $location
            $response.Dispose()
            $client = New-TransferClient
            $response = $client.GetAsync($location,$mode).GetAwaiter().GetResult()
        }
        if ([int]$response.StatusCode -ne 200) { throw 'download' }
        $dest = [IO.File]::Open($p.file,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try {
            $response.Content.CopyToAsync($dest).GetAwaiter().GetResult() | Out-Null
            $dest.Flush($true)
            $length = $response.Content.Headers.ContentLength
            if ($null -ne $length -and $dest.Length -ne $length) { throw 'size' }
            return @{bytes=$dest.Length}
        } finally { $dest.Dispose() }
    } finally {
        $response.Dispose()
        if ($client) { $client.Dispose() }
    }
}
function Get-NextOffset($reply,[long]$size) {
    $ranges = $reply.nextExpectedRanges
    if ($ranges.Count -ne 1 -or $ranges[0] -notmatch '^([0-9]+)-$') { throw 'unexpected range' }
    $offset = [long]$Matches[1]
    if ($offset -ge $size) { throw 'invalid offset' }
    return $offset
}
function Send-FileChunks($p,$source,$client) {
    $length = $source.Length
    if ($length -eq 0) { throw 'empty file' }
    $source.Position = 0
    $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($source))
    $offset = 0L
    if ([IO.File]::Exists($p.state)) {
        $state = [IO.File]::ReadAllText($p.state) | ConvertFrom-Json -DateKind String
        if ($state.generation -cne $p.generation -or $state.path -cne $p.path -or
            $state.version -ne $p.version -or $state.digest -ne $digest) { throw 'different upload' }
        $uri = [uri]$state.url
        Assert-TransferUri $uri
        $status = $client.GetStringAsync($uri).GetAwaiter().GetResult() | ConvertFrom-Json -DateKind String
        $offset = Get-NextOffset $status $length
    } else {
        $created = Send-Graph @{method='POST';path=$p.path;version=$p.version;bodyJson='{}'}
        if ($created.status -ne 200) { throw 'create' }
        $uri = [uri]($created.bodyJson | ConvertFrom-Json -DateKind String).uploadUrl
        Assert-TransferUri $uri
        $state = @{generation=$p.generation;path=$p.path;version=$p.version;digest=$digest;url=$uri.AbsoluteUri}
        $options = [IO.FileStreamOptions]::new()
        $options.Mode = 'CreateNew'
        $options.Access = 'Write'
        if (!$IsWindows) { $options.UnixCreateMode = 'UserRead,UserWrite' }
        $file = [IO.File]::Open($p.state,$options)
        try {
            $bytes = [Text.Encoding]::UTF8.GetBytes(($state | ConvertTo-Json -Compress))
            $file.Write($bytes,0,$bytes.Length)
            $file.Flush($true)
        } finally { $file.Dispose() }
    }
    # 320 KiB の倍数で順番に送り、応答不明の PUT は再送しない。
    $buffer = [byte[]]::new(5MB)
    while ($offset -lt $length) {
        $source.Position = $offset
        $count = [int][Math]::Min([long]$buffer.Length,($length-$offset))
        $source.ReadExactly($buffer,0,$count)
        $content = [Net.Http.ByteArrayContent]::new($buffer,0,$count)
        $content.Headers.ContentRange = [Net.Http.Headers.ContentRangeHeaderValue]::new($offset,($offset+$count-1),$length)
        $response = $null
        try {
            $response = $client.PutAsync($uri,$content).GetAwaiter().GetResult()
            $code = [int]$response.StatusCode
            if ($code -in 200,201 -and $offset+$count -eq $length) {
                [IO.File]::Delete($p.state)
                return @{bytes=$length;complete=$true}
            }
            if ($code -ne 202) { throw 'upload' }
            $reply = $response.Content.ReadAsStringAsync().GetAwaiter().GetResult() | ConvertFrom-Json -DateKind String
            $next = Get-NextOffset $reply $length
            if ($next -ne $offset+$count) { throw 'range mismatch' }
            $offset = $next
            Write-Frame @{progress=$offset;total=$length}
        } finally {
            if ($response) { $response.Dispose() }
            $content.Dispose()
        }
    }
}
function Send-File($p) {
    $client = New-TransferClient
    try {
        $source = [IO.File]::OpenRead($p.file)
        try { Send-FileChunks $p $source $client } finally { $source.Dispose() }
    } finally { $client.Dispose() }
}
