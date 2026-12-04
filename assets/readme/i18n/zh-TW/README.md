<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="語言"> <strong>繁體中文</strong></summary>

<p>
<a href="../../../../README.md" lang="zh-CN" hreflang="zh-CN">简体中文</a><br>
<a href="../zh-TW/README.md" lang="zh-TW" hreflang="zh-TW">繁體中文 ✓</a><br>
<a href="../en/README.md" lang="en" hreflang="en">English</a><br>
<a href="../es/README.md" lang="es" hreflang="es">Español</a><br>
<a href="../fr/README.md" lang="fr" hreflang="fr">Français</a><br>
<a href="../de/README.md" lang="de" hreflang="de">Deutsch</a><br>
<a href="../it/README.md" lang="it" hreflang="it">Italiano</a><br>
<a href="../pt/README.md" lang="pt" hreflang="pt">Português</a><br>
<a href="../ru/README.md" lang="ru" hreflang="ru">Русский</a><br>
<a href="../ar/README.md" lang="ar" hreflang="ar">العربية</a><br>
<a href="../hi/README.md" lang="hi" hreflang="hi">हिन्दी</a><br>
<a href="../ja/README.md" lang="ja" hreflang="ja">日本語</a><br>
<a href="../ko/README.md" lang="ko" hreflang="ko">한국어</a><br>
<a href="../id/README.md" lang="id" hreflang="id">Bahasa Indonesia</a><br>
<a href="../vi/README.md" lang="vi" hreflang="vi">Tiếng Việt</a><br>
<a href="../th/README.md" lang="th" hreflang="th">ไทย</a><br>
<a href="../tr/README.md" lang="tr" hreflang="tr">Türkçe</a><br>
</p>
</details>
</div>
<!-- readme-language-menu:end -->

# CitizenSDK · 公民軟體包

**把鏈同步、帳戶、簽名、交易與掃碼交給同一套基礎元件，讓應用程式專注於自己的業務。**

CitizenSDK 是針對公民鏈應用開發者的 Rust 核心、公開 C ABI 與 Flutter / Dart 接取產品。 公民 App 和其他宿主可按需組合基礎能力，重複使用一致的協議、帳戶和執行結果。

