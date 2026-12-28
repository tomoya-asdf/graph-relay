# One JSON-RPC message per UTF-8 line. Never write raw exceptions or Graph headers.
$ErrorActionPreference = 'Stop'
$ProgressPreference = $WarningPreference = $InformationPreference = 'SilentlyContinue'
[Console]::InputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$base = Split-Path $PSScriptRoot -Parent
$env:PSModulePath = Join-Path $PSHOME 'Modules'
$manifest = Join-Path $base 'modules/Microsoft.Graph.Authentication/Microsoft.Graph.Authentication.psd1'
$script:client = $null

function Write-Frame($value) {
    [Console]::WriteLine((ConvertTo-Json -InputObject $value -Depth 12 -Compress -WarningAction Stop))
}
function Stop-Context($field) {
    $script:contextField = $field
    throw 'context'
}
function Resolve-ResourceTenant($context) {
    $target = $script:requestedTenant
    $tenant = [string]$context.TenantId
    if ([string]::IsNullOrWhiteSpace($tenant)) {
        if (!$script:allowProfileRead -and $context.Scopes -notcontains 'User.Read') { Stop-Context 'TenantId' }
        # A guest's home directory is not necessarily the resource directory.
        # Query only the organization of the authenticated Graph session.
        try {
            $reply = Send-Graph @{method='GET';version='v1.0';path='/organization?$select=id'}
            if ($reply.status -in 400,403,404,405,501 -and (!$target -or $target -in 'common','consumers')) {
                # Personal accounts do not support /organization. Require a
                # resource-specific /me ID below, never a username or home ID.
                return $null
            }
            if ($reply.status -ne 200) { throw 'organization' }
            $org = (ConvertFrom-Json -InputObject $reply.bodyJson -DateKind String).value
            if ($org -isnot [array] -or $org.Count -ne 1 -or $org[0].id -isnot [string]) { throw 'organization' }
            $tenant = [guid]::ParseExact($org[0].id,'D').ToString()
            if ($tenant -eq [guid]::Empty.ToString()) { throw 'organization' }
        } catch { Stop-Context 'TenantId' }
    }
    if ($target -match '^[0-9a-f-]{36}$' -and $target -ne $tenant) { Stop-Context 'TenantId' }
    return $tenant
}
function Get-Identity {
    $c = Get-MgContext
    if ($null -eq $c) { Stop-Context 'Get-MgContext' }
    if ([string]$c.AuthType -ne 'Delegated') { Stop-Context 'AuthType' }
    if ([string]$c.Environment -ne 'Global') { Stop-Context 'Environment' }
    if ([string]::IsNullOrWhiteSpace($c.ClientId)) { Stop-Context 'ClientId' }
    $tenant = Resolve-ResourceTenant $c

    # Keep the same identifier across resume, status, requests and logout.
    $source = $script:accountSource
    if (!$tenant) {
        if ($source -and $source -ne 'GraphUserId') { Stop-Context 'TenantId' }
        $source = 'GraphUserId'
    }
    if (!$source) {
        if (![string]::IsNullOrWhiteSpace($c.Account)) { $source = 'Account' }
        elseif (![string]::IsNullOrWhiteSpace($c.HomeAccountId)) { $source = 'HomeAccountId' }
        else { $source = 'GraphUserId' }
    }
    switch ($source) {
        'Account' { $account = $c.Account }
        'HomeAccountId' { $account = $c.HomeAccountId }
        'GraphUserId' {
            # Only a fixed, read-only lookup using the existing delegated grant.
            if (!$script:allowProfileRead -and $c.Scopes -notcontains 'User.Read') { Stop-Context 'Account' }
            try {
                $me = Send-Graph @{method='GET';version='v1.0';path='/me?$select=id'}
                if ($me.status -ne 200) { throw 'me' }
                $account = (ConvertFrom-Json -InputObject $me.bodyJson -DateKind String).id
            } catch { Stop-Context 'GraphUserId' }
        }
        default { Stop-Context 'Account' }
    }
    if ($account -isnot [string] -or [string]::IsNullOrWhiteSpace($account)) { Stop-Context $source }
    # Some SDK contexts omit Scopes. Never report requested scopes as consented.
    $scopes = @(foreach ($scope in $c.Scopes) {
        if (![string]::IsNullOrWhiteSpace($scope)) { $scope }
    })
    return @{
        account=$account; accountSource=$source; tenant=$tenant; clientId=$c.ClientId
        authType=[string]$c.AuthType; cache=[string]$c.ContextScope
        scopes=$scopes; requestedScopes=$script:requestedScopes
    }
}
function Confirm-Identity($expected) {
    $c = Get-Identity
    if ($c.tenant -ne $expected.tenant) { Stop-Context 'TenantId' }
    if ($c.clientId -ne $expected.clientId) { Stop-Context 'ClientId' }
    if ($c.account -ne $expected.account -or $c.accountSource -ne $expected.accountSource) { Stop-Context 'Account' }
}
function Get-AuthFailure($exception, $stage, $flow) {
    # Emit classifications and diagnostic identifiers only. SDK exception
    # text may include a code, an account, a cache path or the HTTP response.
    $data = @{stage=$stage; reason='sdk'}
    if ($flow) { $data.flow = $flow }
    $message = 'Microsoft Graph sign-in failed; check the diagnostic identifiers and tenant settings'
    if ($stage -eq 'context') {
        $data.reason = 'context'
        $message = 'could not verify the Microsoft Graph sign-in context'
        if ($script:contextField) {
            $data.field = $script:contextField
            $message = switch ($script:contextField) {
                'AuthType' { 'only delegated user sign-in is supported' }
                'Environment' { 'could not verify the Global Microsoft Graph environment' }
                'TenantId' { 'could not verify the resource tenant; check User.Read, Graph connectivity and the selected tenant' }
                'ClientId' { 'could not verify the application; check the client ID' }
                'GraphUserId' { 'could not verify /me identity; check User.Read consent and Graph connectivity' }
                'Account' { 'could not verify the account; check User.Read consent and sign in again' }
                default { 'could not verify the Microsoft Graph sign-in context' }
            }
        }
    }
    for ($e=$exception; $null -ne $e; $e=$e.InnerException) {
        $data.exceptionType = $e.GetType().Name
        $data.hresult = '0x{0:X8}' -f $e.HResult
        if ($e.ErrorCode -in 'window_handle_required','authentication_canceled','invalid_client','invalid_grant','invalid_scope','unauthorized_client','access_denied','interaction_required','broker_error','wam_error','user_canceled','invalid_request') {
            $data.sdkCode = [string]$e.ErrorCode
        }
        if ($e.Message -match '\bAADSTS[0-9]{4,10}\b') {
            $data.aadsts = $Matches[0].ToUpperInvariant()
            $data.reason = 'entra'
            $message = 'Microsoft Entra rejected sign-in; check the AADSTS code with your administrator'
            break
        }
        if ($e.Message -eq 'login required') {
            $data.reason = 'interaction_required'
            $message = 'interactive sign-in required; run grelay auth login'
            break
        }
        if ($e.Message -match 'window handle|window_handle_required|parent_window|parent HWND' -or $data.sdkCode -eq 'window_handle_required') {
            $data.reason = 'window'
            $message = 'Windows sign-in requires a parent window; run in a desktop terminal or use auth login --device-code if permitted'
            break
        }
        if ($e -is [UnauthorizedAccessException] -or $e.GetType().Name -match 'CachePersistence|MsalCache' -or
            $e.Message -match 'shared lock file|keyring|keychain|cache persistence|\.IdentityService') {
            $data.reason = 'cache'
            $message = 'cannot access the Microsoft sign-in cache; check user permissions or run grelay host start then grelay auth login --mode host --session-only --device-code'
            break
        }
        if ($e -is [Net.Http.HttpRequestException] -or $e -is [Net.Sockets.SocketException] -or
            $e -is [Security.Authentication.AuthenticationException]) {
            $data.reason = 'network'
            $message = 'cannot reach Microsoft sign-in; check HTTPS access to login.microsoftonline.com, proxy and TLS settings'
        } elseif ($e -is [OperationCanceledException] -or $e -is [TimeoutException] -or $e.Message -match 'code_expired|expired_token' -or $data.sdkCode -in 'authentication_canceled','user_canceled') {
            $data.reason = 'expired_or_cancelled'
            $message = 'sign-in timed out or was cancelled; run auth login again'
        } elseif ($e -is [Management.Automation.ParameterBindingException] -or $e -is [TypeLoadException] -or $e -is [MissingMethodException] -or
            $e -is [DllNotFoundException] -or $e -is [IO.FileLoadException] -or $e -is [BadImageFormatException]) {
            $data.reason = 'module'
            return @{code=5;message='incompatible Graph authentication module; run grelay doctor';data=$data}
        } elseif ($flow -eq 'browser' -and $data.reason -eq 'sdk' -and ($e.Message -match '\bWAM\b|broker|msalruntime' -or $data.sdkCode -in 'broker_error','wam_error')) {
            $data.reason = 'broker'
            $message = 'Windows account broker failed; check Windows sign-in or use auth login --device-code if permitted'
        }
    }
    return @{code=3;message=$message;data=$data}
}
function Open-Session($p, $login) {
    $script:authStage = 'connect'
    $script:authFlow = if (!$login) { 'resume' } elseif ($p.deviceCode) { 'device-code' } else { 'browser' }
    $params = @{ Scopes=[string[]]$p.scopes; ContextScope='CurrentUser'; NoWelcome=$true; Environment='Global' }
    if ($login -and $p.sessionOnly) { $params.ContextScope = 'Process' }
    if ($p.clientId) { $params.ClientId = $p.clientId }
    if ($p.tenant) { $params.TenantId = $p.tenant }
    # A background resume must not open a browser or print a sign-in code.
    if ($p.deviceCode -or !$login) { $params.UseDeviceCode = $true }
    Connect-MgGraph @params -ErrorAction Stop -WarningAction Continue -InformationAction Continue 3>&1 6>&1 | ForEach-Object {
        $line = ([string]$_) -replace '\x1b\[[0-9;]*m','' -replace '[\x00-\x1f\x7f]',' '
        if ($params.UseDeviceCode -and $line -match 'https://(?:(?:www\.)?microsoft\.com|login\.microsoftonline\.com|login\.microsoft\.com|aka\.ms)/(?:devicelogin|device|link)\b') {
            if (!$login) { throw 'login required' }
            $script:authStage = 'device'
            Write-Frame @{device=$line}
        }
    }
    $script:client = $null
    $script:authStage = 'context'
    $script:requestedTenant = $p.tenant
    $script:requestedScopes = $params.Scopes
    $script:allowProfileRead = $script:requestedScopes -contains 'User.Read'
    $script:accountSource = $p.accountSource
    $identity = Get-Identity
    if ($p.sessionOnly -and $identity.cache -ne 'Process') { Stop-Context 'ContextScope' }
    $script:accountSource = $identity.accountSource
    $identity
}
function Set-SafeTransport {
    # Keep the SDK authentication handler (including token refresh) and replace
    # everything below it before first use. Do not trust SDK redirect/retry defaults.
    $http = [Microsoft.Graph.PowerShell.Authentication.Helpers.HttpHelpers]::GetGraphHttpClient()
    if ([object]::ReferenceEquals($script:client,$http) -and $null -ne $http) { return }
    if ($http.BaseAddress.Host -ne 'graph.microsoft.com' -or $http.BaseAddress.Scheme -ne 'https' -or !$http.BaseAddress.IsDefaultPort) { throw 'endpoint' }
    $field = [System.Net.Http.HttpMessageInvoker].GetField('_handler',[Reflection.BindingFlags]'NonPublic,Instance')
    $handler = $field.GetValue($http)
    while ($handler -is [System.Net.Http.DelegatingHandler] -and $handler.GetType().Name -ne 'AuthenticationHandler') {
        $handler = $handler.InnerHandler
    }
    if ($handler.GetType().Name -ne 'AuthenticationHandler') { throw 'unsupported SDK' }
    $transport = [System.Net.Http.HttpClientHandler]::new()
    $transport.AllowAutoRedirect = $false
    $transport.UseCookies = $false
    $handler.InnerHandler = $transport
    $http.MaxResponseContentBufferSize = 10MB
    $script:client = $http
}
function Read-Download($uri) {
    # Only follow the first Location from Graph. No cookies, credentials or Graph headers.
    if (!$uri.IsAbsoluteUri -or $uri.Scheme -ne 'https' -or !$uri.IsDefaultPort -or $uri.UserInfo -or $uri.Fragment -or
        $uri.IdnHost -notmatch '^[a-z0-9.-]+\.(sharepoint\.com|1drv\.com|onedrive\.live\.com)$') { throw 'download location' }
    $handler = [System.Net.Http.HttpClientHandler]::new()
    $handler.AllowAutoRedirect = $false
    $handler.UseCookies = $false
    $dl = [System.Net.Http.HttpClient]::new($handler)
    try {
        $dl.MaxResponseContentBufferSize = 10MB
        $bytes = $dl.GetByteArrayAsync($uri).GetAwaiter().GetResult()
        return @{status=200;body=@{hex=[Convert]::ToHexString($bytes)}}
    } finally { $dl.Dispose() }
}
function Send-Graph($p) {
    Set-SafeTransport
    $uri = [uri]::new(('https://graph.microsoft.com/' + $p.version + $p.path))
    if ($uri.Host -ne 'graph.microsoft.com' -or $uri.Scheme -ne 'https' -or !$uri.IsDefaultPort -or $uri.UserInfo) { throw 'uri' }
    $relative = [uri]::new($uri.PathAndQuery, [UriKind]::Relative)
    $params = @{Method=$p.method; Uri=$relative; OutputType='HttpResponseMessage'; SkipHttpErrorCheck=$true; Headers=@{}}
    if ($null -ne $p.headers) {
        foreach ($item in $p.headers.PSObject.Properties) {
            if ($item.Name -eq 'Content-Type') { $params.ContentType = $item.Value }
            else { $params.Headers[$item.Name] = $item.Value }
        }
    }
    if ($null -ne $p.bodyJson) {
        $params.Body = [Text.Encoding]::UTF8.GetBytes($p.bodyJson)
        if (!$params.ContentType) { $params.ContentType = 'application/json; charset=utf-8' }
    }
    if ($null -ne $p.upload) {
        $params.Body = [Convert]::FromHexString($p.upload)
        if (!$params.ContentType) { $params.ContentType = 'application/octet-stream' }
    }
    $response = Invoke-MgGraphRequest @params
    if ($response -isnot [System.Net.Http.HttpResponseMessage]) { throw 'unsupported response' }
    try {
        $status = [int]$response.StatusCode
        if ($p.download -and $status -eq 302) { return Read-Download $response.Headers.Location }
        if ($p.download -and $response.IsSuccessStatusCode) {
            $bytes = $response.Content.ReadAsByteArrayAsync().GetAwaiter().GetResult()
            return @{status=$status;body=@{hex=[Convert]::ToHexString($bytes)}}
        }
        $result = @{status=$status;bodyJson=$response.Content.ReadAsStringAsync().GetAwaiter().GetResult()}
        $after = $response.Headers.RetryAfter
        if ($after) {
            $delay = if ($after.Date) { $after.Date - [DateTimeOffset]::UtcNow } else { $after.Delta }
            $result.retryAfter = [math]::Max(0.0,[math]::Ceiling($delay.TotalSeconds))
        }
        return $result
    } finally { $response.Dispose() }
}

