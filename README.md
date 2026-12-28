# GraphRelay

Microsoft Graph を CLI、Excel・Access VBA、Python などから共通利用するためのツールです。既定の Direct モードではコマンドごとに処理が完結します。認証セッションを共有する場合は、同じ実行ファイルから Host を起動できます。

## Windows で始める

[Releases](https://github.com/tomoya-asdf/graph-relay/releases) から本体 ZIP を **1つ** ダウンロードし、空のフォルダに展開して PowerShell を開きます。一般的な Intel・AMD 搭載 PC では `lite-win-x64.zip` で終わるファイル、Windows on Arm では `lite-win-arm64.zip` で終わるファイルを選びます。初回の追加ダウンロードを避ける場合は `lite-` の付かない同梱版を使います。

```powershell
.\grelay.exe --version
.\grelay.exe auth login --device-code
.\grelay.exe auth status
.\grelay.exe get /me
```

コードが表示されたら Microsoft の認証ページを開き、自分の端末に表示されたコードを入力します。コードを他人に伝えないでください。ブラウザー認証は `.\grelay.exe auth login --browser` で選択できます。Linux では `./grelay` を使います。

## ユーザー委任で利用する

GraphRelay はサインインしたユーザーの代わりに Microsoft Graph を呼び出します。`--browser` と `--device-code` はどちらも[ユーザー委任認証](https://learn.microsoft.com/ja-jp/graph/permissions-overview)です。操作できる範囲は、本人のアクセス権とアプリに許可されたスコープの両方で決まります。クライアントシークレットは使いません。

```powershell
.\grelay.exe auth login --browser --scopes User.Read
.\grelay.exe auth status
.\grelay.exe get /me --query '$select=id,displayName'
```

Windows の `--browser` では、[Microsoft Graph PowerShell の既定の動作](https://github.com/microsoftgraph/msgraph-sdk-powershell/blob/main/docs/authentication.md#web-account-manager-wam)により、Windows のアカウント選択画面が開く場合があります。どちらの方式も [Connect-MgGraph](https://learn.microsoft.com/powershell/microsoftgraph/authentication-commands) のキャッシュを再利用できる場合は、画面やコードが表示されずに完了することがあります。

`authenticated: true` は認証成功を示します。`context.requestedScopes` は要求した権限、`context.scopes` は SDK が返した権限です。SDK から権限の一覧を取得できない場合は `[]` と表示します。`User.Read` で自分の情報を読めるかは、上の `get /me` で確認できます。

`context.accountSource` は本人確認に使った項目です。アカウント名が空の場合、`context.account` に Microsoft のアカウント識別子（`HomeAccountId`）を表示します。どちらも取得できない場合は、`User.Read` があるときだけ [自分のユーザー情報](https://learn.microsoft.com/graph/api/user-get) の ID（`GraphUserId`）を確認します。

SDK がテナント ID を返さない場合は、`User.Read` を使い接続先の[組織 ID](https://learn.microsoft.com/graph/api/organization-list) を取得します。個人アカウントなど組織情報を取得できない場合は、特定のテナントを指定していないときに限り `/me` の ID で本人を照合し、`context.tenant` は `null` になります。組織を限定する場合は `--tenant` に対象のテナント ID を指定してください。

メール本文の読み取りも必要なら、現在のセッションを `.\grelay.exe auth logout` で終了してから `.\grelay.exe auth login --browser --scopes 'User.Read,Mail.Read'` で必要な権限を要求します。組織の設定によって管理者の同意が必要です。

## 0.2 の主な操作

```powershell
.\grelay.exe host start
.\grelay.exe auth login --mode host --isolated --profile work --device-code --scopes User.Read,Calendars.Read
.\grelay.exe calendar today --mode host --profile work --timezone Asia/Tokyo
```

プロファイルごとに別の Worker が動きます。`--isolated` は認証を Host 内に限定し、終了後は再ログインが必要です。従来の Direct 利用では SDK の CurrentUser キャッシュを使います。

[CLI ガイド](docs/cli.md) に大容量転送の再開、差分取得、定期同期の例があります。配布物の署名付き来歴は GitHub CLI の `gh attestation verify <ダウンロードしたファイル> --repo tomoya-asdf/graph-relay` で確認できます。

## ランタイム

| 配布形式 | 利用方法 |
| --- | --- |
| Lite 版 | 初回ログイン時に PowerShell 7.6.9 と Microsoft.Graph.Authentication 2.42.0 を取得し、ハッシュを照合してユーザー専用フォルダに展開します。次回からは取得済みのファイルを再利用します。 |
| 同梱版 | 展開したフォルダをそのまま使います。実行ファイル、`runtime`、`modules`、`backend`、`manifest.json` を一緒に保管してください。通常の利用ではランタイムのダウンロードは発生しません。 |

Lite 版の初回準備には GitHub Releases、PowerShell Gallery、各転送先への HTTPS 接続、curl、tar、OS のハッシュ計算ツールが必要です。Windows では標準の `curl.exe`、`tar.exe`、`certutil.exe` を使います。

ランタイムだけ先に準備するには `grelay runtime install`、導入後の確認には `grelay doctor` を使います。設定、キャッシュ、ログイン情報は配布フォルダとは別に保存します。

## 困ったとき

- **サインイン後に `reason=context` が出る**　`error.data.field` に確認できなかった項目が表示されます。`TenantId` の場合は対象のテナントを `--tenant` で指定してください。`Account` や `GraphUserId` の場合は `User.Read` の同意と Microsoft Graph への接続を確認します。問い合わせ時は `field` だけで十分です。アカウント名や識別子は送らないでください。
- **Windows のログイン画面が開かない**　`error.data.reason` が `window` または `broker` の場合は、Windows にサインインしているデスクトップの PowerShell から実行してください。組織で許可されていれば `.\grelay.exe auth login --device-code --scopes User.Read` でも委任認証できます。
- **`runtime download failed`**　エラーに表示された URL への HTTPS 接続を確認します。ネットワーク制限がある場合は同梱版か、同じ OS・CPU の環境で取得した検証済みキャッシュを使います。
- **オフラインで準備したい**　PowerShell の公式アーカイブ、`graph-2.42.0.xml`、`graph-2.42.0.nupkg` を次の保存先に置き、`grelay runtime install --offline` を実行します。Windows は `%LOCALAPPDATA%\GraphRelay\downloads`、Unix は `~/.graph-relay/downloads`、`GRELAY_HOME` 指定時はその下の `downloads` です。ハッシュが一致しないファイルは使用せず、正規の配布元から再取得してください。
- **展開先が破損している**　Lite 版では Host を停止してから、`doctor` が示す該当バージョンの `backend-...` フォルダだけを退避し、`runtime install` を再実行します。同梱版は空のフォルダに再展開します。
- **認証に失敗する**　`error.data.reason` が `network` の場合は Microsoft のログイン先への HTTPS 接続とプロキシを確認します。`entra` の場合は `error.data.aadsts` を管理者に伝え、組織の認証ポリシーや同意を確認してください。デバイスコードやトークンは共有しないでください。
- **キャッシュにアクセスできない**　`reason` が `cache` の場合は、同じユーザーの別の認証処理が完了してから再試行し、保存先の権限を確認してください。次の手順で Host のプロセス内だけに認証を保持することもできます。以後の操作にも `--mode host` が必要です。Host の停止やワーカーの終了後は再ログインしてください。

```powershell
.\grelay.exe host start
.\grelay.exe auth login --mode host --session-only --device-code
.\grelay.exe auth status --mode host
.\grelay.exe get /me --mode host
.\grelay.exe auth logout --mode host
.\grelay.exe host stop
```

詳細は [CLI リファレンス](docs/cli.md) と [認証・セキュリティ](docs/design.md) を参照してください。Python・VBA クライアントと各言語のサンプルは別配布の clients アーカイブにあります。

GraphRelay 本体は [MIT ライセンス](LICENSE) です。第三者のソフトウェアには各提供者の条件が適用されます。

<!-- clients -->
## クライアントとサンプル

本体と clients アーカイブを展開します。各サンプルはログインした OS ユーザーで実行してください。

| 言語 | クライアント・例 |
| --- | --- |
| Python 3.10 以上 | [使い方](docs/python.md)・[クライアント](clients/python/graphrelay.py)・[サンプル](examples/python/client.py)・[CLI の直接呼び出し](examples/python/cli.py) |
| VBA | [使い方](docs/office.md)・[共通クラス](clients/vba/GraphRelayClient.cls)・[Excel](examples/vba/ExcelExample.bas)・[Access](examples/vba/AccessExample.bas) |
| C# | [CLI](examples/csharp/Program.cs) |
| Rust | [IPC](examples/rust/ipc.rs) |
| TypeScript | [REST](examples/typescript/rest.ts) |

Excel・Access は `GetRows` で二次元配列を受け取ります。書き込みも `graph.Patch("/me/messages/ID", Array("isRead", True))` のように配列、辞書、Excel の2列の範囲から指定できます。JSON パーサーは不要です。メール取得には `work` プロファイルで [Office ガイド](docs/office.md) のログイン手順を実行します。

IPC は `grelay host start`、REST は `grelay api start` で有効にします。詳細は [外部連携仕様](docs/interfaces.md) を参照してください。

<!-- development -->
## ビルドと検証

[変更履歴](CHANGELOG.md) に各バージョンの追加機能と移行時の注意点をまとめています。

```sh
cargo fetch --locked
cargo build --locked -p grelay-cli
cargo xtask test
cargo xtask dist --lite --offline
cargo xtask verify --lite
```

Windows x64 では `dist/GraphRelay-0.2.0-lite-win-x64.zip` と `dist/GraphRelay-0.2.0-clients.zip`、各 ZIP の SHA-256 ファイルが生成されます。公式配布元に接続できる環境では `cargo xtask dist` で同梱版を作成し、`cargo xtask verify` で確認できます。どちらの本体にも開発用プロジェクトやサンプルは含めません。

開発環境、テスト、配布物の構成については [ビルドと配布](docs/build.md) を参照してください。
