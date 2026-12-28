# Excel VBA と Access VBA

Windows 版 Office の VBA エディターに [GraphRelayClient.cls](../clients/vba/GraphRelayClient.cls) をインポートします。Excel には [GraphRelayExcel.bas](../clients/vba/GraphRelayExcel.bas) も追加します。どちらも Office 標準の参照設定で利用できます。

## メールを表として取得する

PowerShell で次のコマンドを実行し、メールの読み取りを許可してください。

```powershell
.\grelay.exe auth login --browser --profile work --scopes User.Read,Mail.Read
```

[Excel の例](../examples/vba/ExcelExample.bas) または [Access の例](../examples/vba/AccessExample.bas) をインポートし、実行ファイルのパスを環境に合わせてから `ShowMail` を実行します。Excel は先頭シートの A2 から 2 列に書き込みます。既存のセルを上書きするので空いている範囲を使ってください。Access はイミディエイトウィンドウに表示します。

```vb
Dim graph As New GraphRelayClient, rows As Variant
graph.Executable = "C:\Tools\GraphRelay\grelay.exe"
graph.Profile = "work"
rows = graph.GetRows("/me/messages?$select=id,subject&$top=10", Array("id", "subject"))
If Not IsEmpty(rows) Then Debug.Print rows(1, 2)
```

- `GetRows` は Direct と Host で利用できます。パスは標準入力に渡します。日本語を含む要求パスは UTF-8 で URL エンコードしてください。応答の日本語、絵文字、改行、タブはそのまま取得できます。
- 戻り値は 1 始まりの二次元配列です。第 1 添字は行、第 2 添字は指定したフィールドの順番です。単一オブジェクトは 1 行、コレクションは先頭ページの各要素が 1 行です。0 件なら `Empty` です。
- 値は文字列で返します。欠落、null、配列、入れ子のオブジェクトは空欄です。Excel の `WriteGraphRows anchor, rows` はセルを文字列形式にし、数式の実行や長い ID の丸めを防ぎます。
- 信頼できるローカル絶対パスを設定し、組織のマクロと子プロセスのポリシーに従ってください。WScript.Shell と Scripting.Dictionary は遅延バインディングです。呼び出しは同期実行です。

## タイムアウトとエラー

`TimeoutSeconds` でタイムアウトを 1〜3600 秒の範囲で指定します。既定値は 60 秒です。取得に失敗すると VBA エラーが発生します。`Err.Description` と `LastStatus`（[CLI 終了コード](cli.md)）を確認してください。

## 書き込みとファイル

```vb
Dim graph As New GraphRelayClient, result As String
graph.Executable = "C:\Tools\GraphRelay\grelay.exe"
graph.Profile = "work"
result = graph.HostStart()
result = graph.AuthStatus()
result = graph.Patch("/me/messages/ID", "{""isRead"":true}")
result = graph.HostStop()
graph.TimeoutSeconds = 1800
result = graph.Download("/me/drive/items/ID/content", "C:\Data\copy.bin", True)
```

起動済みの場合は `graph.Mode = "host"` を指定します。Post、PutJson、Patch は相対パスと JSON 文字列、Delete はパスだけを渡します。変更系は確認なしで実行します。戻り値は ASCII エスケープ済み JSON です。Upload は第3引数に再開用の状態名、Download は True を指定すると Direct の大容量転送になります。ファイル操作の引数には % と二重引用符は使えません。
