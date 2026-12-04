<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="Lingua"> <strong>Italiano</strong></summary>

<p>
<a href="../../../../README.md" lang="zh-CN" hreflang="zh-CN">简体中文</a><br>
<a href="../zh-TW/README.md" lang="zh-TW" hreflang="zh-TW">繁體中文</a><br>
<a href="../en/README.md" lang="en" hreflang="en">English</a><br>
<a href="../es/README.md" lang="es" hreflang="es">Español</a><br>
<a href="../fr/README.md" lang="fr" hreflang="fr">Français</a><br>
<a href="../de/README.md" lang="de" hreflang="de">Deutsch</a><br>
<a href="../it/README.md" lang="it" hreflang="it">Italiano ✓</a><br>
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

# CitizenSDK · Pacchetto software Citizen

**trasferisce la sincronizzazione della catena, gli account, le firme, le transazioni e la scansione dei codici QR allo stesso set di componenti di base, consentendo alle applicazioni di concentrarsi sulla propria attività.**

CitizenSDK è un prodotto di accesso Rust core, C ABI pubblico e Flutter/Dart per gli sviluppatori di applicazioni CitizenChain. CitizenApp e altri host possono combinare funzionalità di base su richiesta e riutilizzare protocolli, account e risultati di esecuzione coerenti.

[Capacità e piattaforme](#capabilities) · [Metodo di accesso](#integration) · [Ciclo di vita dell'istanza](#lifecycle) · [Costruisci e consegna](#build) · [Navigazione del codice sorgente](#source)

L'host ![L'host chiama il kernel Rust e l'host della piattaforma corrispondente tramite Dart o l'interfaccia C pubblica](overview.svg) tramite Dart o l'interfaccia C pubblica.

<a id="capabilities"></a>

## Quali funzionalità sono fornite?

| Abilità | Scopo |
|---|---|
| Lettura e sincronizzazione di catene | Light client, stati, blocchi, eventi, saldi e informazioni di conferma finale |
| Portafoglio e conto | Creazione del portafoglio, ripristino, account derivato, nome, account predefinito e intervallo di archiviazione locale |
| firma | Firma di autorizzazione locale, richiesta di firma fredda esterna e verifica della risposta |
| transazione | Preparazione, invio, verifica, risultati dell'esecuzione e cronologia delle transazioni |
| Codice QR | Codifica e analisi dei documenti, generazione e riconoscimento di immagini, scansione, sessioni di revisione e firma delle richieste |
| stato di abilità | Supporto per la creazione, disponibilità del dispositivo, abilitazione dell'host, disponibilità attuale e motivi di indisponibilità |

Le qualifiche aziendali, le posizioni istituzionali e l'esecuzione delle transazioni sono determinate dall'accordo sulla catena target; l'host è responsabile della descrizione dell'attività, della pagina e della conferma dell'utente. La possibilità di scansionare il codice in sé non conferisce privilegi istituzionali o di voto.

| Consegna della piattaforma | Ospite mirato |
|---|---|
| Android | Applicazioni mobili Android e corrispondenti bridge nativi |
| Apple | iOS e macOS, utilizzando i componenti Apple nativi così come consegnati |
| Windows | Hosting nativo di Windows e Flutter |
| LinuxARM | Linux ARM64 nativo e host Flutter |

Attualmente il plugin Linux è limitato a ARM64. Il supporto nazionale è determinato dalle specifiche della catena completa incluse nel pacchetto e dallo stato di verifica effettivo. Non si può ritenere che tutte le reti siano disponibili solo sulla base dell'elenco dei paesi.

<a id="integration"></a>

## Come accedere

### 1. Ottieni la stessa versione completa del pacchetto della piattaforma

Seleziona l'SDK completo della piattaforma corrispondente dalla pagina di rilascio ufficiale [Pagina ufficiale di rilascio](https://github.com/crcfrcn/citizensdk/releases) e controlla l'elenco di consegna, il riepilogo e la versione del codice sorgente. Il pacchetto completo include anche interfacce pubbliche, host di piattaforme, librerie native, protocolli e risorse di regolamentazione della catena; una singola libreria Rust non è sufficiente per sostituire l'intero pacchetto della piattaforma.

Lo sviluppo del codice sorgente utilizza questo magazzino e lo stesso livello di origine condivisa `citizenchain/`. Quando utilizzi direttamente il checkout di sviluppo, devi anche preparare prodotti di build nativi che corrispondano alla versione dell'interfaccia.

### 2. Flutter fa riferimento alla directory di consegna

Posiziona la directory contenente `pubspec.yaml` nell'SDK completo in `vendor/citizensdk/` del progetto host e dichiara nell'host `pubspec.yaml`:

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

Quindi eseguire `flutter pub get` nel progetto host. Le risorse native devono provenire dallo stesso insieme di consegne; le mancate corrispondenze di risorse, ABI e interfaccia devono essere gestite come errori in entrata.

### 3. Apri l'istanza in base alle effettive esigenze

Di seguito è riportato un esempio minimo del ciclo di vita del modulo QR nell'attuale interfaccia Dart. Richiede un ambiente Flutter che abbia integrato l'SDK nativo completo e non avvii la sincronizzazione del portafoglio e della catena:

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

