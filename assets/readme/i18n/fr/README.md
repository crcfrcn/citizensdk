<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="Langue"> <strong>Français</strong></summary>

<p>
<a href="../../../../README.md" lang="zh-CN" hreflang="zh-CN">简体中文</a><br>
<a href="../zh-TW/README.md" lang="zh-TW" hreflang="zh-TW">繁體中文</a><br>
<a href="../en/README.md" lang="en" hreflang="en">English</a><br>
<a href="../es/README.md" lang="es" hreflang="es">Español</a><br>
<a href="../fr/README.md" lang="fr" hreflang="fr">Français ✓</a><br>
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

# CitizenSDK · Progiciel citoyen

**confie la synchronisation en chaîne, les comptes, les signatures, les transactions et la numérisation de codes QR au même ensemble de composants de base, permettant aux applications de se concentrer sur leur propre activité.**

CitizenSDK est un produit d'accès au noyau Rust, public C ABI et Flutter/Dart pour les développeurs d'applications CitizenChain. CitizenApp et d'autres hôtes peuvent combiner des fonctionnalités de base à la demande et réutiliser des protocoles, des comptes et des résultats d'exécution cohérents.

[Capacités et plateformes](#capabilities) · [Méthode d’accès](#integration) · [Cycle de vie de l’instance](#lifecycle) · [Construire et livrer](#build) · [Navigation dans le code source](#source)

L'hôte ![L’hôte appelle le noyau Rust et l’hôte de plateforme correspondant via Dart ou l’interface publique C](overview.svg) via Dart ou l'interface publique C.

<a id="capabilities"></a>

## Quelles capacités sont fournies ?

| Capacité | Objectif |
|---|---|
| Lecture de chaîne et synchronisation | Clients légers, statut, blocages, événements, soldes et informations de confirmation finale |
| Portefeuille et compte | Création de portefeuille, récupération, compte dérivé, nom, compte par défaut et plage de stockage locale |
| signature | Signature d'autorisation locale, demande de signature à froid externe et vérification de la réponse |
| opération | Préparation, soumission, vérification, résultats d'exécution et historique des transactions |
| Code QR | Encodage et analyse de documents, génération et reconnaissance d'images, numérisation, révision des demandes et sessions de signature |
| statut de capacité | Prise en charge de la build, disponibilité des appareils, activation de l'hôte, état de préparation actuel et raisons d'indisponibilité |

Les qualifications commerciales, les positions institutionnelles et l'exécution des transactions sont déterminées par l'accord de chaîne cible ; l'hôte est responsable de la description de l'entreprise, de la page et de la confirmation de l'utilisateur. La possibilité de scanner le code lui-même ne confère aucun privilège institutionnel ou de vote.

| Livraison de la plateforme | Hôte ciblé |
|---|---|
| Android | Applications mobiles Android et ponts natifs correspondants |
| Apple | iOS et macOS, utilisant les composants Apple natifs tels que livrés |
| Windows | Hébergement Windows natif et Flutter |
| LinuxARM | Linux ARM64 natif et hôte Flutter |

Actuellement, le plugin Linux est limité à ARM64. Le support national est déterminé par la spécification complète de la chaîne incluse dans le package et par le statut de vérification réel. On ne peut pas considérer que tous les réseaux sont disponibles sur la seule base de la liste des pays.

<a id="integration"></a>

## Comment accéder

### 1. Obtenez la version complète et identique du package de plateforme

Sélectionnez le SDK complet de la plate-forme correspondante sur la page de version officielle de [Page officielle de la sortie](https://github.com/crcfrcn/citizensdk/releases), et vérifiez la liste de livraison, le résumé et la version du code source. Le package complet comprend également des interfaces publiques, des hôtes de plate-forme, des bibliothèques natives, des protocoles et des ressources de régulation de chaîne ; une seule bibliothèque Rust ne suffit pas pour remplacer l’ensemble du package de la plateforme.

Le développement du code source utilise cet entrepôt et la source partagée `citizenchain/` de même niveau. Lorsque vous utilisez directement la récupération de développement, vous devez également préparer des produits de build natifs qui correspondent à la version de l'interface.

### 2. Flutter fait référence au répertoire de livraison

Placez le répertoire contenant `pubspec.yaml` dans le SDK complet dans `vendor/citizensdk/` du projet hôte, et déclarez dans l'hôte `pubspec.yaml` :

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

Exécutez ensuite `flutter pub get` dans le projet hôte. Les ressources indigènes doivent provenir du même ensemble de livraisons ; Les incompatibilités de ressources, d’ABI et d’interface doivent être traitées comme des erreurs entrantes.

### 3. Ouvrez l'instance en fonction des besoins réels

Vous trouverez ci-dessous un exemple minimal de cycle de vie d'un module QR sous l'interface Dart actuelle. Il nécessite un environnement Flutter qui a intégré le SDK natif complet et ne démarre pas la synchronisation du portefeuille et de la chaîne :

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

Voir [`CitizenSdkModules`](../../../../lib/models/capability.dart) pour le jeu de bits du module. Dans le scénario chaîne et portefeuille, `CitizenSdk.prepareNetwork('CN', modules: ...)` est d'abord utilisé pour vérifier le réseau sélectionné, puis `CitizenSdk.open` est fourni avec le module et le réseau correspondant, et le stockage isolé et l'autorisation de périphérique sont préparés en fonction de l'interface. Les dépendances des modules sont vérifiées par le noyau et toute combinaison de bits ne peut être considérée comme valide.

L'accès C/C++ commence par [`include/citizensdk.h`](../../../../include/citizensdk.h), les types associés et les en-têtes QR, et suit l'ABI, les tampons, les rappels, les résultats de requête et les contrats de libération de ressources ; ne devinez pas manuellement les liaisons Dart ou les signatures de fonctions C.

<a id="lifecycle"></a>

## Gérer les instances, les statuts et les ressources

![Sélectionnez les processus pour la livraison de la plateforme, activation des modules, ouverture d’instances, gestion des capacités et événements, et fermeture des ressources](workflow.svg)

Une instance contient ses propres descripteurs principaux, requêtes et ressources de plateforme réelles. Si nécessaire, attendez `close()` et terminez les travaux liés à l'abonnement, à la numérisation, à la signature et à la transaction conformément à l'interface publique.

- La configuration du pays détermine les étendues du réseau, du portefeuille et du stockage ; plusieurs instances nationales restent indépendantes.
- L'état de capacité inclut `supported`, `available`, `enabled`, `ready` et les raisons ; la page doit être ouverte pour être utilisée en fonction de l'état de préparation réel.
- La diffusion, l'inclusion, la confirmation finale et le succès de l'exécution sont traités séparément. L’échec et la déconnexion ne peuvent être déguisés en succès ou en données vides.
- Les comptes chauds utilisent les capacités d'autorisation et de protection de l'appareil réel ; les signatures froides externes sont examinées et confirmées par l'utilisateur dans un portefeuille indépendant.

<a id="build"></a>

## Construire et vérifier à partir de la source

Les outils et les versions de dépendances natives sont soumis à [`scripts/config.mjs`](../../../../scripts/config.mjs) ; Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2` sont désormais déclarés et les capacités NDK, CMake, du compilateur et de sécurité du système sont préparées en fonction de la plate-forme.

Les dépendances partagées du code source sont situées au même niveau `citizenchain/`, y compris les règles de chaîne, les protocoles de code QR et les noyaux de signature. Fichier de verrouillage corrigé CC58 avec d'autres dépendances ; les en-têtes publics et les liaisons Dart générées doivent être cohérents.

L'entrée de compilation native déclarée par cette machine :

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

Sélectionnez une plateforme à la fois ; le script natif s'appuie sur son répertoire d'outils déclaré pour générer le projet de sortie complet. Les packages Windows, LinuxARM et les plates-formes officielles sont construits, acceptés, assemblés et livrés selon [Flux de travail pour chaque plateforme](../../../../.github/workflows/) et [`scripts/automation.mjs`](../../../../scripts/automation.mjs).

L'entrée de retour principale peut commencer à partir de `cargo test --locked` ; l'accès complet à la plate-forme doit également vérifier la consommation publique C ABI, l'hôte natif, la liaison Dart et Flutter. Réussir le test de base ne signifie pas que toutes les plates-formes ou appareils réels ont été acceptés.

<a id="source"></a>

## Navigation dans le code source

| chemin | Responsabilités |
|---|---|
| [`core/src/`](../../../../core/src/) | Le seul cœur de métier Rust, ses capacités, ses chaînes, ses comptes, ses transactions et son ABI public |
| [`core/cpp/`](../../../../core/cpp/) | Numérisation d'images et package de pontage Dart |
| [`include/`](../../../../include/) | Fichiers d'en-tête C publics et contrats de type |
| [`lib/`](../../../../lib/) | Interface Dart, modèle, liaison native et régression de consommation |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Hôtes de plateformes Android et Apple |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | Câblage de l'hôte de bureau et des ressources système |
| [`smoldot/`](../../../../smoldot/) | Client léger verrouillé en amont et description de son origine |
| [`scripts/`](../../../../scripts/) | Construction de la plateforme, sélection des dépendances, acceptation et assemblage formel |

## Documentation et licence

[Description de la fonctionnalité SDK](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [Portefeuilles hors ligne](https://github.com/crcfrcn/citizenwallet)

Le propre code indépendant adopte [MIT](../../../../LICENSE-MIT). La portée applicable des exceptions Apache, GPL et Classpath en amont se trouve dans le texte [LICENSE](../../../../LICENSE) et [Texte GPL](../../../../LICENSE-GPL-3.0).

---

Cette traduction est une traduction automatique ; les commandes, chemins et noms d'interface restent les mêmes et la signification technique est soumise au texte original en chinois simplifié. [简体中文](../../../../README.md)