# Tests dot-source the functions with mock cmdlets.
if ($MyInvocation.InvocationName -eq '.') { return }
while ($null -ne ($line = [Console]::ReadLine())) {
    $script:authStage = $null
    $script:contextField = $null
    $script:authFlow = $null
    $failure = @{code=5;message='module unavailable or incompatible'}
    try {
        if (!$script:loaded) {
            if ($PSVersionTable.PSVersion.ToString() -ne '7.6.9') { throw 'runtime' }
            Import-Module -Name $manifest -RequiredVersion 2.42.0 -ErrorAction Stop
            $script:loaded = $true
        }
        $request = ConvertFrom-Json -InputObject $line -DateKind String
        $p = $request.params
        $failure = @{code=3;message='authentication required; check account and consent'}
        $result = switch -CaseSensitive ($request.method) {
            'doctor' {
                $failure = @{code=5;message='runtime integrity or module check failed'}
                $inventory = Join-Path $base 'manifest.json'
                $verified = 0
                if (Test-Path -LiteralPath $inventory) {
                    $files = (Get-Content -LiteralPath $inventory -Raw | ConvertFrom-Json).files
                    if (!$files) { throw 'empty inventory' }
                    foreach ($file in $files) {
                        if ((Get-FileHash -LiteralPath (Join-Path $base $file.path)).Hash -ne $file.sha256) { throw 'checksum' }
                        $verified++
                    }
                }
                $module = Get-Module Microsoft.Graph.Authentication
                if (!$module -or !(Get-Command Invoke-MgGraphRequest)) { throw 'module' }
                @{powershell=$PSVersionTable.PSVersion.ToString();module=$module.Version.ToString();verifiedFiles=$verified}
            }
            'login' { Open-Session $p $true }
            'resume' { Open-Session $p $false }
            'status' { Get-Identity }
            'logout' { Confirm-Identity $p; Disconnect-MgGraph | Out-Null; @{authenticated=$false} }
            'graph' {
                Confirm-Identity $p.identity
                $failure = @{code=4;message='Graph transport failed or SDK incompatible; verify outcome before repeating a write'}
                Send-Graph $p
            }
            default { throw 'unknown method' }
        }
        Write-Frame @{jsonrpc='2.0';id=1;result=$result}
    } catch {
        if ($script:contextField) { $script:authStage = 'context' }
        if ($script:authStage) { $failure = Get-AuthFailure $_.Exception $script:authStage $script:authFlow }
        Write-Frame @{jsonrpc='2.0';id=1;error=$failure}
    }
}
