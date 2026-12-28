# ビルドと配布

## 開発環境

Rust stable 1.89 以上、Cargo、OS のネイティブリンカーを使います。Windows は MSVC Build Tools と Windows SDK、macOS は Command Line Tools、Linux は C 開発環境が必要です。外部クレートは Cargo.lock に固定します。オフライン作業の前に依存を取得してください。ルートで実行してください。

```sh
cargo fetch --locked
cargo build --locked -p grelay-cli
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask test
```

依存を変更した場合は先に `cargo fetch` を実行し、更新された `Cargo.lock` をマニフェストと一緒にコミットしてください。CI は `--locked` で両者が一致するか確認します。

開発用の単体 CLI と Lite 版は初回ログイン時にユーザー領域にランタイムを用意します。Windows は Windows SDK の rc.exe を使って `crates/grelay-cli/assets/GraphRelay.ico` とバージョン情報を EXE に埋め込みます。SDK が標準外の場所にある場合は環境変数 `RC` に rc.exe のパスを指定します。アイコンを再生成するときだけ `crates/grelay-cli/assets/export-icon.ps1` を使います。

## 生成物

| コマンド | 内容 |
| --- | --- |
| `cargo xtask dist --lite --offline` | Lite 版をネット接続なしで生成。初回ログインでランタイムを取得 |
| `cargo xtask dist` | PowerShell 7 と Graph モジュールを含む同梱版を生成 |
| `cargo xtask fetch` | 同梱版用に `.cache` へ公式アーカイブと Gallery メタデータを取得し、整合性とインポートを確認 |
| `cargo xtask dist --offline` | キャッシュ済みの公式配布物で同梱版を生成 |
| `cargo xtask verify [--lite]` | 対応する本体と clients のチェックサムを検証。展開した実行ファイルで同梱版は doctor、Lite は GET のドライランを実行 |
| `cargo xtask clean` | 作業用 `target/relay-stage` を削除 |

ビルドは各ネイティブ環境のリリース設定です。成果物は `dist/GraphRelay-0.2.0-[lite-]<rid>` と `dist/GraphRelay-0.2.0-clients` です。Windows は ZIP、他の OS は tar.gz で、それぞれ `.sha256` が付きます。再ビルド時に同名のアーカイブを更新します。

本体は実行ファイル、README、LICENSE と利用ガイドを収録します。同梱版には動作に必要なワーカー、モジュール、ランタイム、ハッシュ一覧、第三者の通知も入ります。クライアントは Python と VBA、サンプルは言語別フォルダに分けて clients アーカイブに収録します。開発用の Cargo プロジェクト、ビルドツール、テスト、ローカル設定は配布しません。

## 配布物の検証

本体用とクライアント用の利用案内はルートの [README.md](../README.md) で一元管理します。本体には `<!-- clients -->` より前の内容、クライアントにはさらに `<!-- development -->` までの内容を収録します。編集時はこの2つの区切りを残してください。

Windows では `powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File tests/windows-zip.ps1` で、エクスプローラーから ZIP の内容を参照できることを確認します。

## テスト

- `cargo xtask test` は実アカウントを使わずに Rust の単体試験とモックによる結合試験を実行します。
- PowerShell 7 で `./tests/worker.ps1` と `./tests/install-module.ps1` を実行すると、認証の照合処理とモジュールの検証処理を確認できます。
- Windows で Direct と Host の処理時間を比較する場合は `cargo build --locked -p grelay-cli --release --bins --examples` の後に `./tests/bench.ps1 -Count 25` を実行します。モックを利用するため、Microsoft Graph の通信時間は含みません。
- 実アカウントの確認には、絶対パスの GRELAY_HOME を設定したログアウト済みのテスト専用環境で `./tests/live.ps1 -Exe <実行ファイルの絶対パス>` を実行します。`-DeviceCode` でデバイスコード認証を選べます。Direct と Host で本人の ID を照合し、終了時にログアウトします。

## 取得と検証

同梱版の作成時または Lite 版の初回準備時には GitHub Releases、PowerShell Gallery と各ダウンロード先への HTTPS 接続が必要です。curl、tar、Windows certutil / Linux sha256sum / macOS shasum を使用します。Windows では ZIP を扱える標準 tar.exe を利用します。

