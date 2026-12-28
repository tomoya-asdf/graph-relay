# No account, network or Graph module. Exercise the production PowerShell functions.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
. "$PSScriptRoot/../crates/grelay-core/powershell/worker.ps1"
$scopeExpected = 'CurrentUser'
$authType = 'Delegated'
$frames = [Collections.Generic.List[string]]::new()
function Write-Frame($value) { $frames.Add($value.device) }
function Get-MgContext {
    [pscustomobject]@{Account='user';TenantId='tenant';ClientId='client';AuthType=$authType;Environment='Global';Scopes=@('User.Read');ContextScope=$scopeExpected}
}
function Connect-MgGraph {
    [CmdletBinding()]
    param([switch]$NoWelcome,[string]$Environment,[string[]]$Scopes,[string]$ContextScope,[switch]$UseDeviceCode)
    if ($Environment -ne 'Global' -or !$NoWelcome -or $ContextScope -ne $scopeExpected) { throw 'wrong context' }
    if ($UseDeviceCode) {
        Write-Warning 'https://login.microsoftonline.com/tenant/unrelated'
        $prompt = 'https://microsoft.com/devicelogin challenge'
        switch ($channel) {
            'warning' { Write-Warning $prompt }
            'information' { Write-Information $prompt }
            default { $prompt }
        }
    }
}
$ctx = Open-Session ([pscustomobject]@{scopes=@('User.Read')}) $true
if ($ctx.authType -ne 'Delegated') { throw 'missing delegated auth type' }
if ($ctx.scopes.Count -ne 1 -or $ctx.scopes[0] -ne 'User.Read') { throw 'missing SDK scope' }
$authType = 'AppOnly'
$blocked = $false
try { Get-Identity } catch { $blocked = $_.Exception.Message -eq 'context' }
if (!$blocked) { throw 'app-only login accepted' }
$authType = 'Delegated'
Confirm-Identity $ctx
$missingSource = $ctx.Clone()
$missingSource.Remove('accountSource')
try { Confirm-Identity $missingSource; throw 'missing account source accepted' } catch { if ($_.Exception.Message -ne 'context') { throw } }
$ctx.tenant = 'wrong'
$blocked=$false
try { Confirm-Identity $ctx } catch { $blocked=$true }
if (!$blocked) { throw 'wrong tenant accepted' }
$blocked=$false
try { Open-Session ([pscustomobject]@{scopes=@('User.Read')}) $false } catch { $blocked=$true }
if (!$blocked -or $frames.Count) { throw 'unexpected interaction' }
function Test-AccountFallback {
    $sample = [pscustomobject]@{
        Account=''; HomeAccountId='opaque.example'; TenantId='resource'; ClientId='client'
        AuthType='Delegated'; Environment='Global'; Scopes=@('User.Read'); ContextScope='CurrentUser'
    }
    function Get-MgContext { $sample }
    $lookup = @{ count=0; id='user-id'; orgStatus=200; tenant='11111111-2222-3333-4444-555555555555' }
    # Keep the existing context when the SDK silently resumes from cache.
    function Connect-MgGraph {
        [CmdletBinding()]
        param([switch]$NoWelcome,[string]$Environment,[string[]]$Scopes,[string]$ContextScope,[switch]$UseDeviceCode,[string]$TenantId)
    }
    function Send-Graph($p) {
        if ($p.method -eq 'GET' -and $p.version -eq 'v1.0' -and $p.path -ceq '/organization?$select=id') {
            return @{status=$lookup.orgStatus;bodyJson=(@{value=@(@{id=$lookup.tenant})} | ConvertTo-Json -Compress)}
        }
        $lookup.count++
        if ($p.method -ne 'GET' -or $p.path -cne '/me?$select=id' -or $p.version -ne 'v1.0') { throw 'unexpected lookup' }
        @{status=200;bodyJson=(@{id=$lookup.id} | ConvertTo-Json -Compress)}
    }
    $options = @{scopes=@('User.Read')}
    $saved = Open-Session $options $true
    if ($saved.accountSource -ne 'HomeAccountId' -or $saved.account -ne 'opaque.example' -or $saved.tenant -ne 'resource') { throw 'missing SDK fallback' }
    $sample.Account = 'now-available'
    $options.accountSource = $saved.accountSource
    $script:accountSource = $null
    $resumed = Open-Session $options $false
    if ($resumed.account -ne $saved.account) { throw 'identifier changed after resume' }
    Confirm-Identity $saved
    $sample.HomeAccountId = 'changed.example'
    try { Confirm-Identity $saved; throw 'changed identity allowed' } catch { if ($_.Exception.Message -ne 'context') { throw } }
    $sample.Account = $sample.HomeAccountId = ''
    $script:accountSource = $null
    $script:allowProfileRead = $false
    foreach ($key in 'AuthType','Environment','ClientId','Account') {
        $backup = $sample.PSObject.Copy()
        if ($key -eq 'Account') { $sample.Scopes = @('Mail.Send') } else { $sample.$key = '' }
        try { Get-Identity; throw 'invalid context allowed' } catch {
            $failure = Get-AuthFailure $_.Exception 'context' 'browser'
            if ($_.Exception.Message -ne 'context' -or $failure.data.field -ne $key) { throw }
        }
        $sample = $backup
    }
    if ($lookup.count) { throw 'unexpected identity request' }
    $saved = Get-Identity
    if ($saved.accountSource -ne 'GraphUserId' -or $saved.account -ne 'user-id' -or $lookup.count -ne 1) { throw 'invalid Graph fallback' }
    $lookup.id = 'other'
    try { Confirm-Identity $saved; throw 'changed Graph identity allowed' } catch { if ($_.Exception.Message -ne 'context') { throw } }
    $lookup.id = ''
    try { Get-Identity; throw 'empty Graph identity allowed' } catch { if ($_.Exception.Message -ne 'context') { throw } }
    $sample.TenantId = $null
    $sample.HomeAccountId = 'guest.other-directory'
    $sample.Scopes = $null
    $lookup.id = 'verified-id'
    foreach ($device in $true,$false) {
        $options = @{scopes=@('User.Read');deviceCode=$device}
        $saved = Open-Session $options $true
        if ($saved.tenant -ne $lookup.tenant) { throw 'resource tenant not resolved' }
        $lookup.orgStatus = 403
        try { Confirm-Identity $saved; throw 'tenant downgrade accepted' } catch { if ($_.Exception.Message -ne 'context') { throw } }
        $personal = Open-Session $options $true
        if ($null -ne $personal.tenant -or $personal.account -ne 'verified-id' -or $personal.accountSource -ne 'GraphUserId') { throw 'personal identity failed' }
        foreach ($info in $personal,(Get-Identity),(Open-Session $options $false)) {
            $json = ConvertTo-Json -InputObject $info -Depth 4 -Compress
            if (!$json.Contains('"scopes":[]') -or !$json.Contains('"requestedScopes":["User.Read"]')) {
                throw 'missing SDK scopes must stay separate from requested scopes'
            }
        }
        $sample.Scopes = @($null,'User.Read',' ','Mail.Read')
        $reported = Get-Identity
        if (($reported.scopes -join ',') -ne 'User.Read,Mail.Read') { throw 'invalid SDK scopes' }
        $sample.Scopes = $null
        $options.tenant = $lookup.tenant
        try { Open-Session $options $true; throw 'explicit tenant ignored' } catch { if ($_.Exception.Message -ne 'context') { throw } }
        $lookup.orgStatus = 200
        $options.tenant = '22222222-2222-2222-2222-222222222222'
        try { Open-Session $options $true; throw 'tenant mismatch accepted' } catch { if ($_.Exception.Message -ne 'context') { throw } }
    }
    $script:contextField = $null
}
Test-AccountFallback
$scopeExpected = 'Process'
foreach ($channel in 'output','warning','information') {
    $frames.Clear()
    $session = Open-Session ([pscustomobject]@{scopes=@('User.Read');deviceCode=$true;sessionOnly=$true}) $true
    if ($session.cache -ne 'Process' -or $frames.Count -ne 1 -or $frames[0] -ne 'https://microsoft.com/devicelogin challenge') {
        throw "device notification failed on $channel"
    }
}
$scopeExpected = 'CurrentUser'
$cases = @{
    cache = [InvalidOperationException]::new('SECRET', [UnauthorizedAccessException]::new('SECRET'))
    network = [Net.Http.HttpRequestException]::new('SECRET')
    entra = [Exception]::new('AADSTS53003: SECRET')
    expired_or_cancelled = [TimeoutException]::new('SECRET')
    sdk = [Exception]::new('SECRET')
    window = [Exception]::new('SECRET', [Exception]::new('A window handle must be configured. SECRET'))
    broker = [Exception]::new('WAM broker failure SECRET')
    module = [DllNotFoundException]::new('SECRET')
}
foreach ($key in $cases.Keys) {
    $failure = Get-AuthFailure $cases[$key] 'connect' 'browser'
    if ($failure.data.flow -ne 'browser' -or !$failure.data.exceptionType -or !$failure.data.hresult) { throw 'missing diagnostics' }
    if ($failure.data.reason -ne $key -or $failure.data.stage -ne 'connect' -or ($failure | ConvertTo-Json) -match 'SECRET') { throw "unsafe failure $key" }
    if ($key -eq 'entra' -and $failure.data.aadsts -ne 'AADSTS53003') { throw 'missing Entra code' }
}
foreach ($dest in 'https://sharepoint.com.evil.test/x','http://test.sharepoint.com/x','https://user@test.sharepoint.com/x','https://127.0.0.1/') {
    $blocked=$false
    try { Read-Download ([uri]$dest) } catch { $blocked=$_.Exception.Message -eq 'download location' }
    if (!$blocked) { throw 'unsafe download' }
}
function Set-SafeTransport { }
function Invoke-MgGraphRequest {
    param($Method,$Uri,$OutputType,[switch]$SkipHttpErrorCheck,$Headers,$Body,$ContentType)
    if ($Method -ne 'POST' -or $Uri.IsAbsoluteUri -or $Uri.OriginalString -ne '/v1.0/me' -or !$SkipHttpErrorCheck) { throw 'wrong parameters' }
    if ($Headers.Prefer -ne 'test' -or [Text.Encoding]::UTF8.GetString($Body) -ne '{"x":1}') { throw 'wrong body' }
    $r = [Net.Http.HttpResponseMessage]::new([Enum]::ToObject([Net.HttpStatusCode],429))
    $r.Content = [Net.Http.StringContent]::new('{"error":{"code":"TooManyRequests"}}')
    $r.Headers.RetryAfter = [Net.Http.Headers.RetryConditionHeaderValue]::new([TimeSpan]::FromSeconds(5))
    return $r
}
$q = [pscustomobject]@{method='POST';version='v1.0';path='/me';bodyJson='{"x":1}';headers=[pscustomobject]@{Prefer='test'}}
$result = Send-Graph $q
if ($result.status -ne 429 -or $result.retryAfter -ne 5 -or $result.bodyJson -notmatch 'TooManyRequests') { throw 'invalid response' }
Write-Output 'PowerShell worker checks passed'
