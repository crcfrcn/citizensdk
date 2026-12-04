<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="言語"> <strong>日本語</strong></summary>

<p>
<a href="../../../../README.md" lang="zh-CN" hreflang="zh-CN">简体中文</a><br>
<a href="../zh-TW/README.md" lang="zh-TW" hreflang="zh-TW">繁體中文</a><br>
<a href="../en/README.md" lang="en" hreflang="en">English</a><br>
<a href="../es/README.md" lang="es" hreflang="es">Español</a><br>
<a href="../fr/README.md" lang="fr" hreflang="fr">Français</a><br>
<a href="../de/README.md" lang="de" hreflang="de">Deutsch</a><br>
<a href="../it/README.md" lang="it" hreflang="it">Italiano</a><br>
<a href="../pt/README.md" lang="pt" hreflang="pt">Português</a><br>
<a href="../ru/README.md" lang="ru" hreflang="ru">Русский</a><br>
<a href="../ar/README.md" lang="ar" hreflang="ar">العربية</a><br>
<a href="../hi/README.md" lang="hi" hreflang="hi">हिन्दी</a><br>
<a href="../ja/README.md" lang="ja" hreflang="ja">日本語 ✓</a><br>
<a href="../ko/README.md" lang="ko" hreflang="ko">한국어</a><br>
<a href="../id/README.md" lang="id" hreflang="id">Bahasa Indonesia</a><br>
<a href="../vi/README.md" lang="vi" hreflang="vi">Tiếng Việt</a><br>
<a href="../th/README.md" lang="th" hreflang="th">ไทย</a><br>
<a href="../tr/README.md" lang="tr" hreflang="tr">Türkçe</a><br>
</p>
</details>
</div>
<!-- readme-language-menu:end -->

# CitizenSDK・シチズンソフトウェアパッケージ

**は、チェーン同期、アカウント、署名、トランザクション、QR コード スキャンを同じ基本コンポーネント セットに引き渡し、アプリケーションが独自のビジネスに集中できるようにします。**

CitizenSDK は、CitizenChain アプリケーション開発者向けの Rust コア、パブリック C ABI および Flutter / Dart アクセス製品です。 CitizenApp およびその他のホストは、基本的な機能をオンデマンドで組み合わせ、一貫したプロトコル、アカウント、実行結果を再利用できます。

