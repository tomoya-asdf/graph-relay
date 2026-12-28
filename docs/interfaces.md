# 外部プログラムからの利用

[Python クライアント](python.md) は CLI、Host、REST に対応します。

## CLI

単発利用なら実行ファイルを直接起動します。シェル文字列へのデータ連結を避け、実行ファイルの絶対パスと引数配列を使います。`grelay request --body - --mode direct --non-interactive` の標準入力に次の JSON を渡し、入力を閉じてください。

```json
{"method":"GET","path":"/me/messages?$top=5","profile":"work","headers":{"Prefer":"outlook.body-content-type=\"text\""},"version":"v1.0","all":false}
```

必須は `method` と `path` です。`method` は大文字の GET、POST、PATCH、PUT、DELETE を受け付けます。`body` に JSON 値を渡せます。GET、DELETE のボディは受け付けません。GET のページ自動取得には `all:true` を指定します。`version` は v1.0 または beta です。書き込みを自動化する場合は要求内容を検査してから `--yes` を付けます。

成功時は標準出力に Graph の JSON 値を返し、内容のない成功は `null` になります。エラー時は終了コードを確認します。標準エラーの最終行の形式は次の通りです。

```json
{"error":{"code":3,"message":"insufficient permission or policy restriction","data":{"status":403,"graphCode":"Forbidden","retryAfter":null}}}
```

`data` は null の場合があります。`code` は [CLI 終了コード](cli.md) と同じ分類です。要求が実行されたか分からない場合は書き込みを再送しないでください。[Python](../examples/python/cli.py) と [C#](../examples/csharp/Program.cs) の例は最初の引数に実行ファイルのパスを取ります。

## IPC

`grelay host start` 後に設定ディレクトリから接続先を取得します。

- Windows は `pipe` の内容である `\\.\pipe\GraphRelay-<ランダム名>` に双方向のバイトストリームとして接続します。毎起動時に名前が変わり、ユーザー SID の ACL とリモート拒否を設定します。
- Linux・macOS は `relay.sock` に接続します。親ディレクトリが本人専用であることを起動時に確認します。OS のソケットパス長制限を超える場合は短い `GRELAY_HOME` を指定してください。

1接続1要求。UTF-8、末尾 LF、1行の JSON-RPC 2.0 形式です。要求は改行込み8 MiB まで、クライアント側の応答上限は約24 MiB です。`id` は非負整数または128バイトまでの文字列、`params` はオブジェクトです。拡張フィールド `timeout` は秒単位の任意指定です。通知と JSON-RPC 自体のバッチには対応しません。

```json
{"jsonrpc":"2.0","id":1,"method":"graph","timeout":60,"params":{"method":"GET","path":"/me"}}
```

```json
{"jsonrpc":"2.0","id":1,"result":{"displayName":"Example"}}
```

失敗時は `result` が `error` に置き換わります。独自の正のエラーコードを使います。対話ログイン時だけは最終応答の前に `{"device":"..."}` が届く場合があります。デバイスコードを記録・転送しないでください。

| method | params |
| --- | --- |
| graph | CLI と共通の要求。バイナリは PUT の `upload` に16進文字列、GET の `download:true` で `hex` を取得 |
| profiles | `{}` |
| status / logout | `{}` または `{"profile":"work"}` |
| login | `{"profile":"work","options":{"scopes":["User.Read"],"deviceCode":true}}`。clientId、tenant も指定可能。プロセス内だけに保持する場合は options と同じ階層に `"sessionOnly":true` を追加 |
| host.status / host.stop / api.status / api.start / api.stop | `{}` |

管理系 IPC は同じ OS ユーザーの権限で実行されます。外部から PowerShell コード、実行ファイル名、入出力ファイルのパスを指定する操作は提供しません。[Rust 例](../examples/rust/ipc.rs) は設定ディレクトリを引数に取ります。

## ローカル REST

`grelay api start` 後に `http://127.0.0.1:47651` へ接続します。プロキシやリダイレクトは無効にします。`api-token.json` に保存された JSON 文字列を読み、全ルートに `Authorization: Bearer <key>` を付けます。このキーはローカル API 専用で、毎回新しい32バイトの乱数を使います。キーをログ、ブック、ソース管理に保存しないでください。

| HTTP/1.1 | 動作 |
| --- | --- |
| GET /health | `{"ok":true}`。Graph への接続確認は行いません |
| GET /v1/auth/status | 既定または `X-GraphRelay-Profile` ヘッダーで指定したプロファイルの認証状態 |
| GET /v1/profiles | `active` と名前の配列 `profiles` |
| POST /v1/graph/request | CLI と同じ JSON 要求。ファイル転送オプションは非公開 |

- `Host` は `127.0.0.1:ポート番号` と一致させます。Origin、Sec-Fetch-Site、重複ヘッダー、転送エンコーディングなどを拒否します。CORS は許可しません。Web ページからの直接呼び出しは対象外です。
- POST には `Content-Type: application/json` と Content-Length が必要です。要求本文は最大1 MiB、ヘッダーは16 KiB、ヘッダーと本文の受信はそれぞれ4秒までです。チャンク転送・持続接続には対応しません。
- 成功は 200 と JSON、失敗は 400、403、502、504 と CLI と同形式のエラーです。Graph 側の HTTP ステータスは `error.data.status` に入ります。
- REST からログイン、ログアウト、設定変更、Host 管理はできません。Graph の変更系操作には CLI での対話確認がないため、キーの所有者を信頼できる場合だけ有効にします。API 停止時にキーを削除します。異常終了後に古いキーが残った場合は再起動してから使います。

[TypeScript の例](../examples/typescript/rest.ts) は Node.js のネイティブ TypeScript 対応環境を想定しています。

## REST クライアント別の許可

設定ディレクトリに次の clients.json を置き、API を再起動します。

```json
{"reader":{"profile":"work","methods":["GET"],"paths":["/me","/me/messages"]}}
```

名前はプロファイルと同じ文字制限で最大64クライアントです。起動ごとに `client-<名前のASCIIバイトの小文字16進表記>.json` にキーを発行します。reader は `client-726561646572.json` です。許可対象は health と graph/request で、後者は指定プロファイル、v1.0、メソッドとパスの完全一致です。クエリ、パーセント表記、$batch、追加ヘッダー、all は使えません。拒否は 403、混雑は 503 です。キーは API 停止時に破棄します。

従来の api-token.json は全権限を持ちます。制限対象には専用キーだけを渡してください。設定フォルダ全体を読める同一 OS ユーザーや CLI・IPC を実行できる利用者の隔離には別の OS アカウントが必要です。

## VBA の表形式入力

`request --input vba` の先頭行は POST、PATCH、PUT、DELETE のいずれかとパス、残りの行はキーと型付きの値です。2列の区切りはタブ、行末は LF または CRLF です。パス、キー、文字列は UTF-16 コード単位ごとに4桁の16進数を並べます。出力セルの先頭の u は入力には付けません。

値は s に続く文字列、b1・b0 の真偽値、n に続く十進数、z の null です。旧版からの移行用に、空のキーと j に続く本文を単独で渡せます。重複キー、未対応の型、DELETE への本文、壊れた Unicode は CLI で拒否します。VBA では [GraphRelayClient](office.md) がこの変換を担当します。