1. `crates/grelay-core/powershell/runtime.json` の固定バージョンと実行中の OS・CPU で [PowerShell 7.6.9 の公式アーカイブ](https://github.com/PowerShell/PowerShell/releases/tag/v7.6.9) を選択します。展開前に、リポジトリに記録した SHA-256 と照合します。
2. [Microsoft.Graph.Authentication 2.42.0](https://www.powershellgallery.com/packages/Microsoft.Graph.Authentication/2.42.0) の nupkg とメタデータを取得します。検証済みの PowerShell で PackageHash と SHA-512 を照合し、モジュールを展開してインポートと主要コマンドを確認します。
3. Lite 版では `GRELAY_HOME` または各 OS の設定ディレクトリの `downloads` にキャッシュし、準備が成功したときだけ `backend-<バージョン>-<rid>-...` へ配置します。`runtime install --offline` には同じ OS・CPU の `cargo xtask fetch` が保存したランタイムアーカイブと `graph-2.42.0.xml`、`graph-2.42.0.nupkg` を使用できます。
4. 同梱版では `manifest.json` にファイルごとの SHA-256 を収録します。実行時は常に同梱ディレクトリを優先します。

モジュールのハッシュは初回に同じ配布元から取り寄せます。独立した署名検証ではありません。キャッシュとリリースの発行権限を制限してください。セキュリティ更新では固定値、ワーカー内バージョン検査、ライセンス、SDK の HTTP ハンドラー構成を合わせて見直し、各 OS でスモークテストと実アカウント試験を行います。

## プラットフォームと依存条件

| 目標 | 配布物 | 確認事項 |
| --- | --- | --- |
| win-x64 / win-arm64 | 自己完結型 ZIP | Windows の証明書、組織の実行ポリシー、ブラウザー、WAM の動作 |
| linux-x64 / linux-arm64 | glibc 用 tar.gz | [ディストリビューションごとの依存](https://learn.microsoft.com/powershell/scripting/install/install-powershell-on-linux)、OpenSSL・ICU・CA 証明書、Secret Service。musl 版は含みません |
| osx-x64 / osx-arm64 | tar.gz | 対応 macOS、Keychain、実行権限、Gatekeeper と署名要件 |

PowerShell には .NET が含まれます。Windows では同梱スクリプトを起動するプロセス単位で RemoteSigned を指定します。端末全体の設定は変更しません。組織のポリシーやインターネット由来のファイルの署名要件によって実行できない場合があります。GitHub Actions は各アーカイブと SHA256SUMS に署名付き来歴を発行します。OS 固有の Authenticode 署名・公証は含みません。

## ライセンスと CI

| 対象 | 取り扱い |
| --- | --- |
| GraphRelay | [MIT](../LICENSE)。著作権表示と許諾表示を保持 |
| Rust と依存クレート | [Rust のライセンス](https://www.rust-lang.org/policies/licenses) を参照。本体の両エディションに Cargo 依存一覧と各クレート直下のライセンス・通知をまとめた `THIRD-PARTY-NOTICES.txt` を収録 |
| PowerShell と .NET | [PowerShell の MIT ライセンス](https://github.com/PowerShell/PowerShell/blob/master/LICENSE.txt) と同梱の .NET・第三者通知を保持 |
| Microsoft.Graph.Authentication | [MIT](https://github.com/microsoftgraph/msgraph-sdk-powershell/blob/main/LICENSE.txt)。ライセンス本文を同梱し、パッケージ内の通知も保持 |

外部への再配布前に実際の成果物中の依存 DLL、著作権表示、第三者告知の完全性と自作部分の配布条件を確認してください。

`.github/workflows/ci.yml` は Windows と Ubuntu の x64・ARM64 の4環境で書式、Clippy、Cargo 依存の取得元とライセンス宣言、テスト、パッケージ生成、再展開後の確認を行う設定です。PR と main への push、手動実行、`v*` タグが対象です。タグの場合は全ビルド成功後に GitHub Releases へ登録します。利用可能な [GitHub ホステッドランナー](https://docs.github.com/actions/reference/runners/github-hosted-runners) はリポジトリ種別や契約に依存します。Microsoft アカウントの資格情報は CI に登録しません。

GitHub Releases には各環境の Lite 版と同梱版、共通の clients ZIP、全アーカイブの `SHA256SUMS` を掲載します。各 `.sha256` を集約し、公開前に `sha256sum --check --strict SHA256SUMS` を実行します。macOS のビルド用コードは残していますが、通常の CI とリリースの対象外です。

## 統合検証と署名

`cargo xtask test all` は Rust、PowerShell、モック CLI、Python を順番に実行します。pwsh と python は GRELAY_PWSH と GRELAY_PYTHON で指定できます。Windows 固有の Explorer 検査と実 SDK 検査は配布物の展開後に CI で行います。

- `cargo xtask test bench` は共通モックで Direct と Host の初回、20回の中央値、95パーセンタイルをマイクロ秒で出力します。
- `cargo xtask test audit` は cargo-audit で Cargo.lock を検査します。
- `cargo xtask test coverage` は cargo-llvm-cov と llvm-tools-preview で target/lcov.info を生成します。
- `cargo xtask test live ABSOLUTE_EXE [--device-code]` は専用ユーザーと GRELAY_HOME を用意して実行します。

タグ公開では Actions が GitHub の OIDC を使って配布ファイルに署名付きの来歴を発行します。`gh attestation verify GraphRelay-0.2.0-lite-win-x64.zip --repo tomoya-asdf/graph-relay` で発行元と内容を照合します。ローカル成果物のチェックサムは破損検査用です。
