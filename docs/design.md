# 構成と信頼境界

```text
外部プログラム → grelay CLI ─ Direct ────────────┐
                     └─ IPC ─→ Host ───────────┤
外部プログラム → 127.0.0.1 REST ─┘               ↓
                                      grelay-core
                                  認証照合・要求検査・再試行
                                              ↓ UTF-8 JSON 行
                                      PowerShell 7 worker
                                   Microsoft.Graph.Authentication
                                              ↓
                                    graph.microsoft.com
```

`grelay-cli` は入力、対話確認、表示、ファイルを担当します。`grelay-host` は同じバイナリにリンクし、IPC と REST からの要求を同じプロファイル別キューで処理します。`grelay-core` がプロファイル、セッションの排他、JSON、URL 制限、ページ送り、再試行、ワーカーの起動と破棄を担当します。`xtask` は試験、監査、計測、配布を管理します。

Direct は Graph 操作、ログイン、キャッシュ照合、診断などで必要になった時だけ子プロセスを起動し、終了時に停止・回収します。Host は子を再利用します。時間切れ、異常終了、認証世代の変更で破棄します。失敗した要求は再実行せず、次回の要求で新しいワーカーを起動します。同じプロファイルの別の Direct プロセスが処理中の場合など、ロック競合時は終了コード6を返します。

## 認証

