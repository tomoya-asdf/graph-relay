# CLI リファレンス

## 初回セットアップ

Lite 版は初回の `auth login` で必要なランタイムを自動取得します。先に `grelay runtime install` で準備することもできます。準備済みキャッシュだけを使う場合は `grelay runtime install --offline` を選びます。`doctor` はダウンロードを行わず、不足ファイルと場所を報告します。同梱版は EXE の隣にあるランタイムを優先し、不完全なパッケージは拒否します。

## 認証とプロファイル

`auth login` は Microsoft.Graph.Authentication の `Connect-MgGraph` を呼び出します。`--device-code` は `-UseDeviceCode` を指定し、`--browser` は SDK の対話認証を使います。既存の認証を利用できるときはどちらも画面やコードを表示せずに完了することがあります。

`auth login` と `auth status` の `context.requestedScopes` は接続時に指定したスコープです。`context.scopes` は `Get-MgContext` が返したスコープで、未取得の場合は空配列です。要求しただけでは権限の付与を確認できません。組織の情報が取得できず、本人を `/me` で照合した場合は `context.tenant` が `null` になることがあります。

ログイン成功時の `context.accountSource` は `Account`、`HomeAccountId`、`GraphUserId` のいずれかです。`context.account` はその項目の値を返します。`GraphUserId` の場合、本人確認のたびに `GET /me?$select=id` を実行します。アカウント情報を照合できない場合は `error.data.field` に項目名だけを返します。

`auth login --mode host --session-only --device-code` は起動済みの Host でプロセス内だけに認証を保持します。通常のログイン設定には保存されません。Direct や再起動した Host からは再利用できません。ログアウトも同じ Host で行ってください。ワーカー終了後のログアウトではローカルの関連付けだけを削除し、`localOnly:true` を返します。

認証エラーの `data.stage` は接続開始時の `connect`、コード通知後の `device`、本人確認時の `context` を区別します。`data.reason` は `window`、`broker`、`cache`、`network`、`entra`、`expired_or_cancelled`、`interaction_required`、`context`、`module`、分類できない場合の `sdk` です。追加の診断情報として方式、例外の型、HRESULT、特定できた場合は SDK または Entra のエラーコードを返します。例外の原文は出力しません。

```sh
grelay auth login --profile work --scopes User.Read,Mail.Read
grelay profile use work
grelay profile list
grelay profile show work
grelay auth status
grelay auth logout --profile work
grelay auth login --device-code --tenant example.onmicrosoft.com --client-id YOUR-APP-ID --profile alternate
grelay get /me --profile alternate
```

- 初期プロファイルは `default`、スコープは `User.Read`、初回は `--browser` 相当の対話認証です。Windows ではアカウント選択画面が開く場合があります。`--device-code`、`--browser` はどちらもユーザー委任方式です。`auth login` と `auth status` の成功時には `context.authType` で `Delegated` を確認できます。指定を省いた項目はそのプロファイルの以前の設定を使います。
- ログイン成功時にプロファイルを登録します。既定の選択を変更するには `profile use` を実行します。名前は英数字、ハイフン、下線の1〜64文字です。プロファイルを選択してもログイン処理は走りません。
- `--client-id` の省略時は公式モジュールの既定アプリに委ねます。組織が独自登録を求める場合は管理者承認済みのパブリッククライアントとテナントを指定します。アプリ専用認証やクライアントシークレットによる認証は扱いません。
- `auth status` はアカウント、テナント、クライアント、スコープ、キャッシュの範囲を返します。`authenticated:false` はローカルに関連付けがない状態です。再認証や権限追加が必要ならログアウト後に必要なスコープだけを指定して再ログインします。
- `auth logout` はローカルの関連付けを解消し、同じアカウントと確認できた場合に公式の `Disconnect-MgGraph` を実行します。失敗した場合は公式キャッシュが残る可能性があります。詳細は[設計](design.md)を参照してください。

## 要求

```sh
grelay get /me --query '$select=id,displayName'
grelay get /me/messages --query '$top=10' --all --output csv --out messages.csv
grelay get /me/events --header 'Prefer: outlook.timezone="Tokyo Standard Time"'
grelay get /me/drive/root/children --beta
grelay post /me/events --body event.json --dry-run
grelay patch /me/events/ITEM-ID --body changes.json
grelay put /me/drive/items/ITEM-ID/content --body data.json
grelay delete /me/events/ITEM-ID
grelay batch --body batch.json
grelay upload /me/drive/root:/note.txt:/content note.txt
grelay download /me/drive/items/ITEM-ID/content local.bin
```

