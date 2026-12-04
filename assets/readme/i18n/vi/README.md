<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="Ngôn ngữ"> <strong>Tiếng Việt</strong></summary>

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
<a href="../ko/README.md" lang="ko" hreflang="ko">한국어</a><br>
<a href="../id/README.md" lang="id" hreflang="id">Bahasa Indonesia</a><br>
<a href="../vi/README.md" lang="vi" hreflang="vi">Tiếng Việt ✓</a><br>
<a href="../th/README.md" lang="th" hreflang="th">ไทย</a><br>
<a href="../tr/README.md" lang="tr" hreflang="tr">Türkçe</a><br>
</p>
</details>
</div>
<!-- readme-language-menu:end -->

# CitizenSDK · Gói phần mềm công dân

**chuyển giao đồng bộ hóa chuỗi, tài khoản, chữ ký, giao dịch và quét mã QR cho cùng một bộ thành phần cơ bản, cho phép các ứng dụng tập trung vào hoạt động kinh doanh của riêng mình.**

CitizenSDK là sản phẩm truy cập lõi Rust, ABI công khai và Flutter/Dart dành cho các nhà phát triển ứng dụng CitizenChain. CitizenApp và các máy chủ khác có thể kết hợp các khả năng cơ bản theo yêu cầu và tái sử dụng các giao thức, tài khoản và kết quả thực thi nhất quán.

