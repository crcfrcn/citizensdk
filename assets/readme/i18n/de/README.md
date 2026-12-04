<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="Sprache"> <strong>Deutsch</strong></summary>

<p>
<a href="../../../../README.md" lang="zh-CN" hreflang="zh-CN">简体中文</a><br>
<a href="../zh-TW/README.md" lang="zh-TW" hreflang="zh-TW">繁體中文</a><br>
<a href="../en/README.md" lang="en" hreflang="en">English</a><br>
<a href="../es/README.md" lang="es" hreflang="es">Español</a><br>
<a href="../fr/README.md" lang="fr" hreflang="fr">Français</a><br>
<a href="../de/README.md" lang="de" hreflang="de">Deutsch ✓</a><br>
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

# CitizenSDK · Citizen-Softwarepaket

**übergibt die Kettensynchronisierung, Konten, Signaturen, Transaktionen und das Scannen von QR-Codes an denselben Satz grundlegender Komponenten, sodass sich Anwendungen auf ihr eigenes Geschäft konzentrieren können.**

CitizenSDK ist ein Rust-Core-, öffentliches C-ABI- und Flutter-/Dart-Zugriffsprodukt für CitizenChain-Anwendungsentwickler. CitizenApp und andere Hosts können bei Bedarf grundlegende Funktionen kombinieren und konsistente Protokolle, Konten und Ausführungsergebnisse wiederverwenden.

