<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="Idioma"> <strong>Español</strong></summary>

<p>
<a href="../../../../README.md" lang="zh-CN" hreflang="zh-CN">简体中文</a><br>
<a href="../zh-TW/README.md" lang="zh-TW" hreflang="zh-TW">繁體中文</a><br>
<a href="../en/README.md" lang="en" hreflang="en">English</a><br>
<a href="../es/README.md" lang="es" hreflang="es">Español ✓</a><br>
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

# CitizenSDK · Paquete de software ciudadano

**transfiere la sincronización de cadenas, cuentas, firmas, transacciones y escaneo de códigos QR al mismo conjunto de componentes básicos, lo que permite que las aplicaciones se centren en su propio negocio.**

CitizenSDK es un producto de acceso a Flutter/Dart, C ABI público y núcleo Rust para desarrolladores de aplicaciones CitizenChain. CitizenApp y otros hosts pueden combinar capacidades básicas bajo demanda y reutilizar protocolos, cuentas y resultados de ejecución consistentes.

[Capacidades y plataformas](#capabilities) · [Método de acceso](#integration) · [Ciclo de vida de la instancia](#lifecycle) · [Construye y entrega](#build) · Fuente [Navegación del código fuente](#source)

El host ![El host llama al kernel de Rust y al host de plataforma correspondiente a través de Dart o de la interfaz pública C](overview.svg) a través de Dart o la interfaz pública C.

<a id="capabilities"></a>

## ¿Qué capacidades se proporcionan?

| Habilidad | Propósito |
|---|---|
| Lectura y sincronización en cadena. | Clientes ligeros, estados, bloqueos, eventos, saldos e información de confirmación final |
| Cartera y cuenta | Creación y recuperación de billetera, cuenta derivada, nombre, cuenta predeterminada y rango de almacenamiento local |
| firma | Firma de autorización local, solicitud de firma fría externa y verificación de respuesta |
| transacción | Preparación, envío, verificación, resultados de ejecución e historial de transacciones. |
| código qr | Codificación y análisis de documentos, generación y reconocimiento de imágenes, escaneo, revisión de solicitudes y sesiones de firma. |
| estado de habilidad | Soporte de compilación, disponibilidad del dispositivo, habilitación del host, preparación actual y motivos de indisponibilidad |

Las calificaciones comerciales, los puestos institucionales y la ejecución de transacciones están determinados por el acuerdo de la cadena objetivo; el anfitrión es responsable de la descripción del negocio, la página y la confirmación del usuario. La capacidad de escanear el código en sí no confiere privilegios institucionales o de voto.

| Entrega de plataforma | Anfitrión objetivo |
|---|---|
| Android | Aplicaciones móviles de Android y puentes nativos correspondientes. |
| Apple | iOS y macOS, utilizando componentes nativos de Apple tal como se entregan |
| Windows | Alojamiento nativo de Windows y Flutter |
| LinuxARM | Host Linux ARM64 nativo y Flutter |

Actualmente, el complemento de Linux está limitado a ARM64. El soporte del país está determinado por la especificación completa de la cadena incluida con el paquete y el estado de verificación real. No se puede considerar que todas las redes estén disponibles basándose únicamente en la lista de países.

<a id="integration"></a>

## Como acceder

### 1. Obtenga la misma versión completa del paquete de la plataforma.

Seleccione el SDK completo de la plataforma correspondiente en la página de lanzamiento oficial [Página oficial de lanzamiento](https://github.com/crcfrcn/citizensdk/releases) y consulte la lista de entrega, el resumen y la versión del código fuente. El paquete completo también incluye interfaces públicas, hosts de plataforma, bibliotecas nativas, protocolos y recursos de regulación de cadena; una sola biblioteca Rust no es suficiente para reemplazar todo el paquete de la plataforma.

El desarrollo del código fuente utiliza este almacén y el código fuente compartido del mismo nivel `citizenchain/`. Cuando utilice el pago de desarrollo directamente, también debe preparar productos de compilación nativos que coincidan con la versión de la interfaz.

### 2. Flutter hace referencia al directorio de entrega

Coloque el directorio que contiene `pubspec.yaml` en el SDK completo en `vendor/citizensdk/` del proyecto host y declare en el host `pubspec.yaml`:

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

Luego ejecute `flutter pub get` en el proyecto host. Los recursos nativos deben provenir del mismo conjunto de entregas; Las discrepancias de recursos, ABI e interfaz deben manejarse como errores entrantes.

### 3. Abra la instancia según las necesidades reales.

A continuación se muestra un ejemplo mínimo del ciclo de vida del módulo QR en la interfaz actual de Dart. Requiere un entorno Flutter que haya integrado el SDK nativo completo y no inicie la sincronización de billetera y cadena:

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

Consulte [`CitizenSdkModules`](../../../../lib/models/capability.dart) para conocer el conjunto de bits del módulo. En el escenario de cadena y billetera, primero se usa `CitizenSdk.prepareNetwork('CN', modules: ...)` para verificar la red seleccionada, luego se proporciona a `CitizenSdk.open` el módulo y la red coincidentes, y se prepara el almacenamiento aislado y la autorización del dispositivo de acuerdo con la interfaz. Las dependencias de los módulos son verificadas por el núcleo y no se puede asumir que ninguna combinación de bits sea válida.

El acceso a C/C++ comienza con [`include/citizensdk.h`](../../../../include/citizensdk.h), tipos relacionados y encabezados QR, y sigue la ABI, los buffers, las devoluciones de llamadas, los resultados de las solicitudes y los contratos de liberación de recursos; no adivine manualmente las vinculaciones de Dart o las firmas de funciones C.

<a id="lifecycle"></a>

## Gestionar instancias, estados y recursos.

![Seleccionar procesos para la entrega de plataforma, habilitar módulos, abrir instancias, gestionar capacidades y eventos, y apagar recursos](workflow.svg)

Una instancia tiene sus propios identificadores principales, solicitudes y recursos reales de la plataforma. Cuando sea necesario, espere a `close()` y finalice la suscripción, el escaneo, la sesión de firma y el trabajo relacionado con las transacciones de acuerdo con la interfaz pública.

- La configuración del país determina los alcances de la red, la billetera y el almacenamiento; Las instancias de varios países siguen siendo independientes.
- El estado de capacidad incluye `supported`, `available`, `enabled`, `ready` y motivos; la página debe abrirse para funcionar de acuerdo con el estado listo real.
- La transmisión, la inclusión, la confirmación final y el éxito de la ejecución se manejan por separado. El fracaso y la desconexión no pueden disfrazarse de éxito o de datos vacíos.
- Las cuentas activas utilizan las capacidades de autorización y protección del dispositivo real; Las firmas frías externas son revisadas y confirmadas por el usuario en una billetera independiente.

<a id="build"></a>

## Construir y verificar desde la fuente

Las herramientas y las versiones de dependencias nativas están sujetas a [`scripts/config.mjs`](../../../../scripts/config.mjs); Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2` ahora están declarados y las capacidades de seguridad del sistema, NDK, CMake y compilador están preparadas de acuerdo con la plataforma.

Las dependencias compartidas del código fuente se encuentran en el mismo nivel `citizenchain/`, incluidas las reglas de la cadena, los protocolos de códigos QR y los núcleos de firma. Archivo de bloqueo arreglado CC58 con otras dependencias; Los encabezados públicos y los enlaces de Dart generados deben ser coherentes.

La entrada de compilación nativa declarada por esta máquina:

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

Seleccione una plataforma a la vez; el script nativo se basa en su directorio de herramientas declarado para generar el proyecto de salida completo. Windows, LinuxARM y los paquetes de plataforma oficiales se crean, aceptan, ensamblan y entregan de acuerdo con [Flujos de trabajo para cada plataforma](../../../../.github/workflows/) y [`scripts/automation.mjs`](../../../../scripts/automation.mjs).

La entrada de devolución principal puede comenzar desde `cargo test --locked`; El acceso completo a la plataforma también debe verificar la C ABI pública, el host nativo, el enlace de Dart y el consumo de Flutter. Pasar la prueba básica no significa que se hayan aceptado todas las plataformas o dispositivos reales.

<a id="source"></a>

## Navegación del código fuente

| camino | Responsabilidades |
|---|---|
| [`core/src/`](../../../../core/src/) | El único núcleo de negocio, capacidades, cadenas, cuentas, transacciones y ABI pública de Rust |
| [`core/cpp/`](../../../../core/cpp/) | Paquete de escaneo de imágenes y puente Dart |
| [`include/`](../../../../include/) | Archivos de encabezado públicos C y contratos de tipo |
| [`lib/`](../../../../lib/) | Interfaz Dart, modelo, enlace nativo y regresión de consumo. |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Hosts de plataformas Android y Apple |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | Cableado de recursos del sistema y host de escritorio |
| [`smoldot/`](../../../../smoldot/) | Cliente ligero bloqueado aguas arriba y descripción de su origen. |
| [`scripts/`](../../../../scripts/) | Construcción de plataforma, selección de dependencias, aceptación y montaje formal. |

## Documentación y Licencia

[Descripción de la funcionalidad del SDK](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [Billeteras offline](https://github.com/crcfrcn/citizenwallet)

El código propio independiente adopta [MIT](../../../../LICENSE-MIT). El alcance aplicable de las excepciones de Apache, GPL y Classpath ascendentes se encuentra en el texto [LICENSE](../../../../LICENSE) y [Texto GPL](../../../../LICENSE-GPL-3.0).

---

Esta traducción es una traducción automática; los comandos, rutas y nombres de interfaces siguen siendo los mismos y el significado técnico está sujeto al texto original en chino simplificado. [简体中文](../../../../README.md)
