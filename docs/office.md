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

## 配列やセルから書き込む

次の例は、指定したメールを既読にします。あらかじめ Mail.ReadWrite 権限でログインし、ID を対象メールの ID に置き換えます。変更系の呼び出しは確認を挟まず送信します。

```vb
Dim graph As New GraphRelayClient, rows As Variant
graph.Executable = "C:\Tools\GraphRelay\grelay.exe"
graph.Profile = "work"
If graph.IsAuthenticated() Then
    rows = graph.Patch("/me/messages/ID", Array("isRead", True), Array("id", "isRead"))
    If Not IsEmpty(rows) Then Debug.Print rows(1, 1), rows(1, 2)
End If
```

Post、Patch、PutFields の第2引数には次のいずれかを指定します。JSON の組み立てや解析は不要です。

- キーと値を交互に並べた配列 `Array("subject", "打ち合わせ", "isRead", True)`
- `CreateObject("Scripting.Dictionary")` で作った辞書
- Excel で左列に項目名、右列に値を入れた連続した2列の範囲、またはその Value2

キーは重複できません。値は文字列、数値、Boolean、Null、Empty です。空セルと Null は明示的な null として送られるので、更新しない項目は除外します。日付は API が求める文字列に変換してください。入れ子や配列の値は対象外です。第3引数で取得列を指定できます。省略時は全列をキー順に返します。応答に本文がない場合は Empty です。

```vb
Dim changes As Object
Set changes = CreateObject("Scripting.Dictionary")
changes.Add "displayName", "作業用"
rows = graph.Post("/me/mailFolders", changes, Array("id", "displayName"))

' Excel の A2 に displayName、B2 に変更後の名前を入力する。
rows = graph.Patch("/me/mailFolders/ID", Sheet1.Range("A2:B2"), Array("displayName"))
Call graph.Delete("/me/mailFolders/ID")
```

## Host とファイル操作

```vb
Call graph.HostStart()
If graph.IsAuthenticated() Then Debug.Print "ログイン済み"
Call graph.HostStop()
graph.TimeoutSeconds = 1800
Call graph.Download("/me/drive/items/ID/content", "C:\Data\copy.bin", True)
Call graph.Upload("/me/drive/root:/backup.bin:/createUploadSession", "C:\Data\copy.bin", "backup")
```

起動済みの Host には `graph.Mode = "host"` で接続します。HostStart と HostStop は成功後に Mode を切り替えます。Upload の第3引数に再開用の状態名、Download の第3引数に True を指定すると Direct の大容量転送になります。ファイル操作の引数に % と二重引用符は使えません。対象のファイルに必要なアクセス許可を先に取得してください。

既存の文字列入力の Post・Patch、PutJson、AuthStatus、Delete、Host・ファイル操作は互換性のため従来の文字列を返します。上の例では副作用だけが必要な操作を Call で実行し、終了コードと VBA エラーで成否を判別します。