[Fähigkeiten und Plattformen](#capabilities) · [Zugriffsmethode](#integration) · [Lebenszyklus der Instanz](#lifecycle) · [Bauen und liefern](#build) · [Quellcode-Navigation](#source)

Der ![Der Host ruft den Rust-Kernel und den entsprechenden Plattformhost über Dart oder die öffentliche C-Schnittstelle auf](overview.svg) über Dart oder die öffentliche C-Schnittstelle auf.

<a id="capabilities"></a>

## Welche Funktionen werden bereitgestellt?

| Fähigkeit | Zweck |
|---|---|
| Kettenlesen und Synchronisieren | Light-Clients, Status, Sperren, Ereignisse, Salden und endgültige Bestätigungsinformationen |
| Wallet und Konto | Wallet-Erstellung, Wiederherstellung, abgeleitetes Konto, Name, Standardkonto und lokaler Speicherbereich |
| Unterschrift | Lokale Autorisierungssignatur, externe Kaltsignaturanforderung und Antwortüberprüfung |
| Transaktion | Vorbereitung, Einreichung, Überprüfung, Ausführungsergebnisse und Transaktionsverlauf |
| QR-Code | Kodierung und Analyse von Dokumenten, Bildgenerierung und -erkennung, Scannen, Anforderungsüberprüfung und Signierungssitzungen |
| Fähigkeitsstatus | Build-Unterstützung, Geräteverfügbarkeit, Host-Aktivierung, aktuelle Bereitschaft und Gründe für die Nichtverfügbarkeit |

Geschäftsqualifikationen, institutionelle Positionen und Transaktionsabwicklung werden durch die Zielkettenvereinbarung bestimmt; Der Gastgeber ist für die Geschäftsbeschreibung, die Seite und die Benutzerbestätigung verantwortlich. Die Möglichkeit, den Code selbst zu scannen, verleiht keine institutionellen oder Stimmrechte.

| Plattformbereitstellung | Gezielter Host |
|---|---|
| Android | Android-Mobilanwendungen und entsprechende native Bridges |
| Apple | iOS und macOS unter Verwendung nativer Apple-Komponenten im Auslieferungszustand |
| Windows | Windows natives und Flutter-Hosting |
| LinuxARM | Linux ARM64 nativ und Flutter-Host |

Derzeit ist das Linux-Plugin auf ARM64 beschränkt. Die Länderunterstützung wird durch die im Paket enthaltene vollständige Kettenspezifikation und den tatsächlichen Verifizierungsstatus bestimmt. Allein aufgrund der Länderliste kann nicht davon ausgegangen werden, dass alle Netze verfügbar sind.

<a id="integration"></a>

## So greifen Sie zu

### 1. Besorgen Sie sich die vollständige und gleiche Version des Plattformpakets

Wählen Sie das vollständige SDK der entsprechenden Plattform auf der offiziellen Release-Seite [Offizielle Veröffentlichungsseite](https://github.com/crcfrcn/citizensdk/releases) aus und überprüfen Sie die Lieferliste, die Zusammenfassung und die Quellcodeversion. Das Komplettpaket umfasst außerdem öffentliche Schnittstellen, Plattform-Hosts, native Bibliotheken, Protokolle und Ressourcen zur Kettenregulierung; Eine einzelne Rust-Bibliothek reicht nicht aus, um das gesamte Plattformpaket zu ersetzen.

Die Entwicklung des Quellcodes verwendet dieses Warehouse und die gemeinsam genutzte Quelle `citizenchain/` derselben Ebene. Wenn Sie den Entwicklungs-Checkout direkt verwenden, müssen Sie auch native Build-Produkte vorbereiten, die der Schnittstellenversion entsprechen.

### 2. Flutter verweist auf das Lieferverzeichnis

Platzieren Sie das Verzeichnis mit `pubspec.yaml` im vollständigen SDK in `vendor/citizensdk/` des Hostprojekts und deklarieren Sie es im Host `pubspec.yaml`:

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

Führen Sie dann `flutter pub get` im Hostprojekt aus. Native Ressourcen müssen aus demselben Satz von Lieferungen stammen; Ressourcen-, ABI- und Schnittstellenkonflikte sollten als eingehende Fehler behandelt werden.

### 3. Öffnen Sie die Instanz entsprechend den tatsächlichen Anforderungen

Nachfolgend finden Sie ein minimales Beispiel für den Lebenszyklus eines QR-Moduls unter der aktuellen Dart-Schnittstelle. Es erfordert eine Flutter-Umgebung, die das komplette native SDK integriert hat und keine Wallet- und Chain-Synchronisierung startet:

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

Informationen zum Modulbitsatz finden Sie unter [`CitizenSdkModules`](../../../../lib/models/capability.dart). Im Ketten- und Wallet-Szenario wird zunächst `CitizenSdk.prepareNetwork('CN', modules: ...)` zur Überprüfung des ausgewählten Netzwerks verwendet. Anschließend wird `CitizenSdk.open` mit dem passenden Modul und Netzwerk bereitgestellt und der isolierte Speicher und die Geräteautorisierung werden entsprechend der Schnittstelle vorbereitet. Modulabhängigkeiten werden vom Kern überprüft und es kann nicht davon ausgegangen werden, dass beliebige Kombinationen von Bits gültig sind.

Der C/C++-Zugriff beginnt mit [`include/citizensdk.h`](../../../../include/citizensdk.h), zugehörigen Typen und QR-Headern und folgt dem ABI, Puffern, Rückrufen, Anforderungsergebnissen und Ressourcenfreigabeverträgen; Erraten Sie Dart-Bindungen oder C-Funktionssignaturen nicht manuell.

<a id="lifecycle"></a>

## Verwalten Sie Instanzen, Status und Ressourcen

![Wählen Sie Prozesse für die Bereitstellung der Plattform aus, aktivieren Sie Module, öffnen von Instanzen, handhaben von Funktionen und Ereignissen sowie schließen von Ressourcen](workflow.svg)

Eine Instanz enthält ihre eigenen Kern-Handles, Anforderungen und tatsächlichen Plattformressourcen. Warten Sie bei Bedarf auf `close()` und beenden Sie das Abonnement, das Scannen, die Signatursitzung und die transaktionsbezogenen Arbeiten entsprechend der öffentlichen Schnittstelle.

- Die Länderkonfiguration bestimmt Netzwerk-, Wallet- und Speicherbereiche; Mehrere Länderinstanzen bleiben unabhängig.
- Der Fähigkeitsstatus umfasst `supported`, `available`, `enabled`, `ready` und Gründe; Die Seite sollte entsprechend dem tatsächlichen Bereitschaftsstatus zur Bedienung geöffnet werden.
- Broadcast, inklusive, endgültige Bestätigung und Ausführungserfolg werden separat behandelt. Misserfolg und Verbindungsabbruch können nicht als Erfolg oder leere Daten getarnt werden.
- Hot-Konten nutzen die Autorisierungs- und Schutzfunktionen des tatsächlichen Geräts; Externe Kaltsignaturen werden vom Benutzer in einer unabhängigen Wallet überprüft und bestätigt.

<a id="build"></a>

## Erstellen und überprüfen Sie die Quelle

Tools und native Abhängigkeitsversionen unterliegen [`scripts/config.mjs`](../../../../scripts/config.mjs); Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2` sind jetzt deklariert und NDK-, CMake-, Compiler- und Systemsicherheitsfunktionen sind entsprechend der Plattform vorbereitet.

Die gemeinsamen Abhängigkeiten des Quellcodes befinden sich auf derselben Ebene `citizenchain/`, einschließlich Kettenregeln, QR-Code-Protokollen und Signaturkernen. Sperrdatei CC58 mit anderen Abhängigkeiten behoben; Öffentliche Header und generierte Dart-Bindungen sollten konsistent sein.

Der von dieser Maschine deklarierte native Kompilierungseintrag:

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

Wählen Sie jeweils eine Plattform aus; Das native Skript verlässt sich auf sein deklariertes Tools-Verzeichnis, um das vollständige Ausgabeprojekt zu generieren. Windows-, LinuxARM- und offizielle Plattformpakete werden gemäß [Workflows für jede Plattform](../../../../.github/workflows/) und [`scripts/automation.mjs`](../../../../scripts/automation.mjs) erstellt, akzeptiert, zusammengestellt und bereitgestellt.

Der Kernrückgabeeintrag kann bei `cargo test --locked` beginnen; Für den vollständigen Plattformzugriff müssen außerdem die öffentliche C-ABI, der native Host, die Dart-Bindung und der Flutter-Verbrauch überprüft werden. Das Bestehen des Kerntests bedeutet nicht, dass alle Plattformen oder realen Geräte akzeptiert wurden.

<a id="source"></a>

## Quellcode-Navigation

| Pfad | Verantwortlichkeiten |
|---|---|
| [`core/src/`](../../../../core/src/) | Der einzige Rust-Geschäftskern, Fähigkeiten, Ketten, Konten, Transaktionen und öffentliches ABI |
| [`core/cpp/`](../../../../core/cpp/) | Bildscan- und Dart-Bridging-Paket |
| [`include/`](../../../../include/) | Öffentliche C-Header-Dateien und Typverträge |
| [`lib/`](../../../../lib/) | Dart-Schnittstelle, Modell, native Bindung und Verbrauchsregression |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Hosts für Android- und Apple-Plattformen |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | Desktop-Host- und Systemressourcenverkabelung |
| [`smoldot/`](../../../../smoldot/) | Locked Light Client Upstream und Beschreibung seines Ursprungs |
| [`scripts/`](../../../../scripts/) | Plattformaufbau, Abhängigkeitsauswahl, Abnahme und formelle Montage |

## Dokumentation und Lizenz

[SDK-Funktionsbeschreibung](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [Offline-Wallets](https://github.com/crcfrcn/citizenwallet)

Der unabhängige eigene Code übernimmt [MIT](../../../../LICENSE-MIT). Der anwendbare Umfang der Upstream-Apache-, GPL- und Classpath-Ausnahmen ist in [LICENSE](../../../../LICENSE) und [GPL-Text](../../../../LICENSE-GPL-3.0) zu finden.

---

Bei dieser Übersetzung handelt es sich um eine maschinelle Übersetzung; Die Befehle, Pfade und Schnittstellennamen bleiben gleich und die technische Bedeutung unterliegt dem ursprünglichen Text in vereinfachtem Chinesisch. [简体中文](../../../../README.md)
