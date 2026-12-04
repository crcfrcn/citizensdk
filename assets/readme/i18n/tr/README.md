<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="Dil"> <strong>Türkçe</strong></summary>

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
<a href="../vi/README.md" lang="vi" hreflang="vi">Tiếng Việt</a><br>
<a href="../th/README.md" lang="th" hreflang="th">ไทย</a><br>
<a href="../tr/README.md" lang="tr" hreflang="tr">Türkçe ✓</a><br>
</p>
</details>
</div>
<!-- readme-language-menu:end -->

# CitizenSDK · Citizen yazılım paketi

**, zincir senkronizasyonunu, hesapları, imzaları, işlemleri ve QR kod taramayı aynı temel bileşenlere devrederek uygulamaların kendi işlerine odaklanmasına olanak tanır.**

CitizenSDK, CitizenChain uygulama geliştiricilerine yönelik bir Rust çekirdekli, genel C ABI ve Flutter/Dart erişim ürünüdür. CitizenApp ve diğer ana bilgisayarlar, talep üzerine temel yetenekleri birleştirebilir ve tutarlı protokolleri, hesapları ve yürütme sonuçlarını yeniden kullanabilir.

[Yetenekler ve platformlar](#capabilities) · [Erişim yöntemi](#integration) · [Örnek yaşam döngüsü](#lifecycle) · [İnşa et ve teslim et](#build) · [Kaynak kodu navigasyonu](#source)

![Ana bilgisayar, Rust çekirdeğini ve ilgili platform ana bilgisayarını Dart veya genel C arayüzü aracılığıyla çağırır](overview.svg)'yi çağırır.

<a id="capabilities"></a>

## Hangi özellikler sağlanır

| Yetenek | Kullanım Alanları |
|---|---|
| Zincir okuma ve senkronize etme | Hafif istemci, durum, blok, olay, bakiye ve nihai onay bilgileri |
| Cüzdanlar ve hesaplar | Cüzdan oluşturma, kurtarma, türetilmiş hesaplar, isimler, varsayılan hesaplar ve yerel depolama kapsamları |
| İmza | Yerel yetkilendirme imzaları, harici soğuk imza talepleri ve yanıt doğrulaması |
| işlem | Hazırlık, gönderim, doğrulama, yürütme sonuçları ve işlem geçmişi |
| QR kodu | Belge kodlama ve ayrıştırma, görüntü oluşturma ve tanıma, tarama, talep incelemesi ve imza oturumları |
| Yetenek durumu | Destek oluşturma, cihaz kullanılabilirliği, ana bilgisayar etkin, mevcut hazır bulunma durumu ve kullanılamazlık nedenleri |

İş nitelikleri, kurumsal pozisyonlar ve işlem yürütme, hedef zincir anlaşmasıyla belirlenir; ev sahibi işletme açıklamasından, sayfadan ve kullanıcı onayından sorumludur. Kodu tarama yeteneği, kurumsal ayrıcalıklar veya oy verme ayrıcalıkları sağlamaz.

| Platform teslimatı | Bölgeye bakan ev sahibi |
|---|---|
| Android | Android mobil uygulamaları ve ilgili yerel köprüler |
| Apple | iOS ve macOS, teslim edildiği şekliyle yerel Apple bileşenlerini kullanıyor |
| Windows | Windows yerel ve Flutter barındırma |
| LinuxARM | Linux ARM64 yerel ve Flutter ana bilgisayarı |

Şu anda Linux eklentileri ARM64 ile sınırlıdır. Ülke desteği, paketin tam şartnamesi ve gerçek doğrulama durumu ile belirlenir; sadece ülke listesi tüm ağların mevcut olduğu anlamına gelmez.

<a id="integration"></a>

## Nasıl erişilir

### 1. Platform paketinin tam ve aynı sürümünü edinin

[Resmi yayın sayfası](https://github.com/crcfrcn/citizensdk/releases)'den ilgili platformun SDK'sının tamamını seçin ve teslimat listesini, özeti ve kaynak kodu sürümünü kontrol edin. Paketin tamamı aynı zamanda genel arayüzleri, platform ana bilgisayarlarını, yerel kütüphaneleri, protokolleri ve zincir düzenleme kaynaklarını da içerir; tek bir Rust kütüphanesi tüm platform paketini değiştirmek için yeterli değildir.

Kaynak kod geliştirme bu depoyu ve paylaşılan kaynaklar `citizenchain/` eş düzeyinde kullanır. Doğrudan geliştirme kontrolü kullanırken, arayüz sürümüne uygun yerel derlemeleri de hazırlamanız gerekir.

### 2. Flutter teslimat dizinine başvuruyor

Ana `pubspec.yaml` içeren dizini, ana `pubspec.yaml` içinde şöyle bildirerek tam SDK'nın tam SDK'`vendor/citizensdk/` sında yerleştirin:

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

Sonra `flutter pub get` ana projede çalıştırın. Yerel kaynaklar aynı teslimat setinden gelmelidir; Kaynaklar, ABI'ler ve arayüzler arasındaki uyumsuzluklar erişim hatası olarak değerlendirilmelidir.

### 3. Örneği gerçek ihtiyaçlara göre açın

Aşağıda mevcut Dart arayüzü altında minimum QR modülü yaşam döngüsü örneği bulunmaktadır. Yerel SDK'nın tamamını entegre eden bir Flutter ortamı gerektirir ve cüzdan ve zincir senkronizasyonunu başlatmaz:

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

Modül bit koleksiyonu [`CitizenSdkModules`](../../../../lib/models/capability.dart) içinde gösterilmiştir. Zincir ve cüzdan senaryosu önce seçilen ağı doğrulamak için `CitizenSdk.prepareNetwork('CN', modules: ...)` kullanır, ardından `CitizenSdk.open` için uyumlu modüller ve ağlar sağlar ve arayüze göre depolama ile cihaz yetkilendirmesini ayırmaya hazırlanır. Modül bağımlılıkları çekirdek tarafından doğrulanır ve herhangi bir bit kombinasyonu için geçerli olduğu varsayılamaz.

C/C++ erişimi [`include/citizensdk.h`](../../../../include/citizensdk.h), ilgili türler ve QR başlıkları ile başlar ve ABI, arabellekler, geri aramalar, istek sonuçları ve kaynak sürüm sözleşmelerini takip eder; Dart bağlamalarını veya C işlevi imzalarını manuel olarak tahmin etmeyin.

<a id="lifecycle"></a>

## Örnekleri, durumları ve kaynakları iyi yönetin

![Platform teslimatı için süreçleri seçin, modülleri etkinleştirin, örnekleri açın, yetenekleri ve olayları yönetin ve kaynakları kapatın](workflow.svg)

Bir örnek kendi temel tanıtıcılarını, isteklerini ve gerçek platform kaynaklarını içerir. Gerektiğinde `close()`'yi bekleyin ve genel arayüze göre abonelik, tarama, imzalama oturumu ve işlemle ilgili işleri sonlandırın.

- Ülke yapılandırması ağ, cüzdan ve depolama kapsamını belirler; Birden fazla ulusal vaka bağımsız kalmaya devam ediyor.
- Yetenek durumları `supported`, `available`, `enabled`, `ready` ve nedenleri içerir; Sayfa, gerçekten hazırmış gibi çalışmaya açık olmalıdır.
- Yayın, İndeksli, Son Onay ve Yürütme Başarısı ayrı ayrı ele alınır; arızalar ve bağlantı kopmaları başarı veya boş veri olarak gizlenemez.
- Gerçek ekipmanın sıcak hesap kullanımı için yetkilendirme ve koruma yetenekleri; Harici soğuk imzalar, bağımsız cüzdanlarda kullanıcılar tarafından incelenir ve onaylanır.

<a id="build"></a>

## Kaynaktan derleyin ve doğrulayın

Araçlar ve yerel bağımlılıklar [`scripts/config.mjs`](../../../../scripts/config.mjs) temellidir; Burada Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2` ilan ediyor ve platformlara göre NDK, CMake, derleyici ve sistem güvenliği yeteneklerini hazırlıyoruz.

Kaynak kodu paylaşım bağımlılıkları, zincir spesifikasyonları, QR kod protokolleri ve imza çekirdekleri dahil olmak üzere eş düzeyinde `citizenchain/` içinde bulunur. CC58 ve diğer bağımlılıkları korumak için dosyaları kilitleyin; Açık başlık dosyası ile oluşturulan Dart bağlaması tutarlı olmalıdır.

Bu makine tarafından bildirilen yerel derleme girişi:

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

Bir seferde bir platform seçin; Yerel betikler, tam çıktı projeleri oluşturmak için beyan edilmiş araç dizinine dayanır. Windows, LinuxARM ve resmi platform paketleri, oluşturma, kabul, montaj ve teslimat için platform tarafından [Her platform için iş akışları](../../../../.github/workflows/) ve [`scripts/automation.mjs`](../../../../scripts/automation.mjs) iş akışları tarafından oluşturulur.

Çekirdek regresyon girişi `cargo test --locked`'dan başlayabilir; Tam platform erişimi ayrıca genel C ABI, yerel ana bilgisayar, Dart bağlama ve Flutter tüketiminin doğrulanmasını gerektirir. Temel testleri geçmek, tüm platformların veya gerçek cihazların kabul edildiği anlamına gelmez.

<a id="source"></a>

## Kaynak kodu navigasyonu

| Yol | Sorumluluklar |
|---|---|
| [`core/src/`](../../../../core/src/) | Benzersiz Rust iş çekirdeği, yetenekleri, zincirleri, hesapları, işlemleri ve halka açık ABI'leri |
| [`core/cpp/`](../../../../core/cpp/) | Görüntü tarama, Dart köprüleme ile eşleştirilir |
| [`include/`](../../../../include/) | Genel C-başlık dosyaları ve sözleşme türü |
| [`lib/`](../../../../lib/) | Dart arayüzü, model, yerel bağlama ve tüketim regresyonu |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Android ve Apple platformu ana bilgisayarları |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | Masaüstü ana bilgisayar sistem kaynaklarına bağlanır |
| [`smoldot/`](../../../../smoldot/) | Yukarı akışta kilitli ışık istemcisi ve kaynağının açıklaması |
| [`scripts/`](../../../../scripts/) | Platform inşası, bağımlılık seçimi, kabulü ve resmi montaj |

## Dokümantasyon ve lisanslar

[SDK özellik açıklaması](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [Çevrimdışı cüzdanlar](https://github.com/crcfrcn/citizenwallet)

Bağımsız kod [MIT](../../../../LICENSE-MIT) kullanır. Upstream Apache, GPL ve Classpath istisnaları gibi ilgili kapsamlar [LICENSE](../../../../LICENSE) ve [GPL metni](../../../../LICENSE-GPL-3.0)'da detaylandırılmıştır.

---

Bu çeviri makine çevirisi; Komutlar, yollar ve arayüz adları değişmeden kalır ve teknik anlamları Çince Basitleştirilmiş orijinaline dayanır. [简体中文](../../../../README.md)
