<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="언어"> <strong>한국어</strong></summary>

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
<a href="../ja/README.md" lang="ja" hreflang="ja">日本語</a><br>
<a href="../ko/README.md" lang="ko" hreflang="ko">한국어 ✓</a><br>
<a href="../id/README.md" lang="id" hreflang="id">Bahasa Indonesia</a><br>
<a href="../vi/README.md" lang="vi" hreflang="vi">Tiếng Việt</a><br>
<a href="../th/README.md" lang="th" hreflang="th">ไทย</a><br>
<a href="../tr/README.md" lang="tr" hreflang="tr">Türkçe</a><br>
</p>
</details>
</div>
<!-- readme-language-menu:end -->

# CitizenSDK · 시민 소프트웨어 패키지

**는 체인 동기화, 계정, 서명, 거래 및 QR 코드 스캔을 동일한 기본 구성 요소 세트에 넘겨 애플리케이션이 자체 비즈니스에 집중할 수 있도록 합니다.**

CitizenSDK는 CitizenChain 애플리케이션 개발자를 위한 Rust 코어, 공개 C ABI 및 Flutter/Dart 액세스 제품입니다. CitizenApp 및 기타 호스트는 필요에 따라 기본 기능을 결합하고 일관된 프로토콜, 계정 및 실행 결과를 재사용할 수 있습니다.

