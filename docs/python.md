# Python クライアント

Python 3.10 以上の標準ライブラリだけを使います。[graphrelay.py](../clients/python/graphrelay.py) をプログラムと同じフォルダにコピーするか、`clients/python` をモジュール検索パスに追加します。

最初に同じ OS ユーザーで `grelay auth login --device-code --profile work --scopes User.Read,Mail.Read` を実行します。

```python
from graphrelay import GraphRelayClient, GraphRelayError

graph = GraphRelayClient(r"C:\Tools\GraphRelay\grelay.exe", profile="work", timeout=60)
try:
    if graph.auth_status()["authenticated"]:
        print(graph.get("/me", query={"$select": "displayName"})["displayName"])
        messages = graph.get("/me/messages", query={"$select": "id,subject", "$top": 10})
        print(len(messages["value"]))
except GraphRelayError as exc:
    print(exc.code, str(exc))
```

- `mode="direct"` が既定です。`mode="host"` は `grelay host start` 後に CLI 経由で接続します。実行ファイルの絶対パスを推奨します。
- `mode="rest"` は `grelay api start` 後に API キーを自動で読み取ります。実行ファイルを指定する必要はありません。ポートを変更した場合は `port=...`、設定フォルダを変更した場合は `home=...` を指定します。
- `auth_status()`、`profiles()`、`get(path)`、`post(path, body)`、`patch(path, body)`、`put(path, body)`、`delete(path)`、`request(method, path, body)` が使用できます。ボディは辞書等の JSON 化可能なオブジェクトを渡します。任意指定は `headers`、`query`、`version="beta"`、`all_pages=True` です。
- 変更系メソッドは対話確認を行いません。処理前に対象と権限を確認してください。失敗時は `GraphRelayError.code` と `GraphRelayError.data` を確認してください。タイムアウト時に書き込みを自動再送しません。
- ログインとログアウトは CLI で行います。認証コードや Graph トークンを Python に渡す必要はありません。

[実行例](../examples/python/client.py) では既定プロファイルを使います。必要に応じて `grelay profile use work` を実行してから `python examples/python/client.py C:\Tools\GraphRelay\grelay.exe direct` を試してください。

## ファイルと同期

```python
graph = GraphRelayClient(r"C:\Tools\GraphRelay\grelay.exe", profile="work", timeout=1800)
graph.upload("/me/drive/root:/report.bin:/createUploadSession", "report.bin", session="report")
graph.download("/me/drive/root:/report.bin:/content", "copy.bin", stream=True)
for page in graph.delta("/me/drive/root/delta", "drive"):
    print(len(page["value"]))
```

`host_start()` と `host_stop()` は起動・停止後に mode を更新します。通常の upload、download と delta は Direct と Host、大容量転送は Direct で使います。delta はページ単位で進みます。専用 REST キーは `GraphRelayClient(mode="rest", client="reader")` のように指定します。