Vedere [`CitizenSdkModules`](../../../../lib/models/capability.dart) per il set di bit del modulo. Nello scenario catena e portafoglio, `CitizenSdk.prepareNetwork('CN', modules: ...)` viene prima utilizzato per verificare la rete selezionata, quindi a `CitizenSdk.open` vengono forniti il ​​modulo e la rete corrispondenti e l'archiviazione isolata e l'autorizzazione del dispositivo vengono preparate in base all'interfaccia. Le dipendenze dei moduli vengono verificate dal core e non si può presumere che qualsiasi combinazione di bit sia valida.

L'accesso C/C++ inizia con [`include/citizensdk.h`](../../../../include/citizensdk.h), tipi correlati e intestazioni QR e segue ABI, buffer, callback, risultati delle richieste e contratti di rilascio delle risorse; non indovinare manualmente i collegamenti Dart o le firme delle funzioni C.

<a id="lifecycle"></a>

## Gestisci istanze, stato e risorse

![Seleziona i processi per la consegna della piattaforma, abilitando moduli, aprendo istanza, gestendo capacità ed eventi e spegnendo risorse](workflow.svg)

Un'istanza contiene i propri handle, richieste e risorse effettive della piattaforma principali. Se necessario, attendere `close()` e terminare l'abbonamento, la scansione, la sessione di firma e il lavoro correlato alle transazioni in base all'interfaccia pubblica.

- La configurazione del paese determina gli ambiti di rete, portafoglio e archiviazione; più istanze nazionali rimangono indipendenti.
- Lo stato di capacità include `supported`, `available`, `enabled`, `ready` e i motivi; la pagina dovrebbe essere aperta per il funzionamento in base allo stato effettivo di pronto.
- La trasmissione, l'inclusione, la conferma finale e il successo dell'esecuzione vengono gestiti separatamente. Il fallimento e la disconnessione non possono essere mascherati da successo o dati vuoti.
- Gli hot account utilizzano le funzionalità di autorizzazione e protezione del dispositivo reale; le firme fredde esterne vengono esaminate e confermate dall'utente in un portafoglio indipendente.

<a id="build"></a>

## Costruisci e verifica dalla fonte

Gli strumenti e le versioni delle dipendenze native sono soggetti a [`scripts/config.mjs`](../../../../scripts/config.mjs); Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2` sono ora dichiarati e le funzionalità di NDK, CMake, compilatore e sicurezza del sistema sono preparate in base alla piattaforma.

Le dipendenze condivise del codice sorgente si trovano allo stesso livello `citizenchain/`, comprese le regole della catena, i protocolli del codice QR e i core di firma. Blocca il file risolto CC58 con altre dipendenze; le intestazioni pubbliche e le associazioni Dart generate devono essere coerenti.

La voce di compilazione nativa dichiarata da questa macchina:

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

Seleziona una piattaforma alla volta; lo script nativo si basa sulla directory degli strumenti dichiarata per generare il progetto di output completo. I pacchetti Windows, LinuxARM e la piattaforma ufficiale sono creati, accettati, assemblati e distribuiti in base al [Flussi di lavoro per ciascuna piattaforma](../../../../.github/workflows/) e [`scripts/automation.mjs`](../../../../scripts/automation.mjs).

La voce di reso principale può iniziare da `cargo test --locked`; l'accesso completo alla piattaforma deve inoltre verificare l'ABI C pubblico, l'host nativo, l'associazione Dart e il consumo di Flutter. Superare il test principale non significa che tutte le piattaforme o i dispositivi reali siano stati accettati.

<a id="source"></a>

## Navigazione del codice sorgente

| percorso | Responsabilità |
|---|---|
| [`core/src/`](../../../../core/src/) | L'unico core aziendale, capacità, catene, conti, transazioni e ABI pubblici di Rust |
| [`core/cpp/`](../../../../core/cpp/) | Pacchetto di scansione delle immagini e bridging Dart |
| [`include/`](../../../../include/) | File di intestazione C pubblici e contratti di tipo |
| [`lib/`](../../../../lib/) | Interfaccia Dart, modello, associazione nativa e regressione dei consumi |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Host della piattaforma Android e Apple |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | Cablaggio dell'host desktop e delle risorse di sistema |
| [`smoldot/`](../../../../smoldot/) | Light client bloccato a monte e descrizione della sua origine |
| [`scripts/`](../../../../scripts/) | Costruzione della piattaforma, selezione delle dipendenze, accettazione e assemblaggio formale |

## Documentazione e licenza

[Descrizione della funzionalità SDK](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [Wallet offline](https://github.com/crcfrcn/citizenwallet)

Il proprio codice indipendente adotta [MIT](../../../../LICENSE-MIT). L'ambito applicabile delle eccezioni Apache, GPL e Classpath upstream si trova nel testo [LICENSE](../../../../LICENSE) e [Testo GPL](../../../../LICENSE-GPL-3.0).

---

Questa traduzione è un traduttore automatico; i comandi, i percorsi e i nomi delle interfacce rimangono gli stessi e il significato tecnico è soggetto al testo originale in cinese semplificato. [简体中文](../../../../README.md)