[역량 및 플랫폼](#capabilities) · [접근 방식](#integration) · [인스턴스 라이프사이클](#lifecycle) · [구축하고 납품하세요](#build) · [소스 코드 탐색](#source)

![호스트는 Dart 또는 공개 C 인터페이스를 통해 Rust 커널과 해당 플랫폼 호스트를 호출합니다](overview.svg)를 호출합니다.

<a id="capabilities"></a>

## 어떤 기능이 제공되나요?

| 능력 | 목적 |
|---|---|
| 체인 읽기 및 동기화 | 라이트 클라이언트, 상태, 블록, 이벤트, 잔액 및 최종 확인 정보 |
| 지갑과 계정 | 지갑 생성, 복구, 파생 계정, 이름, 기본 계정 및 로컬 저장 범위 |
| 서명 | 로컬 인증 서명, 외부 콜드 서명 요청 및 응답 확인 |
| 거래 | 준비, 제출, 검증, 실행결과 및 거래내역 |
| QR 코드 | 문서 인코딩 및 구문 분석, 이미지 생성 및 인식, 스캔, 요청 검토 및 서명 세션 |
| 능력 상태 | 빌드 지원, 장치 가용성, 호스트 활성화, 현재 준비 상태 및 비가용성 이유 |

사업 자격, 기관 지위 및 거래 실행은 대상 체인 계약에 따라 결정됩니다. 호스트는 비즈니스 설명, 페이지 및 사용자 확인을 담당합니다. 코드 자체를 스캔하는 기능은 기관 또는 투표 권한을 부여하지 않습니다.

| 플랫폼 제공 | 타겟 호스트 |
|---|---|
| Android | Android 모바일 애플리케이션 및 해당 네이티브 브리지 |
| Apple | iOS 및 macOS(제공된 기본 Apple 구성 요소 사용) |
| Windows | Windows 기본 및 Flutter 호스팅 |
| LinuxARM | Linux ARM64 기본 및 Flutter 호스트 |

현재 Linux 플러그인은 ARM64로 제한됩니다. 국가별 지원 여부는 패키지에 포함된 전체 체인 사양과 실제 검증 상태에 따라 결정됩니다. 국가 목록만으로는 모든 네트워크를 사용할 수 있다고 간주할 수 없습니다.

<a id="integration"></a>

## 접속 방법

### 1. 플랫폼 패키지의 완전하고 동일한 버전을 얻습니다.

[공식 출시 페이지](https://github.com/crcfrcn/citizensdk/releases)에서 해당 플랫폼의 전체 SDK를 선택하고 배송 목록, 요약 및 소스 코드 버전을 확인하세요. 전체 패키지에는 공용 인터페이스, 플랫폼 호스트, 기본 라이브러리, 프로토콜 및 체인 규제 리소스도 포함됩니다. 단일 Rust 라이브러리로는 전체 플랫폼 패키지를 대체하기에 충분하지 않습니다.

소스 코드 개발은 이 웨어하우스와 동일한 수준의 `citizenchain/` 공유 소스를 사용합니다. Development Checkout을 직접 사용하는 경우 인터페이스 버전에 맞는 네이티브 빌드 제품도 준비해야 합니다.

### 2. Flutter는 배달 디렉터리를 참조합니다.

호스트 프로젝트의 `vendor/citizensdk/`에 있는 전체 SDK에 `pubspec.yaml`가 포함된 디렉터리를 배치하고 호스트 `pubspec.yaml`에서 선언합니다.

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

그런 다음 호스트 프로젝트에서 `flutter pub get`를 실행합니다. 기본 리소스는 동일한 전달 세트에서 나와야 합니다. 리소스, ABI 및 인터페이스 불일치는 수신 오류로 처리되어야 합니다.

### 3. 실제 필요에 따라 인스턴스를 엽니다.

다음은 현재 Dart 인터페이스의 최소 QR 모듈 수명주기 예입니다. 완전한 기본 SDK를 통합하고 지갑 및 체인 동기화를 시작하지 않는 Flutter 환경이 필요합니다.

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

모듈 비트 세트는 [`CitizenSdkModules`](../../../../lib/models/capability.dart)를 참조하세요. 체인 및 지갑 시나리오에서는 먼저 `CitizenSdk.prepareNetwork('CN', modules: ...)`를 사용하여 선택한 네트워크를 확인한 다음 `CitizenSdk.open`에 일치하는 모듈 및 네트워크가 제공되며 인터페이스에 따라 격리된 저장소 및 장치 인증이 준비됩니다. 모듈 종속성은 코어에 의해 확인되며 어떤 비트 조합도 유효하다고 가정할 수 없습니다.

C/C++ 액세스는 [`include/citizensdk.h`](../../../../include/citizensdk.h), 관련 유형 및 QR 헤더로 시작하고 ABI, 버퍼, 콜백, 요청 결과 및 리소스 릴리스 계약을 따릅니다. Dart 바인딩이나 C 함수 서명을 수동으로 추측하지 마세요.

<a id="lifecycle"></a>

## 인스턴스, 상태 및 리소스 관리

![플랫폼 전달을 위한 프로세스 선택, 모듈 활성화, 인스턴스 열기, 기능 및 이벤트 처리, 리소스 종료](workflow.svg)

인스턴스는 자체 핵심 핸들, 요청 및 실제 플랫폼 리소스를 보유합니다. 필요한 경우 `close()`를 기다렸다가 공용 인터페이스에 따라 구독, 스캔, 서명 세션 및 트랜잭션 관련 작업을 종료합니다.

- 국가 구성에 따라 네트워크, 지갑, 저장 범위가 결정됩니다. 여러 국가 인스턴스는 독립적으로 유지됩니다.
- 기능 상태에는 `supported`, `available`, `enabled`, `ready` 및 이유가 포함됩니다. 실제 준비 상태에 따라 페이지를 열어서 작업해야 합니다.
- 방송, 포함, 최종 확인, 실행 성공은 별도로 처리됩니다. 실패와 연결 끊김은 성공이나 빈 데이터로 위장될 수 없습니다.
- 핫 계정은 실제 장치의 인증 및 보호 기능을 사용합니다. 외부 콜드 서명은 독립 지갑에서 사용자가 검토하고 확인합니다.

<a id="build"></a>

## 소스에서 빌드 및 확인

도구 및 기본 종속성 버전에는 [`scripts/config.mjs`](../../../../scripts/config.mjs)가 적용됩니다. Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2`가 이제 선언되었으며 플랫폼에 따라 NDK, CMake, 컴파일러 및 시스템 보안 기능이 준비되어 있습니다.

체인 규칙, QR 코드 프로토콜 및 서명 코어를 포함하여 소스 코드의 공유 종속성은 동일한 레벨 `citizenchain/`에 있습니다. 다른 종속성이 있는 CC58 수정 파일 잠금; 공개 헤더와 생성된 Dart 바인딩은 일관되어야 합니다.

이 컴퓨터에서 선언한 기본 컴파일 항목은 다음과 같습니다.

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

한 번에 하나의 플랫폼을 선택하십시오. 네이티브 스크립트는 선언된 도구 디렉터리를 사용하여 전체 출력 프로젝트를 생성합니다. Windows, LinuxARM 및 공식 플랫폼 패키지는 [각 플랫폼의 워크플로우](../../../../.github/workflows/) 및 [`scripts/automation.mjs`](../../../../scripts/automation.mjs)에 따라 구축, 승인, 조립 및 제공됩니다.

코어 반환 항목은 `cargo test --locked`에서 시작할 수 있습니다. 전체 플랫폼 액세스는 공개 C ABI, 기본 호스트, Dart 바인딩 및 Flutter 소비도 확인해야 합니다. 핵심 테스트를 통과했다고 해서 모든 플랫폼이나 실제 장치가 승인되었다는 의미는 아닙니다.

<a id="source"></a>

## 소스 코드 탐색

| 경로 | 책임 |
|---|---|
| [`core/src/`](../../../../core/src/) | 유일한 Rust 비즈니스 핵심, 기능, 체인, 계정, 트랜잭션 및 공개 ABI |
| [`core/cpp/`](../../../../core/cpp/) | 이미지 스캐닝 및 Dart 브리징 패키지 |
| [`include/`](../../../../include/) | 공용 C 헤더 파일 및 유형 계약 |
| [`lib/`](../../../../lib/) | Dart 인터페이스, 모델, 기본 바인딩 및 소비 회귀 |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Android 및 Apple 플랫폼 호스트 |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | 데스크탑 호스트 및 시스템 리소스 배선 |
| [`smoldot/`](../../../../smoldot/) | 잠긴 라이트 클라이언트 업스트림 및 해당 출처에 대한 설명 |
| [`scripts/`](../../../../scripts/) | 플랫폼 구축, 의존성 선택, 수용 및 공식 조립 |

## 문서 및 라이센스

[SDK 기능 설명](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [오프라인 지갑](https://github.com/crcfrcn/citizenwallet)

독립적인 자체 코드는 [MIT](../../../../LICENSE-MIT)를 채택합니다. 업스트림 Apache, GPL 및 클래스 경로 예외의 적용 가능한 범위는 [LICENSE](../../../../LICENSE) 및 [GPL 텍스트](../../../../LICENSE-GPL-3.0)에서 찾을 수 있습니다.

---

이 번역은 기계 번역입니다. 명령, 경로 및 인터페이스 이름은 동일하게 유지되며 기술적 의미는 원래 중국어 간체 텍스트에 따릅니다. [简体中文](../../../../README.md)
