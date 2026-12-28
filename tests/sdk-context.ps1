# Run in a fresh bundled pwsh. Only synthetic identities and an in-memory HTTP response.
param([Parameter(Mandatory)][string]$Package,[string]$Worker = "$Package/backend/worker.ps1")
$ErrorActionPreference = 'Stop'
. $Worker
Import-Module -Name "$Package/modules/Microsoft.Graph.Authentication/Microsoft.Graph.Authentication.psd1" -RequiredVersion 2.42.0

# The SDK loads its Core assembly into an isolated assembly load context.
$module = (Get-Command Get-MgContext).ImplementingType.Assembly
$core = [AppDomain]::CurrentDomain.GetAssemblies() | Where-Object { $_.GetName().Name -eq 'Microsoft.Graph.Authentication.Core' }
$sessionType = $core.GetType('Microsoft.Graph.PowerShell.Authentication.GraphSession', $true)
$session = $sessionType::Instance
$context = [Activator]::CreateInstance($module.GetType('Microsoft.Graph.PowerShell.Authentication.AuthContext', $true))
$context.Environment = 'Global'
$context.AuthType = 'Delegated'
$context.TokenCredentialType = 'InteractiveBrowser'
$context.ContextScope = 'Process'
$context.PSHostVersion = $PSVersionTable.PSVersion
$context.TenantId = 'resource'
$context.ClientId = 'demo'
$context.Scopes = @('User.Read')
$context.HomeAccountId = 'user.home'
$session.AuthContext = $context
$identity = Get-Identity
if ($identity.account -ne 'user.home' -or $identity.tenant -ne 'resource' -or $identity.accountSource -ne 'HomeAccountId') {
    throw 'Missing Account was not handled'
}

Add-Type -TypeDefinition @'
using System.Net.Http;
using System.Threading;
using System.Threading.Tasks;
public sealed class IdentityFixture : HttpMessageHandler {
    public int Requests;
    public bool Personal;
    protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct) {
        if (request.Method == HttpMethod.Get && request.RequestUri.AbsoluteUri == "https://graph.microsoft.com/v1.0/organization?$select=id")
            return Task.FromResult(new HttpResponseMessage(Personal ? System.Net.HttpStatusCode.BadRequest : System.Net.HttpStatusCode.OK) {
                RequestMessage = request,
                Content = new StringContent("{\"value\":[{\"id\":\"11111111-2222-3333-4444-555555555555\"}]}", System.Text.Encoding.UTF8, "application/json")
            });
        if (request.Method != HttpMethod.Get || request.RequestUri.AbsoluteUri != "https://graph.microsoft.com/v1.0/me?$select=id")
            throw new System.InvalidOperationException("unexpected identity lookup");
        Requests++;
        return Task.FromResult(new HttpResponseMessage(System.Net.HttpStatusCode.OK) {
            RequestMessage = request,
            Content = new StringContent("{\"id\":\"graph-user\"}", System.Text.Encoding.UTF8, "application/json")
        });
    }
}
'@
$handler = [IdentityFixture]::new()
$http = [Net.Http.HttpClient]::new($handler)
try {
    $http.BaseAddress = [uri]'https://graph.microsoft.com/v1.0/'
    $session.GraphHttpClient = $script:client = $http
    $context.HomeAccountId = $null
    $identity = Get-Identity
    if ($identity.account -ne 'graph-user' -or $identity.accountSource -ne 'GraphUserId' -or $handler.Requests -ne 1) {
        throw 'Unexpected /me identity'
    }
    $context.TenantId = $null
    $context.Scopes = $null
    $script:requestedScopes = @('User.Read')
    $script:allowProfileRead = $true
    foreach ($flow in 'InteractiveBrowser','DeviceCode') {
        $context.TokenCredentialType = $flow
        $handler.Personal = $false
        $identity = Get-Identity
        if ($identity.tenant -ne '11111111-2222-3333-4444-555555555555') { throw 'Missing organization' }
        $handler.Personal = $true
        $identity = Get-Identity
        if ($null -ne $identity.tenant -or $identity.account -ne 'graph-user') { throw 'Missing personal account' }
        if ($identity.scopes -isnot [array] -or $identity.scopes.Count -ne 0) { throw 'Unexpected SDK scopes' }
    }
} finally { $http.Dispose() }
Write-Output 'SDK context checks passed'