- パスは `/` で始め、ホストと API バージョンは含めません。既定は `v1.0`、`--beta` は変更の可能性がある API に接続します。`--query` と `--header` は複数回指定できます。シェルによる `$` の展開に注意してください。
- `--body` は UTF-8 JSON のファイル名または標準入力を表す `-` を取ります。`request --body -` では `{"method":"GET","path":"/me"}` のように要求全体を渡せます。詳細は clients アーカイブの `docs/interfaces.md` を参照してください。JSON に重複キーを含めないでください。
- GET 以外は確認が必要です。自動処理では意図を確認した上で `--yes --non-interactive` を使います。`--dry-run` は構文を検査し、メソッド・パス・バージョンを返します。アクセス権限やサーバー上の存在は調べません。`--non-interactive` は対話ログインを拒否します。
- `--all` はコレクションの `value` を結合します。上限は1,000ページ、累計約24 MiBです。追加のメタデータは保持しません。JSON 入力は8 MiB、深さ64、値30万個までです。通常のファイル送信は3 MiB、受信は10 MiBが目安です。`download` は新規ファイルだけに書き込みます。
- 一括要求は Graph の `requests` 配列を含むオブジェクトを指定します。最大20件で、各 `url` は相対パスです。個別に失敗しても外側の HTTP は成功することがあります。必ず `responses[].status` を確認します。自動再送は行いません。

```json
{"requests":[{"id":"1","method":"GET","url":"/me"},{"id":"2","method":"GET","url":"/me/messages?$top=2"}]}
```

## Microsoft 365 の読み取り

| コマンド | API | 委任スコープの例 |
| --- | --- | --- |
| `mail list [--unread]` | `/me/messages` | Mail.Read |
| `calendar today` / `calendar week` | `/me/calendarView` | Calendars.Read |
| `drive ls` | `/me/drive/root/children` | Files.Read |
| `todo list` | `/me/todo/lists` | Tasks.Read |

日付範囲は UTC で、週の開始は月曜日です。`calendar today|week --timezone local` は端末の地域、`--timezone Asia/Tokyo` は指定した IANA タイムゾーンを使います。夏時間を含め両端の午前0時を個別に UTC に換算します。指定は検索範囲に適用されます。

## Host、API、設定

```sh
grelay host start
grelay host status
grelay get /me --mode host
grelay host restart
grelay api start
grelay api status
grelay api stop
grelay host stop
grelay config show
grelay config set timeout 90
grelay config set mode direct
```

`host serve` はフォアグラウンド用です。`api start` は必要なら Host も起動します。`api stop` の後も Host は残ります。Host 再起動時に REST は無効に戻ります。`--mode direct|host` は設定を上書きします。明示した Host に接続できない場合はエラーで終了します。

設定は Windows の `%LOCALAPPDATA%\GraphRelay`、Unix の `~/.graph-relay` 内の `config.json` に保存します。`GRELAY_HOME` でユーザー専用の絶対パスに変更できます。親ディレクトリは事前に用意します。Unix では所有者本人、権限 0700 が必要です。

| config set のキー | 既定値 | 意味 |
| --- | --- | --- |
| mode | direct | direct / host |
| timeout | 60 | 1〜3600秒。`--timeout` が優先。対話ログインの既定値は300秒 |
| retries | 2 | 0〜6回。GET の429、503、504のみ |
| idle | 900 | 0〜86400秒。0で自動終了を無効化 |
| port | 47651 | 1024〜65535。ループバックのみ |
| verbose | false | true で標準エラーに処理時間などを出力 |

プロファイルの内容は `auth login` で更新します。Host の idle、REST タイムアウト変更後は Host を再起動し、ポート変更後は API を再起動します。

## 出力・診断

`get -` は改行を含まない UTF-8 のパスを標準入力から受け取ります。`--output vba` は先頭行に列名を置いたタブ区切りの表を返します。各セルは `u` の後ろに UTF-16 コード単位を 4 桁の 16 進数で並べます。入れ子の値は空欄です。