[Năng lực và nền tảng](#capabilities) · [Phương thức truy cập](#integration) · [Vòng đời của instance](#lifecycle) · [Xây dựng và giao hàng](#build) · Điều hướng mã nguồn [Điều hướng mã nguồn](#source)

Máy chủ ![Máy chủ gọi kernel Rust và máy chủ nền tảng tương ứng thông qua giao diện Dart hoặc giao diện C công cộng](overview.svg) thông qua Dart hoặc giao diện C công cộng.

<a id="capabilities"></a>

## Những khả năng nào được cung cấp?

| khả năng | Mục đích |
|---|---|
| Đọc và đồng bộ hóa chuỗi | Khách hàng nhẹ, trạng thái, khối, sự kiện, số dư và thông tin xác nhận cuối cùng |
| Ví và Tài khoản | Tạo ví, khôi phục, tài khoản phái sinh, tên, tài khoản mặc định và phạm vi lưu trữ cục bộ |
| chữ ký | Chữ ký ủy quyền cục bộ, yêu cầu chữ ký lạnh bên ngoài và xác minh phản hồi |
| giao dịch | Chuẩn bị, nộp, xác minh, kết quả thực hiện và lịch sử giao dịch |
| mã QR | Mã hóa và phân tích tài liệu, tạo và nhận dạng hình ảnh, quét, xem xét yêu cầu và ký các phiên |
| trạng thái khả năng | Hỗ trợ xây dựng, tính khả dụng của thiết bị, hỗ trợ máy chủ, lý do sẵn sàng và không sẵn sàng hiện tại |

Trình độ kinh doanh, vị trí tổ chức và việc thực hiện giao dịch được xác định bởi thỏa thuận chuỗi mục tiêu; máy chủ chịu trách nhiệm mô tả doanh nghiệp, xác nhận trang và người dùng. Bản thân khả năng quét mã không mang lại đặc quyền về tổ chức hoặc biểu quyết.

| Phân phối nền tảng | Máy chủ được nhắm mục tiêu |
|---|---|
| Android | Ứng dụng di động Android và các cầu nối gốc tương ứng |
| Apple | iOS và macOS, sử dụng các thành phần gốc của Apple như đã phân phối |
| Windows | Lưu trữ Windows gốc và Flutter |
| LinuxARM | Máy chủ gốc và máy chủ Flutter Linux ARM64 |

Hiện tại plugin Linux bị giới hạn ở ARM64. Hỗ trợ quốc gia được xác định bởi thông số kỹ thuật chuỗi hoàn chỉnh đi kèm với gói và trạng thái xác minh thực tế. Không thể coi rằng tất cả các mạng đều khả dụng chỉ dựa trên danh sách quốc gia.

<a id="integration"></a>

## Cách truy cập

### 1. Nhận phiên bản hoàn chỉnh và giống nhau của gói nền tảng

Chọn SDK hoàn chỉnh của nền tảng tương ứng từ trang phát hành chính thức [Trang phát hành chính thức](https://github.com/crcfrcn/citizensdk/releases) và kiểm tra danh sách phân phối, tóm tắt và phiên bản mã nguồn. Gói hoàn chỉnh cũng bao gồm các giao diện công cộng, máy chủ nền tảng, thư viện gốc, giao thức và tài nguyên quy định chuỗi; một thư viện Rust không đủ để thay thế toàn bộ gói nền tảng.

Phát triển mã nguồn sử dụng kho này và nguồn chia sẻ `citizenchain/` cùng cấp. Khi sử dụng trực tiếp quá trình kiểm tra phát triển, bạn cũng cần chuẩn bị các sản phẩm bản dựng gốc phù hợp với phiên bản giao diện.

### 2. Flutter tham chiếu thư mục phân phối

Đặt thư mục chứa `pubspec.yaml` trong SDK hoàn chỉnh trong `vendor/citizensdk/` của dự án máy chủ và khai báo trong máy chủ `pubspec.yaml`:

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

Sau đó thực thi `flutter pub get` trong dự án máy chủ. Tài nguyên gốc phải đến từ cùng một nhóm giao hàng; tài nguyên, ABI và giao diện không khớp sẽ được xử lý dưới dạng lỗi sắp xảy ra.

### 3. Mở instance theo nhu cầu thực tế

Dưới đây là ví dụ về vòng đời mô-đun QR tối thiểu trong giao diện Dart hiện tại. Nó yêu cầu môi trường Flutter đã tích hợp SDK gốc hoàn chỉnh và không bắt đầu đồng bộ hóa ví và chuỗi:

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

Xem [`CitizenSdkModules`](../../../../lib/models/capability.dart) để biết bộ bit mô-đun. Trong kịch bản chuỗi và ví, `CitizenSdk.prepareNetwork('CN', modules: ...)` trước tiên được sử dụng để xác minh mạng đã chọn, sau đó `CitizenSdk.open` được cung cấp mô-đun và mạng phù hợp, đồng thời chuẩn bị bộ lưu trữ biệt lập và ủy quyền thiết bị theo giao diện. Các phần phụ thuộc của mô-đun được xác minh bởi lõi và mọi tổ hợp bit đều không thể được coi là hợp lệ.

Quyền truy cập C/C++ bắt đầu bằng [`include/citizensdk.h`](../../../../include/citizensdk.h), các loại liên quan và tiêu đề QR, đồng thời tuân theo ABI, bộ đệm, lệnh gọi lại, kết quả yêu cầu và hợp đồng giải phóng tài nguyên; không đoán các ràng buộc Dart hoặc chữ ký hàm C theo cách thủ công.

<a id="lifecycle"></a>

## Quản lý phiên bản, trạng thái và tài nguyên

![Chọn các quy trình để phân phối nền tảng, kích hoạt mô-đun, mở phiên bản, xử lý khả năng và sự kiện, cũng như tắt tài nguyên](workflow.svg)

Một phiên bản có các điều khiển cốt lõi, yêu cầu và tài nguyên nền tảng thực tế của riêng nó. Khi cần, hãy đợi `close()` và kết thúc đăng ký, quét, phiên ký và các công việc liên quan đến giao dịch theo giao diện chung.

- Cấu hình quốc gia xác định phạm vi mạng, ví và lưu trữ; nhiều trường hợp quốc gia vẫn độc lập.
- Trạng thái khả năng bao gồm `supported`, `available`, `enabled`, `ready` và lý do; trang phải được mở để hoạt động theo trạng thái sẵn sàng thực tế.
- Việc phát sóng, bao gồm, xác nhận cuối cùng và thực hiện thành công được xử lý riêng. Lỗi và ngắt kết nối không thể được ngụy trang dưới dạng thành công hoặc dữ liệu trống.
- Tài khoản nóng sử dụng khả năng ủy quyền và bảo vệ của thiết bị thực tế; chữ ký lạnh bên ngoài được người dùng xem xét và xác nhận trong một ví độc lập.

<a id="build"></a>

## Xây dựng và xác minh từ nguồn

Các công cụ và phiên bản phụ thuộc gốc phải tuân theo [`scripts/config.mjs`](../../../../scripts/config.mjs); Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2` hiện đã được khai báo và NDK, CMake, trình biên dịch và khả năng bảo mật hệ thống được chuẩn bị theo nền tảng.

Các phần phụ thuộc được chia sẻ của mã nguồn được đặt ở cùng cấp độ `citizenchain/`, bao gồm các quy tắc chuỗi, giao thức mã QR và lõi chữ ký. Khóa tệp đã sửa CC58 với các phụ thuộc khác; các tiêu đề công khai và các ràng buộc Dart được tạo phải nhất quán.

Mục biên dịch gốc được khai báo bởi máy này:

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

Chọn một nền tảng tại một thời điểm; tập lệnh gốc dựa vào thư mục công cụ đã khai báo của nó để tạo dự án đầu ra hoàn chỉnh. Windows, LinuxARM và các gói nền tảng chính thức được xây dựng, chấp nhận, lắp ráp và phân phối theo [Quy trình làm việc cho từng nền tảng](../../../../.github/workflows/) và [`scripts/automation.mjs`](../../../../scripts/automation.mjs).

Mục nhập trả về cốt lõi có thể bắt đầu từ `cargo test --locked`; quyền truy cập toàn bộ nền tảng cũng phải xác minh C ABI công khai, máy chủ gốc, liên kết Dart và mức tiêu thụ Flutter. Vượt qua bài kiểm tra cốt lõi không có nghĩa là tất cả nền tảng hoặc thiết bị thực đều được chấp nhận.

<a id="source"></a>

## Điều hướng mã nguồn

| con đường | Trách nhiệm |
|---|---|
| [`core/src/`](../../../../core/src/) | Cốt lõi kinh doanh, khả năng, chuỗi, tài khoản, giao dịch và ABI công khai duy nhất của Rust |
| [`core/cpp/`](../../../../core/cpp/) | Gói quét hình ảnh và cầu nối Dart |
| [`include/`](../../../../include/) | Các tệp tiêu đề C công khai và loại hợp đồng |
| [`lib/`](../../../../lib/) | Giao diện phi tiêu, mô hình, liên kết gốc và hồi quy tiêu dùng |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Máy chủ nền tảng Android và Apple |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | Máy chủ để bàn và kết nối tài nguyên hệ thống |
| [`smoldot/`](../../../../smoldot/) | Ứng dụng khách ánh sáng bị khóa ngược dòng và mô tả nguồn gốc của nó |
| [`scripts/`](../../../../scripts/) | Xây dựng nền tảng, lựa chọn phụ thuộc, chấp nhận và lắp ráp chính thức |

## Tài liệu và giấy phép

[Mô tả tính năng của SDK](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [Ví ngoại tuyến](https://github.com/crcfrcn/citizenwallet)

Mã riêng độc lập thông qua [MIT](../../../../LICENSE-MIT). Phạm vi áp dụng của các ngoại lệ ngược dòng Apache, GPL và Classpath được tìm thấy trong văn bản [LICENSE](../../../../LICENSE) và [Văn bản GPL](../../../../LICENSE-GPL-3.0).

---

Bản dịch này là bản dịch máy; các lệnh, đường dẫn và tên giao diện vẫn giữ nguyên và ý nghĩa kỹ thuật tuân theo văn bản gốc tiếng Trung giản thể. [简体中文](../../../../README.md)
