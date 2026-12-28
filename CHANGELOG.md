# 変更履歴

## v0.2.0

同じバージョンで再配布しました。更新後の SHA256SUMS と署名付き来歴を使い、本体と clients ZIP を一緒に更新してください。VBA の更新処理は配列、辞書、Excel の2列範囲を受け取れます。テスト用 PowerShell スクリプト7本のうち4本を Rust 側に統合し、CLI と Host の処理を機能別に整理しました。

### 追加機能

- Host は最大8プロファイルを並列処理します。同じプロファイルの要求は受け付けた順に実行します。
- `auth login --mode host --isolated` で認証キャッシュを Worker 内に限定できます。Host 終了後は再ログインが必要です。
- `calendar today --timezone local` と IANA タイムゾーン名に対応しました。既定は UTC です。
- Direct で `upload --session --state NAME` による分割送信、再開、進捗表示と `download --stream` によるストリーミング保存が使えます。
- `delta` と `sync --interval` で変更レコードを取得し、次回の取得位置を保存します。
- Python と Windows VBA にファイル操作と Host 起動・停止を追加し、VBA からも JSON の変更要求を送れるようになりました。

### 互換性とセキュリティ

- 更新前に旧 Host と API を停止してください。旧 binding.json を初回使用時にプロファイル別に移行します。従来の SDK 共有キャッシュは引き続き既定です。
- Graph の読み取り時の再試行を改善し、認証情報の出力を抑制しました。REST はクライアントごとにプロファイル、メソッド、パスを制限できます。既存の管理キーには制限がありません。
- Windows と Linux の x64・ARM64 向けに Lite 版とランタイム同梱版を提供します。SHA256SUMS と GitHub の署名付き来歴で出所を確認できます。
- Rust の統合テスト、PowerShell の転送テスト、依存関係の脆弱性検査、カバレッジ計測、ベンチマークを追加しました。

## v0.1.1

- 認証スコープの表示を修正し、配布物とリポジトリ構成を整理しました。
