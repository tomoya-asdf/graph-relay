function Set-SafeTransport {
    # SDK の内部構造に依存する処理は初期化時のみに限定する。
    # 認証と更新を SDK に任せ、再送と自動転送を無効にする。
    if ($null -ne $script:client) { return }
    $http = [Microsoft.Graph.PowerShell.Authentication.Helpers.HttpHelpers]::GetGraphHttpClient()
    if ($null -eq $http) { throw 'unsupported SDK' }
    if ($http.BaseAddress.Host -ne 'graph.microsoft.com' -or $http.BaseAddress.Scheme -ne 'https' -or !$http.BaseAddress.IsDefaultPort) { throw 'endpoint' }
    $field = [System.Net.Http.HttpMessageInvoker].GetField('_handler',[Reflection.BindingFlags]'NonPublic,Instance')
    if (!$field) { throw 'unsupported transport' }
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
