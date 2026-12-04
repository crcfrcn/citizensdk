<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="Bahasa"> <strong>Bahasa Indonesia</strong></summary>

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
<a href="../id/README.md" lang="id" hreflang="id">Bahasa Indonesia ✓</a><br>
<a href="../vi/README.md" lang="vi" hreflang="vi">Tiếng Việt</a><br>
<a href="../th/README.md" lang="th" hreflang="th">ไทย</a><br>
<a href="../tr/README.md" lang="tr" hreflang="tr">Türkçe</a><br>
</p>
</details>
</div>
<!-- readme-language-menu:end -->

# CitizenSDK · Paket perangkat lunak warga

**menyerahkan sinkronisasi rantai, akun, tanda tangan, transaksi, dan pemindaian kode QR ke rangkaian komponen dasar yang sama, memungkinkan aplikasi untuk fokus pada bisnisnya sendiri.**

CitizenSDK adalah produk akses Rust core, C ABI publik dan Flutter / Dart untuk pengembang aplikasi CitizenChain. CitizenApp dan host lainnya dapat menggabungkan kemampuan dasar sesuai permintaan dan menggunakan kembali protokol, akun, dan hasil eksekusi yang konsisten.

[Kemampuan dan platform](#capabilities) · [Metode akses](#integration) · [Siklus hidup instance](#lifecycle) · [Membangun dan mengirimkan](#build) · [Navigasi kode sumber](#source)

Host ![Host memanggil kernel Rust dan host platform yang sesuai melalui Dart atau antarmuka C publik](overview.svg) melalui Dart atau antarmuka C publik.

<a id="capabilities"></a>

## Kemampuan apa saja yang disediakan?

| Kemampuan | Tujuan |
|---|---|
| Pembacaan berantai dan sinkronisasi | Klien ringan, status, blok, acara, saldo, dan informasi konfirmasi akhir |
| Dompet dan Akun | Pembuatan dompet, pemulihan, akun turunan, nama, akun default, dan rentang penyimpanan lokal |
| tanda tangan | Tanda tangan otorisasi lokal, permintaan tanda tangan dingin eksternal, dan verifikasi respons |
| transaksi | Persiapan, penyerahan, verifikasi, hasil pelaksanaan dan riwayat transaksi |
| kode QR | Pengodean dan penguraian dokumen, pembuatan dan pengenalan gambar, pemindaian, peninjauan permintaan, dan sesi penandatanganan |
| status kemampuan | Membangun dukungan, ketersediaan perangkat, pengaktifan host, kesiapan saat ini dan alasan tidak tersedianya |

Kualifikasi bisnis, posisi institusional, dan pelaksanaan transaksi ditentukan oleh perjanjian rantai target; tuan rumah bertanggung jawab atas deskripsi bisnis, halaman, dan konfirmasi pengguna. Kemampuan untuk memindai kode itu sendiri tidak memberikan hak institusional atau hak suara.

| Pengiriman platform | Tuan rumah yang ditargetkan |
|---|---|
| Android | Aplikasi seluler Android dan jembatan asli yang sesuai |
| Apple | iOS dan macOS, menggunakan komponen asli Apple seperti yang dikirimkan |
| Windows | Hosting asli Windows dan Flutter |
| LinuxARM | Linux asli ARM64 dan host Flutter |

Saat ini plugin Linux terbatas pada ARM64. Dukungan negara ditentukan oleh spesifikasi rantai lengkap yang disertakan dengan paket dan status verifikasi sebenarnya. Tidak dapat dianggap bahwa semua jaringan tersedia berdasarkan daftar negara saja.

<a id="integration"></a>

## Cara mengakses

### 1. Dapatkan paket platform versi lengkap dan sama

Pilih SDK lengkap dari platform yang sesuai dari halaman rilis resmi [Halaman rilis resmi](https://github.com/crcfrcn/citizensdk/releases), dan periksa daftar pengiriman, ringkasan, dan versi kode sumber. Paket lengkapnya juga mencakup antarmuka publik, host platform, perpustakaan asli, protokol, dan sumber daya regulasi rantai; satu perpustakaan Rust tidak cukup untuk menggantikan seluruh paket platform.

Pengembangan kode sumber menggunakan gudang ini dan sumber bersama tingkat `citizenchain/` yang sama. Saat menggunakan checkout pengembangan secara langsung, Anda juga perlu menyiapkan produk build asli yang cocok dengan versi antarmuka.

### 2. Flutter mereferensikan direktori pengiriman

Tempatkan direktori yang berisi `pubspec.yaml` di SDK lengkap di `vendor/citizensdk/` proyek host, dan deklarasikan di host `pubspec.yaml`:

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

Kemudian jalankan `flutter pub get` di proyek host. Sumber daya asli harus berasal dari rangkaian pengiriman yang sama; ketidakcocokan sumber daya, ABI, dan antarmuka harus ditangani sebagai kesalahan masuk.

### 3. Buka instance sesuai kebutuhan sebenarnya

Di bawah ini adalah contoh siklus hidup modul QR minimal pada antarmuka Dart saat ini. Ini memerlukan lingkungan Flutter yang telah mengintegrasikan SDK asli lengkap, dan tidak memulai sinkronisasi dompet dan rantai:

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

Lihat [`CitizenSdkModules`](../../../../lib/models/capability.dart) untuk kumpulan bit modul. Dalam skenario rantai dan dompet, `CitizenSdk.prepareNetwork('CN', modules: ...)` pertama-tama digunakan untuk memverifikasi jaringan yang dipilih, dan kemudian `CitizenSdk.open` dilengkapi dengan modul dan jaringan yang cocok, dan penyimpanan terisolasi serta otorisasi perangkat disiapkan sesuai dengan antarmuka. Ketergantungan modul diverifikasi oleh inti, dan kombinasi bit apa pun tidak dapat dianggap valid.

Akses C/C++ dimulai dengan [`include/citizensdk.h`](../../../../include/citizensdk.h), tipe terkait, dan header QR, serta mengikuti ABI, buffer, callback, hasil permintaan, dan kontrak rilis sumber daya; jangan menebak secara manual binding Dart atau tanda tangan fungsi C.

<a id="lifecycle"></a>

## Kelola instans, status, dan sumber daya

![Pilih proses untuk pengiriman platform, mengaktifkan modul, membuka instance, menangani kemampuan dan event, serta mematikan sumber daya](workflow.svg)

Sebuah instance memiliki pegangan inti, permintaan, dan sumber daya platform aktualnya sendiri. Bila diperlukan, tunggu `close()` dan akhiri langganan, pemindaian, sesi penandatanganan, dan pekerjaan terkait transaksi sesuai dengan antarmuka publik.

- Konfigurasi negara menentukan cakupan jaringan, dompet, dan penyimpanan; beberapa negara tetap independen.
- Status kemampuan mencakup `supported`, `available`, `enabled`, `ready` dan alasannya; halaman harus dibuka untuk pengoperasian sesuai dengan status siap sebenarnya.
- Siaran, termasuk, konfirmasi akhir dan keberhasilan eksekusi ditangani secara terpisah. Kegagalan dan pemutusan hubungan tidak dapat disamarkan sebagai keberhasilan atau data kosong.
- Akun panas menggunakan kemampuan otorisasi dan perlindungan perangkat sebenarnya; tanda tangan dingin eksternal ditinjau dan dikonfirmasi oleh pengguna di dompet independen.

<a id="build"></a>

## Bangun dan verifikasi dari sumber

Alat dan versi ketergantungan asli tunduk pada [`scripts/config.mjs`](../../../../scripts/config.mjs); Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2` kini dideklarasikan, dan NDK, CMake, compiler, dan kemampuan keamanan sistem disiapkan sesuai dengan platform.

Ketergantungan bersama dari kode sumber terletak di tingkat yang sama `citizenchain/`, termasuk aturan rantai, protokol kode QR, dan inti tanda tangan. Kunci file diperbaiki CC58 dengan dependensi lain; header publik dan binding Dart yang dihasilkan harus konsisten.

Entri kompilasi asli yang dideklarasikan oleh mesin ini:

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

Pilih satu platform pada satu waktu; skrip asli bergantung pada direktori alat yang dideklarasikan untuk menghasilkan proyek keluaran lengkap. Windows, LinuxARM, dan paket platform resmi dibuat, diterima, dirakit, dan dikirimkan sesuai dengan [Alur kerja untuk setiap platform](../../../../.github/workflows/) dan [`scripts/automation.mjs`](../../../../scripts/automation.mjs).

Entri pengembalian inti dapat dimulai dari `cargo test --locked`; akses platform penuh juga harus memverifikasi C ABI publik, host asli, pengikatan Dart, dan konsumsi Flutter. Lulus tes inti tidak berarti semua platform atau perangkat sebenarnya telah diterima.

<a id="source"></a>

## Navigasi kode sumber

| jalan | Tanggung jawab |
|---|---|
| [`core/src/`](../../../../core/src/) | Satu-satunya inti bisnis Rust, kemampuan, rantai, akun, transaksi, dan ABI publik |
| [`core/cpp/`](../../../../core/cpp/) | Pemindaian gambar dan paket penghubung Dart |
| [`include/`](../../../../include/) | File header C publik dan ketik kontrak |
| [`lib/`](../../../../lib/) | Antarmuka dart, model, pengikatan asli, dan regresi konsumsi |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Host platform Android dan Apple |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | Host desktop dan kabel sumber daya sistem |
| [`smoldot/`](../../../../smoldot/) | Klien ringan yang terkunci di bagian hulu dan deskripsi asalnya |
| [`scripts/`](../../../../scripts/) | Konstruksi platform, pemilihan ketergantungan, penerimaan dan perakitan formal |

## Dokumentasi dan Lisensi

[Deskripsi fitur SDK](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [Dompet offline](https://github.com/crcfrcn/citizenwallet)

Kode independen sendiri mengadopsi [MIT](../../../../LICENSE-MIT). Cakupan pengecualian Apache, GPL, dan Classpath hulu yang berlaku dapat ditemukan di teks [LICENSE](../../../../LICENSE) dan [Teks GPL](../../../../LICENSE-GPL-3.0).

---

Terjemahan ini adalah terjemahan mesin; perintah, jalur, dan nama antarmuka tetap sama, dan arti teknisnya tunduk pada teks asli Mandarin Sederhana. [简体中文](../../../../README.md)
