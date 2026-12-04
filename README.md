<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="assets/readme/language.svg" width="18" height="18" alt="语言"> <strong>简体中文</strong></summary>

<p>
<a href="README.md" lang="zh-CN" hreflang="zh-CN">简体中文 ✓</a><br>
<a href="assets/readme/i18n/zh-TW/README.md" lang="zh-TW" hreflang="zh-TW">繁體中文</a><br>
<a href="assets/readme/i18n/en/README.md" lang="en" hreflang="en">English</a><br>
<a href="assets/readme/i18n/es/README.md" lang="es" hreflang="es">Español</a><br>
<a href="assets/readme/i18n/fr/README.md" lang="fr" hreflang="fr">Français</a><br>
<a href="assets/readme/i18n/de/README.md" lang="de" hreflang="de">Deutsch</a><br>
<a href="assets/readme/i18n/it/README.md" lang="it" hreflang="it">Italiano</a><br>
<a href="assets/readme/i18n/pt/README.md" lang="pt" hreflang="pt">Português</a><br>
<a href="assets/readme/i18n/ru/README.md" lang="ru" hreflang="ru">Русский</a><br>
<a href="assets/readme/i18n/ar/README.md" lang="ar" hreflang="ar">العربية</a><br>
<a href="assets/readme/i18n/hi/README.md" lang="hi" hreflang="hi">हिन्दी</a><br>
<a href="assets/readme/i18n/ja/README.md" lang="ja" hreflang="ja">日本語</a><br>
<a href="assets/readme/i18n/ko/README.md" lang="ko" hreflang="ko">한국어</a><br>
<a href="assets/readme/i18n/id/README.md" lang="id" hreflang="id">Bahasa Indonesia</a><br>
<a href="assets/readme/i18n/vi/README.md" lang="vi" hreflang="vi">Tiếng Việt</a><br>
<a href="assets/readme/i18n/th/README.md" lang="th" hreflang="th">ไทย</a><br>
<a href="assets/readme/i18n/tr/README.md" lang="tr" hreflang="tr">Türkçe</a><br>
</p>
</details>
</div>
<!-- readme-language-menu:end -->

# CitizenSDK · 公民软件包

**把链同步、账户、签名、交易与扫码交给同一套基础组件，让应用专注自己的业务。**

CitizenSDK 是面向公民链应用开发者的 Rust 核心、公开 C ABI 与 Flutter / Dart 接入产品。公民 App 和其他宿主可按需组合基础能力，复用一致的协议、账户和执行结果。

