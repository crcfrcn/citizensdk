<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="Language"> <strong>English</strong></summary>

<p>
<a href="../../../../README.md" lang="zh-CN" hreflang="zh-CN">简体中文</a><br>
<a href="../zh-TW/README.md" lang="zh-TW" hreflang="zh-TW">繁體中文</a><br>
<a href="../en/README.md" lang="en" hreflang="en">English ✓</a><br>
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

# CitizenSDK

**hands over chain synchronization, accounts, signatures, transactions and QR code scanning to the same set of basic components, allowing applications to focus on their own business.**

CitizenSDK is a Rust core, public C ABI and Flutter / Dart access product for CitizenChain application developers. CitizenApp and other hosts can combine basic capabilities on demand and reuse consistent protocols, accounts and execution results.

[Capabilities and platforms](#capabilities) · [Integration](#integration) · [Instance lifecycle](#lifecycle) · [Build and delivery](#build) · [Source code navigation](#source)

The ![Applications call the Rust core and platform hosts through Dart or the public C API](overview.svg) through Dart or the public C interface.

<a id="capabilities"></a>

## What capabilities are provided?

| Ability | Purpose |
|---|---|
| Chain reading and synchronization | Light clients, status, blocks, events, balances and final confirmation information |
| Wallet and Account | Wallet creation, recovery, derived account, name, default account and local storage range |
| signature | Local authorization signature, external cold signature request and response verification |
| transaction | Preparation, submission, verification, execution results and transaction history |
| QR code | Document encoding and parsing, image generation and recognition, scanning, request review and signing sessions |
| ability status | Build support, device availability, host enablement, current readiness and unavailability reasons |

Business qualifications, institutional positions and transaction execution are determined by the target chain protocol; the host is responsible for business description, page and user confirmation. The ability to scan the code itself does not confer institutional or voting privileges.

| Platform delivery | Targeted host |
|---|---|
| Android | Android mobile applications and corresponding native bridges |
| Apple | iOS and macOS, using native Apple components as delivered |
| Windows | Windows native and Flutter hosting |
| LinuxARM | Linux ARM64 native and Flutter host |

Currently the Linux plugin is limited to ARM64. Country support is determined by the complete chain specification included with the package and the actual verification status. It cannot be considered that all networks are available based on the country list alone.

<a id="integration"></a>

## How to access

### 1. Obtain the complete and same version of the platform package

Select the complete SDK of the corresponding platform from the [Official releases](https://github.com/crcfrcn/citizensdk/releases), and check the delivery list, summary and source code version. The complete package also includes public interfaces, platform hosts, native libraries, protocols, and chain regulation resources; a single Rust library is not enough to replace the entire platform package.

Source code development uses this repository and the same level `citizenchain/` shared source. When using development checkout directly, you also need to prepare native build products that match the interface version.

### 2. Flutter references the delivery directory

Place the directory containing `pubspec.yaml` in the complete SDK in `vendor/citizensdk/` of the host project, and declare in the host `pubspec.yaml`:

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

Then execute `flutter pub get` in the host project. Native resources must come from the same set of deliveries; resource, ABI, and interface mismatches should be handled as incoming errors.

### 3. Open the instance according to actual needs

Below is a minimal QR module lifecycle example under the current Dart interface. It requires a Flutter environment that has integrated the complete native SDK, and does not start wallet and chain synchronization:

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

See [`CitizenSdkModules`](../../../../lib/models/capability.dart) for the module bit set. In the chain and wallet scenario, `CitizenSdk.prepareNetwork('CN', modules: ...)` is first used to verify the selected network, and then `CitizenSdk.open` is provided with the matching module and network, and isolated storage and device authorization are prepared according to the interface. Module dependencies are verified by the core, and any combination of bits cannot be assumed to be valid.

C/C++ access starts with [`include/citizensdk.h`](../../../../include/citizensdk.h), related types, and QR headers, and follows the ABI, buffers, callbacks, request results, and resource release contracts; don't manually guess Dart bindings or C function signatures.

<a id="lifecycle"></a>

## Manage instances, status and resources

![Select a platform package, enable modules, open an instance, handle capabilities and events, and close resources](workflow.svg)

An instance holds its own core handles, requests, and actual platform resources. When needed, wait for `close()` and end the subscription, scanning, signing session and transaction related work according to the public interface.

- Country configuration determines network, wallet, and storage scopes; multiple country instances remain independent.
- The capability status includes `supported`, `available`, `enabled`, `ready` and reasons; the page should be opened for operation according to the actual ready status.
- Broadcast, included, final confirmation and execution success are handled separately. Failure and disconnection cannot be disguised as success or empty data.
- Hot accounts use the authorization and protection capabilities of the actual device; external cold signatures are reviewed and confirmed by the user in an independent wallet.

<a id="build"></a>

## Build and verify from source

Tools and native dependency versions are subject to [`scripts/config.mjs`](../../../../scripts/config.mjs); Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2` are now declared, and NDK, CMake, compiler and system security capabilities are prepared according to the platform.

The shared dependencies of the source code are located at the same level `citizenchain/`, including chain specifications, QR code protocols and signature cores. Lock file fixed CC58 with other dependencies; public headers and generated Dart bindings should be consistent.

The native compilation entry declared by this machine:

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

Select one platform at a time; the native script relies on its declared tools directory to generate the complete output project. Windows, LinuxARM and official platform packages are built, accepted, assembled and delivered according to [Platform workflows](../../../../.github/workflows/) and [`scripts/automation.mjs`](../../../../scripts/automation.mjs).

The core return entry can start from `cargo test --locked`; full platform access must also verify the public C ABI, native host, Dart binding and Flutter consumption. Passing the core test does not mean that all platforms or real devices have been accepted.

<a id="source"></a>

## Source code navigation

| path | Responsibilities |
|---|---|
| [`core/src/`](../../../../core/src/) | The only Rust business core, capabilities, chains, accounts, transactions and public ABI |
| [`core/cpp/`](../../../../core/cpp/) | Image scanning and Dart bridging package |
| [`include/`](../../../../include/) | Public C header files and type contracts |
| [`lib/`](../../../../lib/) | Dart interface, model, native binding and consumption regression |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Android and Apple platform hosts |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | Desktop host and system resource wiring |
| [`smoldot/`](../../../../smoldot/) | Locked light client upstream and description of its origin |
| [`scripts/`](../../../../scripts/) | Platform construction, dependency selection, acceptance and formal assembly |

## Documentation and License

[SDK feature guide](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [Offline wallet](https://github.com/crcfrcn/citizenwallet)

The independent own code adopts [MIT](../../../../LICENSE-MIT). The applicable scope of upstream Apache, GPL, and Classpath exceptions are found in [LICENSE](../../../../LICENSE) and [GPL license text](../../../../LICENSE-GPL-3.0).

---

Machine-translated draft. Commands, paths and API identifiers are preserved. Refer to the Simplified Chinese source for technical meaning. [简体中文](../../../../README.md)