[機能とプラットフォーム](#capabilities) · [アクセス方法](#integration) · [インスタンスライフサイクル](#lifecycle) · [ビルドして納品する](#build) · [ソースコードナビゲーション](#source)

![ホストは Dart またはパブリック C インターフェースを通じて Rust カーネルと対応するプラットフォームホストを呼び出します](overview.svg) を呼び出します。

<a id="capabilities"></a>

## 提供される機能

| 能力 | 用途 |
|---|---|
| チェーン読み取りと同期 | ライトクライアント、ステータス、ブロック、イベント、残高、最終確認情報 |
| ウォレットとアカウント | ウォレットの作成、回復、派生アカウント、名前、デフォルトアカウント、およびネイティブストレージスコープ |
| 署名 | ローカル承認署名、外部コールド署名リクエスト、および応答検証 |
| 貿易 | 準備、提出、検証、実行結果および取引履歴 |
| QRコード | 文書のエンコードと解析、画像生成と認識、スキャン、リクエストレビュー、署名セッション |
| 能力ステータス | ビルドサポート、デバイスの可用性、ホスト有効状態、現在の準備状況、および利用不可の理由 |

ビジネス上の資格、組織上の地位、および取引の実行は、ターゲットチェーン契約によって決定されます。ホストはビジネスの説明、ページ、およびユーザーの確認に責任を負います。コードをスキャンする機能自体は、組織や投票の特権を与えるものではありません。

| プラットフォーム提供 | そのエリアに向かっているホスト |
|---|---|
| Android | Android モバイル アプリケーションと対応するネイティブ ブリッジ |
| Apple | iOS および macOS、提供されたままのネイティブ Apple コンポーネントを使用 |
| Windows | Windows ネイティブと Flutter ホスティング |
| LinuxARM | Linux ARM64 ネイティブおよび Flutter ホスト |

現在、LinuxプラグインはARM64に限定されています。 国別サポートは、完全なパッケージ仕様書と実際の検証状況によって決まります。国別リストだけではすべてのネットワークが利用可能とは限りません。

<a id="integration"></a>

## アクセス方法

### 1. 完全かつ同じバージョンのプラットフォーム パッケージを入手します。

[公式リリースページ](https://github.com/crcfrcn/citizensdk/releases) から対応プラットフォームの完全な SDK を選択し、配信リスト、概要、ソースコードのバージョンを確認してください。完全なパッケージには、パブリック インターフェイス、プラットフォーム ホスト、ネイティブ ライブラリ、プロトコル、チェーン規制リソースも含まれています。単一の Rust ライブラリでは、プラットフォーム パッケージ全体を置き換えるのに十分ではありません。

ソースコード開発では、このリポジトリとピアレベル`citizenchain/`共有ソースを使用します。 開発チェックアウトを直接使用する場合は、インターフェースバージョンに合ったネイティブビルドを準備する必要があります。

### 2. Flutterは配信ディレクトリを参照します

フルSDKに含まれる`pubspec.yaml`ディレクトリをホストプロジェクトの`vendor/citizensdk/`に配置し、ホスト`pubspec.yaml`で次のように宣言します:

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

その後、ホストプロジェクトで`flutter pub get`を実行します。 ネイティブ資源は同じ供給セットから来なければなりません。 リソース、ABI、インターフェース間のミスマッチはアクセスエラーとして扱うべきです。

### 3. 実際のニーズに応じてインスタンスを開きます

以下は、現在の Dart インターフェイスでの最小限の QR モジュール ライフサイクルの例です。完全なネイティブ SDK を統合した Flutter 環境が必要ですが、ウォレットとチェーンの同期は開始されません。

```dart
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:citizen_sdk/citizen_sdk.dart';

Future<void> inspectQrSdk() async {
  WidgetsFlutterBinding.ensureInitialized();
  final sdk = await CitizenSdk.open(modules: CitizenSdkModules.qr);
  try {
    final snapshot = await sdk.getCapabilities();
    debugPrint('SDK capability revision: ${snapshot.revision}');
  } finally {
    await sdk.close();
  }
}
```

モジュールビットの収集は[`CitizenSdkModules`](../../../../lib/models/capability.dart)で示されています。 チェーンおよびウォレットのシナリオでは、まず`CitizenSdk.prepareNetwork('CN', modules: ...)`を用いて選択したネットワークを検証し、その後`CitizenSdk.open`に対応するモジュールやネットワークを提供し、インターフェースに応じてストレージとデバイス認証を分離する準備をします。 モジュール依存関係はカーネルによって検証され、任意のビット組み合わせに対して有効であるとはみなされません。

C/C++ からのアクセス[`include/citizensdk.h`](../../../../include/citizensdk.h)、関連タイプ、および QR ヘッダーは、ABI、バッファー、コールバック、リクエスト結果、およびリソース リリース コントラクトに従います。 Dart バインディングや C 関数シグネチャを手動で推測しないでください。

<a id="lifecycle"></a>

## インスタンス、ステータス、リソースを適切に管理する

![プラットフォーム配信のためのプロセスを選択し、モジュールの有効化、インスタンスの開放、機能やイベントの処理、リソースのシャットダウンを行う](workflow.svg)

インスタンスは、独自のコア ハンドル、リクエスト、および実際のプラットフォーム リソースを保持します。必要に応じて、`close()` を待って、パブリック インターフェイスに従ってサブスクリプション、スキャン、署名セッション、およびトランザクション関連の作業を終了します。

- 国構成によってネットワーク、ウォレット、ストレージの範囲が決まります。 複数の国別インスタンスは独立しています。
- 能力状態には`supported`、`available`、`enabled`、`ready`、そして原因が含まれます。 ページは、実際に準備が整っているかのように、操作可能な状態に開いているはずです。
- ブロードキャスト、インデックス、最終確認、実行成功は別々に処理されます。失敗や切断は成功データや空のデータとしてごまかすことはできません。
- 実際の機器のホットアカウント使用のための認可および保護機能; 外部のコールド署名は、独立したウォレットのユーザーによって確認・確認されます。

<a id="build"></a>

## ソースからビルドして検証する

ツールやネイティブ依存関係は[`scripts/config.mjs`](../../../../scripts/config.mjs)に基づいています。 ここに、Node.js `25.2.1`、Rust `1.97.1`、Flutter `3.47.2`を宣言し、NDK、CMake、コンパイラ、およびシステムセキュリティ機能をプラットフォームごとに準備します。

ソースコード共有依存関係は、チェーン仕様、QRコードプロトコル、署名コアなどのピアレベル`citizenchain/`に位置付けられています。 CC58およびその他の依存関係を保護するためにファイルをロックする。 公開されたヘッダーファイルと生成されたDartバインディングは一貫している必要があります。

このマシンによって宣言されたネイティブコンパイルエントリ:

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

一度に1つのプラットフォームを選択します。 ローカルスクリプトは宣言されたツールディレクトリに依存して完全な出力プロジェクトを生成します。 Windows、LinuxARM、および公式プラットフォームパッケージは、構築、受付、アセンブリ、納品のためにプラットフォームワークフロー [各プラットフォームのワークフロー](../../../../.github/workflows/)・[`scripts/automation.mjs`](../../../../scripts/automation.mjs)構築されます。

コア回帰エントリーは`cargo test --locked`から開始できます。 完全なプラットフォームアクセスには、パブリックC ABI、ネイティブホスト、Dartバインディング、Flutter消費の検証も必要です。 コアテストに合格したからといって、すべてのプラットフォームや実際のデバイスが受け入れられているわけではありません。

<a id="source"></a>

## ソースコードナビゲーション

| 経路 | 責任 |
|---|---|
| [`core/src/`](../../../../core/src/) | 独自のRustビジネスコア、機能、チェーン、アカウント、取引、公開ABIsは |
| [`core/cpp/`](../../../../core/cpp/) | 画像スキャンはDartブリッジングと組み合わせられます |
| [`include/`](../../../../include/) | パブリック C ヘッダー ファイルと型コントラクト |
| [`lib/`](../../../../lib/) | Dart インターフェイス、モデル、ネイティブ バインディング、および消費回帰 |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Android および Apple プラットフォームのホスト |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | デスクトップホストがシステムリソースに接続 |
| [`smoldot/`](../../../../smoldot/) | 上流のロックされたライトクライアントとその発生源の説明 |
| [`scripts/`](../../../../scripts/) | プラットフォーム構築、依存関係の選択、受入、および正式なアセンブリ |

## ドキュメントおよびライセンス

[SDK機能の説明](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [オフラインウォレット](https://github.com/crcfrcn/citizenwallet)

独立したコードは[MIT](../../../../LICENSE-MIT)を使用します。 アップストリームの Apache、GPL、Classpath 例外などの該当するスコープは、[LICENSE](../../../../LICENSE) および [GPLテキスト](../../../../LICENSE-GPL-3.0)に詳細記載されています。

---

この翻訳は機械翻訳です。 コマンド、パス、インターフェース名は変更されず、技術的な意味は中国語簡体字の原文に基づいています。 [简体中文](../../../../README.md)