[能力与平台](#capabilities) · [接入方式](#integration) · [实例生命周期](#lifecycle) · [构建与交付](#build) · [源码导航](#source)

![宿主通过 Dart 或公开 C 接口调用 Rust 核心与相应平台宿主](assets/readme/overview.svg)

<a id="capabilities"></a>

## 提供哪些能力

| 能力 | 用途 |
|---|---|
| 链读取与同步 | 轻客户端、状态、区块、事件、余额与最终确认信息 |
| 钱包与账户 | 钱包创建、恢复、派生账户、名称、默认账户及本机存储范围 |
| 签名 | 本机授权签名、外部冷签请求与响应核对 |
| 交易 | 准备、提交、验证、执行结果及交易历史 |
| 二维码 | 文档编码与解析、图像生成识别、扫描、请求审阅与签名会话 |
| 能力状态 | 构建支持、设备可用、宿主启用、当前就绪及不可用原因 |

业务资格、机构岗位与交易执行由目标链协议决定；宿主负责业务说明、页面和用户确认。扫码能力本身不会授予机构或投票权限。

| 平台交付 | 面向的宿主 |
|---|---|
| Android | Android 移动应用及对应原生桥接 |
| Apple | iOS 与 macOS，使用交付的 Apple 原生组件 |
| Windows | Windows 原生与 Flutter 宿主 |
| LinuxARM | Linux ARM64 原生与 Flutter 宿主 |

当前 Linux 插件限制为 ARM64。国家支持由随包完整链规与实际验证状态决定，不能仅凭国家列表就认为所有网络已可用。

<a id="integration"></a>

## 如何接入

### 1. 取得完整、同版的平台包

从[正式发布页面](https://github.com/crcfrcn/citizensdk/releases)选择对应平台的完整 SDK，核对交付清单、摘要和源码版本。完整包同时包含公共接口、平台宿主、原生库、协议及链规资源；单独一份 Rust 库不足以替代整个平台包。

源码开发使用本仓库及同级 `citizenchain/` 共享源。直接使用开发检出时，还需准备与该接口版本匹配的原生构建产物。

### 2. Flutter 引用交付目录

将完整 SDK 中含有 `pubspec.yaml` 的目录放在宿主项目的 `vendor/citizensdk/`，在宿主 `pubspec.yaml` 中声明：

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

然后在宿主工程中执行 `flutter pub get`。原生资源必须来自同一套交付；资源、ABI 和接口不匹配应作为接入错误处理。

### 3. 按实际需求打开实例

下面是当前 Dart 接口下的最小 QR 模块生命周期示例。它需要已经集成完整原生 SDK 的 Flutter 环境，不启动钱包和链同步：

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

模块位集合见 [`CitizenSdkModules`](lib/models/capability.dart)。链与钱包场景先使用 `CitizenSdk.prepareNetwork('CN', modules: ...)` 验证所选网络，再向 `CitizenSdk.open` 提供匹配的模块和网络，并按接口准备隔离存储与设备授权。模块依赖由核心校验，不能假定任意位组合都有效。

C/C++ 接入从 [`include/citizensdk.h`](include/citizensdk.h)、相关类型和 QR 头文件开始，遵循 ABI、缓冲区、回调、请求结果和资源释放合同；不要手工推测 Dart 绑定或 C 函数签名。

<a id="lifecycle"></a>

## 管好实例、状态与资源

![选择平台交付、启用模块、打开实例、处理能力和事件、关闭资源的流程](assets/readme/workflow.svg)

一个实例持有自己的核心句柄、请求和实际平台资源。需要结束时等待 `close()`，并按公开接口结束订阅、扫描、签名会话和交易相关工作。

- 国家配置决定网络、钱包和存储作用域；多个国家实例保持独立。
- 能力状态包含 `supported`、`available`、`enabled`、`ready` 与原因；页面应按实际就绪状态开放操作。
- 已广播、已收录、最终确认和执行成功分别处理，失败和断线不能伪装成成功或空数据。
- 热账户使用实际设备的授权和保护能力；外部冷签由用户在独立钱包审阅并确认。

<a id="build"></a>

## 从源码构建与验证

工具和原生依赖版本以 [`scripts/config.mjs`](scripts/config.mjs) 为准；现声明 Node.js `25.2.1`、Rust `1.97.1`、Flutter `3.47.2`，另按平台准备 NDK、CMake、编译器和系统安全能力。

源码的共享依赖位于同级 `citizenchain/`，包括链规、二维码协议和签名核心。锁文件固定 CC58 与其他依赖；公开头文件和生成的 Dart 绑定应保持一致。

本机已声明的原生编译入口：

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

每次选择一个平台；本机脚本依赖其声明的工具目录，生成完整输出工程。Windows、LinuxARM 及正式平台包按[各平台工作流](.github/workflows/)和 [`scripts/automation.mjs`](scripts/automation.mjs) 构建、验收、装配与交付。

核心回归入口可从 `cargo test --locked` 开始；完整平台接入还须验证公开 C ABI、原生宿主、Dart 绑定及 Flutter 消费。核心测试通过不等于全部平台或真实设备已验收。

<a id="source"></a>

## 源码导航

| 路径 | 职责 |
|---|---|
| [`core/src/`](core/src/) | 唯一 Rust 业务核心、能力、链、账户、交易和公开 ABI |
| [`core/cpp/`](core/cpp/) | 图像扫码与 Dart 桥接配套 |
| [`include/`](include/) | 公共 C 头文件与类型合同 |
| [`lib/`](lib/) | Dart 接口、模型、原生绑定及消费回归 |
| [`android/`](android/)、[`darwin/`](darwin/) | Android 与 Apple 平台宿主 |
| [`windows/`](windows/)、[`linux/`](linux/) | 桌面宿主与系统资源接线 |
| [`smoldot/`](smoldot/) | 锁定的轻客户端上游及其来源说明 |
| [`scripts/`](scripts/) | 平台构建、依赖选择、验收与正式装配 |

## 文档与许可证

[SDK 功能说明](CitizenSDK.md) · [公民链](https://github.com/crcfrcn/citizenchain) · [公民 App](https://github.com/crcfrcn/citizenapp) · [离线钱包](https://github.com/crcfrcn/citizenwallet)

独立自有代码采用 [MIT](LICENSE-MIT)。上游 Apache、GPL 及 Classpath 例外等适用范围见 [LICENSE](LICENSE)和 [GPL 文本](LICENSE-GPL-3.0)。