既定は UTF-8 JSON です。`--output csv|table` は配列または `value` を行に変換し、ネストは JSON 文字列にします。CSV の危険な先頭文字にはアポストロフィを付けます。正確な型が必要なら JSON を使います。`--out FILE` は新規ファイル専用です。出力失敗でも書き込み要求が既に完了していることがあります。

`--verbose` は処理の種類、モード、経過時間、成否を標準エラーへ出力します。対話ログイン時のデバイスコードは本人向けに同じストリームへ表示します。認証時の標準エラーを記録しないでください。`doctor` は使用するランタイムの起動・モジュール読み込みと、配布マニフェストがあれば各ハッシュを調べます。`--version`、`--help`、`completion bash|zsh|fish|powershell` も利用できます。補完は先頭コマンドが対象です。

| 終了コード | 意味 |
| --- | --- |
| 0 | 成功 |
| 2 | 入力・設定・確認が不正 |
| 3 | 認証、権限、プロファイル不一致 |
| 4 | Graph の応答または通信エラー |
| 5 | 実行環境、ファイル、バックエンドの異常 |
| 6 | Host に接続できない、セッション使用中 |
| 7 | 時間切れ。書き込み結果は要確認 |

## セッション分離

```sh
grelay host start
grelay auth login --mode host --profile work --isolated --device-code
grelay auth status --mode host --profile work
grelay auth logout --mode host --profile work
```

`--isolated` はプロファイルに保存され、以後のログインも Host の Process キャッシュを使います。通常の認証に戻すときはログアウト後に `auth login --profile work --shared-cache` を実行します。`--session-only` は1回限りです。Host 停止や Worker 異常終了後の Process キャッシュは復元できません。

## 大容量転送

```sh
grelay upload /me/drive/root:/backup.bin:/createUploadSession backup.bin --mode direct --session --state backup --yes
grelay download /me/drive/root:/backup.bin:/content copy.bin --mode direct --stream
```

対象ファイルへの書き込みには Files.ReadWrite などの委任権限が必要です。大容量転送は Direct で実行し、通常の転送と独立に既定3600秒の期限を設けます。`--timeout` は1〜3600秒です。空ファイルは通常の upload を使います。

分割サイズは5 MiBです。進捗は標準エラーに送信済みバイト数と総数で表示します。非対話時は省略します。中断後は同じファイルとコマンドでサーバーに次の位置を照会します。ファイルの SHA-256、宛先、API バージョン、認証世代を照合し、連続した残り範囲だけを再開します。最終応答が不明な場合は宛先で完了を確認してください。期限切れや再ログイン後は別の状態名で開始します。完了時に再開ファイルを削除します。

ダウンロードは一時ファイルに書き、完了後にハードリンクで新しい名前を付けます。既存の出力先は拒否します。ハードリンク対応の保存先が必要です。

## 差分取得と定期同期

```sh
grelay delta /me/drive/root/delta --state files
grelay sync /me/drive/root/delta --state archive --directory ./changes --interval 900
```

事前に changes フォルダを作り、本人だけにアクセスを許可します。delta は1回の取得でページごとの JSON 行（value、complete）と最後の集計行を出力します。`--one-page` で1ページに限定できます。sync は指定フォルダに空でないページを JSON ファイルで保存します。フォルダ省略時は標準出力へ送ります。同期対象は変更レコードで、実ファイルの複製や削除は行いません。削除通知や再送分は利用側で ID ごとに処理します。

`--interval` は完了から次回までの秒数（5〜86400）です。省略時は1回実行します。Ctrl+C で終了し、同じコマンドで再開します。OS の定期ジョブでは interval を外し、同一ユーザーで実行してください。エラー時は停止します。1回に最大1000ページで、タイムアウトはページ単位です。410、再ログイン、検索条件変更時は出力先を確認し、`--reset` で初回取得からやり直します。状態名は英数字、下線、ハイフンで1〜64文字、プロファイル名との合計は95文字までです。

## Office からの入力

`request --input vba --output vba --yes` は標準入力からメソッド、パス、型付きのフィールドを受け取ります。`--body` とは併用できません。要求の検査、ログイン状態の照合、タイムアウトは通常の request と共通です。[Office の例](office.md) と [通信形式](interfaces.md) を参照してください。