[公式の認証コマンド](https://learn.microsoft.com/powershell/microsoftgraph/authentication-commands) と [Connect-MgGraph](https://learn.microsoft.com/powershell/module/microsoft.graph.authentication/connect-mggraph) を使用します。既定アプリの ID を埋め込まず、クライアント ID 省略時の公式モジュールの動作を利用します。SDK の MIT ライセンスが Microsoft 所有のアプリ ID を第三者製品で独自利用する許可を与えるとは判断していません。テナントの同意設定、条件付きアクセス、組織の利用許諾を確認し、必要なら管理者承認済みの独自アプリを指定します。対象は Global クラウドの委任認証です。

- `Connect-MgGraph -ContextScope CurrentUser` と公式モジュールにトークンの保存・更新を委ねます。非対話の再接続ではデバイスコード方式でキャッシュを利用し、新たなコードの要求はエラーにします。ブラウザーとデバイスコードのキャッシュ互換性は実機確認が必要です。
- Windows のユーザー保護機能、macOS Keychain、Linux Secret Service などの状態に依存します。ヘッドレス環境や WSL 等ではプロセス内キャッシュに限定される場合があります。その際は Host を起動して `auth login --mode host` を使い、以後も同じ Host に接続します。
- 旧 `binding.json` は初回利用時にプロファイル名を16進化した `binding-<hex>.json` に移します。移行先がある場合は停止します。ファイルにはプロファイル、アカウント、テナント、クライアント ID、スコープ、設定と世代を保存します。Graph のアクセストークンや更新トークンは要求・保存しません。`Get-MgContext` のアカウント、テナント、クライアント ID を照合してから送信します。
- Global 環境、委任認証、クライアント ID を確認し、SDK のテナント ID が空の場合は `User.Read` で `GET /organization?$select=id` を照会します。結果は単一の組織の GUID に限定し、指定されたテナント GUID と照合します。ゲストのホームテナントから接続先を推測しません。
- 組織を確認できた場合、本人確認には `Account`、`HomeAccountId`、`GET /me?$select=id` の順に利用します。組織の照会が 400、403、404、405、501 で、テナント指定が未設定、`common`、`consumers` の場合に限り、`/me` の ID を必須とし、テナントを未取得として記録します。再接続時はテナントの有無、ID、アカウント識別子の種類と値、クライアント ID を照合します。
- 複数プロファイルを併用できます。`--isolated` は各プロファイルの Worker に Process キャッシュを持たせます。既定の CurrentUser では`GRELAY_HOME` を分けても公式キャッシュは同じ OS ユーザーで共有され得ます。別の Graph PowerShell セッションのログイン・ログアウトと競合する可能性があります。強い分離には別 OS ユーザーが必要です。

## 送信と再試行

CLI と外部 API は相対パスだけを受け取ります。絶対 URL、二重スラッシュから始まるパス、バックスラッシュ、親パス、制御文字等を拒否します。ページ送りでは HTTPS の `graph.microsoft.com` と現在の API バージョンを再確認します。バッチ内部も検査します。許可するヘッダーは Accept、Content-Type、ConsistencyLevel、Prefer、If-Match、If-None-Match、Range、client-request-id、return-client-request-id、ocp-client-name、ocp-client-version、Content-Language、Accept-Language です。

[公式 SDK の HTTP 構成](https://github.com/microsoftgraph/msgraph-sdk-powershell/blob/main/src/Authentication/Authentication.Core/Http/GraphHttpClientFactory.cs) には再試行と転送処理があります。`Invoke-MgGraphRequest` の既定の再送を防ぐため、最初の送信前に SDK の認証ハンドラーを保持し、下位ハンドラーを自動転送・Cookie 無効のものに置換します。SDK 固有の初期化は `transport.ps1` に集約しています。内部の `_handler` フィールド等に依存します。構成を取得できない場合は送信前に停止します。モジュール更新時には必ず実機で再検証してください。

408、429、502、503、504 の GET だけを対象に Retry-After 秒数または HTTP 日付を優先し、なければ1、2、4秒と待ち時間を増やします。残り時間を超える場合は停止します。一般要求の 3xx は拒否します。[OneDrive ダウンロード](https://learn.microsoft.com/graph/api/driveitem-get-content)だけは Graph が返す302の転送先を検査し、`sharepoint.com`、`1drv.com`、`onedrive.live.com` の HTTPS サブドメインに限り、認証ヘッダーなしの別クライアントで1回取得します。任意の事前認証 URL は入力できません。分割 PUT も転送先を検査し、Graph の認証ヘッダーを付けません。

## 運用上の注意

信頼するディレクトリに展開してください。診断は破損検出用です。マニフェストごと書き換えられた場合の真正性は保証しません。Host と REST で書き込み可能な範囲はログインしたユーザーの許可範囲です。ユーザー単位の IPC と REST キーを持つプロセスを信頼する設計です。同じユーザーの別プロセス、管理者、侵害済みの端末からの保護やサービス拒否への完全な耐性はありません。

通常のログに URL、本文、認証情報を含めません。標準出力は依頼したデータそのものです。応答内の代表的なトークン名や事前認証 URL はマスクしますが、任意の Graph データに含まれる個人情報等を自動で識別することはできません。保存先の権限、クリップボード、コマンド履歴にも注意してください。

## Rust の依存ライブラリ

CLI 引数の解釈には clap、JSON の読み書きには Serde と serde_json、URL には url と percent-encoding を使います。重複キー、サイズ、深さ、Graph の接続先はアプリ側でも検査します。エラーは thiserror で管理し、終了コードと JSON で呼び出し元に伝えます。詳細ログを有効にすると tracing で操作名、モード、経過時間、成否だけを標準エラーに出力します。

PowerShell の入出力と期限管理は Tokio を使います。REST は Hyper と Tokio で同時に最大 16 接続を処理し、要求を上限 4 件のキューで Host に渡します。認証状態を持つワーカーは IPC と REST の間で共有し、同一プロファイルを直列化します。最大8プロファイル、各4件待ち、待ち時間の上限は1秒です。利用中の Worker とプロセス内認証を保護し、空きが必要なときは最終利用が古い Worker を解放します。全枠使用中はコード6を返します。

## 転送と同期の状態

`GRELAY_HOME` の upload ファイルには事前認証 URL、delta ファイルには次の取得位置を保存します。どちらも機密情報です。本人専用の設定ディレクトリを使い、ログ、バックアップ共有、問い合わせには含めないでください。Unix の新規状態ファイルは 0600、Windows は設定ディレクトリの ACL を継承します。中断した転送の不要な状態は宛先の確認後に削除してください。

同期は出力に成功してからチェックポイントを更新します。途中終了で最終ページが重複する場合があります。Graph のホストとバージョンを検査し、再ログインで以前の取得位置を使えないようにします。取得したデータを外部で適用したことまでは確認しません。

## コードの構成と検証範囲

| 場所 | 主な責務 |
| --- | --- |
| grelay-cli/src/args.rs、settings.rs、calendar.rs | 引数検査、ログイン設定、地域別の検索期間 |
| grelay-cli/src/office.rs、output.rs | Office の型付き入力と表形式出力。共通の Graph 要求へ変換し、通常の権限検査を適用 |
| grelay-cli/src/jobs | 転送と同期。状態ファイル名の検査は jobs.rs、通常要求と差分取得の経路選択は main.rs の dispatch に集約 |
| grelay-host/src/pool.rs、http/policy.rs | Worker の並列実行とクライアント別の REST 認可 |
| xtask/src/testing.rs | テスト種別の選択、実認証テスト、Windows の Explorer 検査 |
| tests/rust、tests/fixtures | 一時環境、モック、CLI・IPC・REST 統合試験、転送中断と再開、ベンチマーク。転送試験の HTTP 応答はメモリ内で生成 |
| tests/powershell | PowerShell 固有のコマンドレット、SDK コンテキスト、モジュール展開・インポートの試験 |
| tests/python | 標準ライブラリのみを使ったクライアント試験 |