[能力與平台](#capabilities) · [接入方式](#integration) · [實例生命週期](#lifecycle) · [構建與交付](#build) · [原始碼導航](#source)

![宿主通過 Dart 或公開 C 介面呼叫 Rust 核心與相應平台宿主](overview.svg)

<a id="capabilities"></a>

## 提供哪些能力

| 能力 | 用途 |
|---|---|
| 鏈讀取與同步 | 輕客戶端、狀態、區塊、事件、餘額與最終確認訊息 |
| 錢包與帳戶 | 錢包創建、恢復、派生帳戶、名稱、預設帳戶及本機儲存範圍 |
| 簽名 | 本機授權簽章、外部冷簽請求與回應核對 |
| 交易 | 準備、提交、驗證、執行結果及交易歷史 |
| QR 圖碼 | 文件編碼與解析、影像產生識別、掃描、請求審查與簽名會話 |
| 能力狀態 | 建置支援、設備可用、宿主啟用、目前就緒及不可用原因 |

業務資格、機構職位與交易執行由目標鏈協議決定；宿主負責業務說明、頁面及使用者確認。掃碼能力本身不會授予機構或投票權限。

| 平台交付 | 面向的宿主 |
|---|---|
| Android | Android 行動應用程式及對應原生橋接 |
| Apple | iOS 與 macOS，使用交付的 Apple 原生元件 |
| Windows | Windows 原生與 Flutter 宿主 |
| LinuxARM | Linux ARM64 原生與 Flutter 宿主 |

目前 Linux 插件限制為 ARM64。國家支持由隨包完整鏈規與實際驗證狀態決定，不能僅憑國家列表就認為所有網路都已可用。

<a id="integration"></a>

## 如何存取

### 1. 取得完整、同版的平台包

從[正式發布頁面](https://github.com/crcfrcn/citizensdk/releases)選擇對應平台的完整 SDK，核對交付清單、摘要和原始碼版本。完整包同時包含公共介面、平台宿主、原生函式庫、協定及鏈規資源；單獨一份 Rust 函式庫不足以取代整個平台包。

原始碼開發使用本倉庫及同級 `citizenchain/` 共享來源。直接使用開發檢出時，還需準備與該介面版本相符的原生建置產物。

### 2. Flutter 引用交付目錄

將完整 SDK 中含有 `pubspec.yaml` 的目錄放在宿主專案的 `vendor/citizensdk/`，在宿主 `pubspec.yaml` 中聲明：

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

然後在宿主工程中執行 `flutter pub get`。原生資源必須來自同一套交付；資源、ABI 和介面不匹配應作為存取錯誤處理。

### 3. 依實際需求開啟實例

下面是目前 Dart 介面下的最小 QR 模組生命週期範例。它需要已經整合完整原生 SDK 的 Flutter 環境，不啟動錢包和鏈同步：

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

模組位集合請參考 [`CitizenSdkModules`](../../../../lib/models/capability.dart)。鏈與錢包場景先使用 `CitizenSdk.prepareNetwork('CN', modules: ...)` 驗證所選網絡，再向 `CitizenSdk.open` 提供匹配的模組和網絡，並按接口準備隔離存儲與設備授權。模組依賴由核心校驗，不能假定任意位元組合都有效。

C/C++ 接入从 [`include/citizensdk.h`](../../../../include/citizensdk.h)、相关类型和 QR 头文件开始，遵循 ABI、缓冲区、回调、请求结果和资源释放合同；不要手工推测 Dart 绑定或 C 函数签名。

<a id="lifecycle"></a>

## 管好實例、狀態與資源

![選擇平台交付、啟用模組、打開實例、處理能力和事件、關閉資源的流程](workflow.svg)

一個實例持有自己的核心句柄、請求和實際平台資源。需要結束時等待 `close()`，並按公開介面結束訂閱、掃描、簽署會話和交易相關工作。

- 國家配置決定網路、錢包和儲存作用域；多個國家實例保持獨立。
- 能力狀態包含 `supported`、`available`、`enabled`、`ready` 與原因；頁應依實際就緒狀態開放作業。
- 已廣播、已收錄、最終確認和執行成功分別處理，失敗和斷線不能偽裝成成功或空資料。
- 熱帳戶使用實際設備的授權和保護能力；外部冷簽由用戶在獨立錢包審閱並確認。

<a id="build"></a>

## 從原始碼建置與驗證

工具和原生依賴版本以[`scripts/config.mjs`](../../../../scripts/config.mjs)為準；現聲明 Node.js`25.2.1`、Rust `1.97.1`、Flutter `3.47.2`，另按平台準備 NDK、CMake、編譯器和系統安全能力。

原始碼的共享依賴位於同級 `citizenchain/`，包括鏈規、二維碼協定和簽章核心。鎖定檔案固定 CC58 與其他依賴；公開頭檔和產生的 Dart 綁定應保持一致。

本機已聲明的原生編譯入口：

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

每次選擇一個平台；本機腳本依賴其聲明的工具目錄，產生完整輸出工程。 Windows、LinuxARM 及正式平台包按[各平台工作流](../../../../.github/workflows/)和[`scripts/automation.mjs`](../../../../scripts/automation.mjs)建置、驗收、組裝與交付。

核心迴歸入口可從 `cargo test --locked` 開始；完整平台存取也須驗證公開 C ABI、原生宿主、Dart 綁定及 Flutter 消費。核心測試通過不等於全部平台或真實設備已驗收。

<a id="source"></a>

## 原始碼導航

| 路徑 | 職責 |
|---|---|
| [`core/src/`](../../../../core/src/) | 唯一 Rust 業務核心、能力、鏈、帳戶、交易和公開 ABI |
| [`core/cpp/`](../../../../core/cpp/) | 影像掃碼與 Dart 橋接配套 |
| [`include/`](../../../../include/) | 公共 C 頭文件與類型合同 |
| [`lib/`](../../../../lib/) | Dart 介面、模型、原生綁定及消費迴歸 |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Android 與 Apple 平台宿主 |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | 桌面宿主與系統資源接線 |
| [`smoldot/`](../../../../smoldot/) | 鎖定的輕客戶端上游及其來源說明 |
| [`scripts/`](../../../../scripts/) | 平台建置、依賴選擇、驗收與正式組裝 |

## 文件與許可證

[SDK 功能說明](../../../../CitizenSDK.md) · [公民鏈](https://github.com/crcfrcn/citizenchain) · [公民 App](https://github.com/crcfrcn/citizenapp) · [離線錢包](https://github.com/crcfrcn/citizenwallet)

獨立自有程式碼採用 [MIT](../../../../LICENSE-MIT)。上游 Apache、GPL 及 Classpath 例外等適用範圍請參閱 [LICENSE](../../../../LICENSE)及 [GPL 文本](../../../../LICENSE-GPL-3.0)。

---

本譯文為機器翻譯稿；指令、路徑和介面名稱保持原樣，技術意義以簡體中文原文為準。 [简体中文](../../../../README.md)
