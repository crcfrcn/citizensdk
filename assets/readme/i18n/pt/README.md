<!-- readme-language-menu:start -->
<div align="right">
<details>
<summary><img src="../../language.svg" width="18" height="18" alt="Idioma"> <strong>Português</strong></summary>

<p>
<a href="../../../../README.md" lang="zh-CN" hreflang="zh-CN">简体中文</a><br>
<a href="../zh-TW/README.md" lang="zh-TW" hreflang="zh-TW">繁體中文</a><br>
<a href="../en/README.md" lang="en" hreflang="en">English</a><br>
<a href="../es/README.md" lang="es" hreflang="es">Español</a><br>
<a href="../fr/README.md" lang="fr" hreflang="fr">Français</a><br>
<a href="../de/README.md" lang="de" hreflang="de">Deutsch</a><br>
<a href="../it/README.md" lang="it" hreflang="it">Italiano</a><br>
<a href="../pt/README.md" lang="pt" hreflang="pt">Português ✓</a><br>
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

# CitizenSDK · Pacote de software Citizen

**transfere sincronização de cadeia, contas, assinaturas, transações e leitura de código QR para o mesmo conjunto de componentes básicos, permitindo que os aplicativos se concentrem em seus próprios negócios.**

CitizenSDK é um produto de acesso C ABI público e Flutter / Dart de núcleo Rust para desenvolvedores de aplicativos CitizenChain. CitizenApp e outros hosts podem combinar recursos básicos sob demanda e reutilizar protocolos, contas e resultados de execução consistentes.

[Capacidades e plataformas](#capabilities) · [Método de acesso](#integration) · [Ciclo de vida da instância](#lifecycle) · [Construir e entregar](#build) · Navegação de código fonte [Navegação do código-fonte](#source)

O host ![O host chama o kernel Rust e o host correspondente da plataforma via Dart ou a interface pública C](overview.svg) por meio do Dart ou da interface C pública.

<a id="capabilities"></a>

## Quais recursos são fornecidos?

| Habilidade | Objetivo |
|---|---|
| Leitura e sincronização de cadeia | Clientes leves, status, bloqueios, eventos, saldos e informações finais de confirmação |
| Carteira e conta | Criação de carteira, recuperação, conta derivada, nome, conta padrão e intervalo de armazenamento local |
| assinatura | Assinatura de autorização local, solicitação de assinatura fria externa e verificação de resposta |
| transação | Preparação, envio, verificação, resultados de execução e histórico de transações |
| Código QR | Codificação e análise de documentos, geração e reconhecimento de imagens, digitalização, solicitação de revisão e sessões de assinatura |
| status de habilidade | Suporte de compilação, disponibilidade de dispositivos, ativação de host, prontidão atual e motivos de indisponibilidade |

As qualificações empresariais, posições institucionais e execução de transações são determinadas pelo acordo da cadeia-alvo; o anfitrião é responsável pela descrição do negócio, página e confirmação do usuário. A capacidade de digitalizar o código em si não confere privilégios institucionais ou de voto.

| Entrega de plataforma | Host direcionado |
|---|---|
| Android | Aplicativos móveis Android e pontes nativas correspondentes |
| Apple | iOS e macOS, usando componentes nativos da Apple conforme entregues |
| Windows | Hospedagem nativa do Windows e Flutter |
| LinuxARM | Linux ARM64 nativo e host Flutter |

Atualmente o plugin Linux está limitado ao ARM64. O suporte do país é determinado pela especificação completa da cadeia incluída no pacote e pelo status real de verificação. Não se pode considerar que todas as redes estejam disponíveis apenas com base na lista de países.

<a id="integration"></a>

## Como acessar

### 1. Obtenha a mesma versão completa do pacote da plataforma

Selecione o SDK completo da plataforma correspondente na página de lançamento oficial [Página oficial de lançamento](https://github.com/crcfrcn/citizensdk/releases) e verifique a lista de entrega, resumo e versão do código-fonte. O pacote completo também inclui interfaces públicas, hosts de plataforma, bibliotecas nativas, protocolos e recursos de regulação de cadeia; uma única biblioteca Rust não é suficiente para substituir todo o pacote da plataforma.

O desenvolvimento do código-fonte usa este warehouse e a fonte compartilhada `citizenchain/` de mesmo nível. Ao usar o checkout de desenvolvimento diretamente, você também precisa preparar produtos de construção nativos que correspondam à versão da interface.

### 2. Flutter faz referência ao diretório de entrega

Coloque o diretório que contém `pubspec.yaml` no SDK completo em `vendor/citizensdk/` do projeto host e declare no host `pubspec.yaml`:

```yaml
dependencies:
  citizen_sdk:
    path: vendor/citizensdk
```

Em seguida, execute `flutter pub get` no projeto host. Os recursos nativos devem provir do mesmo conjunto de entregas; incompatibilidades de recursos, ABI e interface devem ser tratadas como erros de entrada.

### 3. Abra a instância de acordo com as necessidades reais

Abaixo está um exemplo mínimo de ciclo de vida do módulo QR na interface atual do Dart. Requer um ambiente Flutter que tenha integrado o SDK nativo completo e não inicie a sincronização de carteira e cadeia:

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

Consulte [`CitizenSdkModules`](../../../../lib/models/capability.dart) para obter o conjunto de bits do módulo. No cenário de cadeia e carteira, `CitizenSdk.prepareNetwork('CN', modules: ...)` é usado primeiro para verificar a rede selecionada e, em seguida, `CitizenSdk.open` é fornecido com o módulo e a rede correspondentes, e o armazenamento isolado e a autorização do dispositivo são preparados de acordo com a interface. As dependências do módulo são verificadas pelo núcleo e qualquer combinação de bits não pode ser considerada válida.

O acesso C/C++ começa com [`include/citizensdk.h`](../../../../include/citizensdk.h), tipos relacionados e cabeçalhos QR e segue a ABI, buffers, retornos de chamada, resultados de solicitação e contratos de liberação de recursos; não adivinhe manualmente as ligações do Dart ou assinaturas de funções C.

<a id="lifecycle"></a>

## Gerencie instâncias, status e recursos

![Selecione processos para entrega na plataforma, habilitando módulos, abrindo instâncias, gerenciando capacidades e eventos e desligando recursos](workflow.svg)

Uma instância contém seus próprios identificadores principais, solicitações e recursos reais da plataforma. Quando necessário, aguarde `close()` e encerre a assinatura, digitalização, sessão de assinatura e trabalho relacionado à transação de acordo com a interface pública.

- A configuração do país determina os escopos de rede, carteira e armazenamento; instâncias de vários países permanecem independentes.
- O status de capacidade inclui `supported`, `available`, `enabled`, `ready` e motivos; a página deve ser aberta para operação de acordo com o status real de prontidão.
- A transmissão, a inclusão, a confirmação final e o sucesso da execução são tratados separadamente. A falha e a desconexão não podem ser disfarçadas como sucesso ou dados vazios.
- As contas quentes usam os recursos de autorização e proteção do dispositivo real; assinaturas frias externas são revisadas e confirmadas pelo usuário em uma carteira independente.

<a id="build"></a>

## Crie e verifique a partir da fonte

Ferramentas e versões de dependência nativa estão sujeitas a [`scripts/config.mjs`](../../../../scripts/config.mjs); Node.js `25.2.1`, Rust `1.97.1`, Flutter `3.47.2` agora são declarados, e NDK, CMake, compilador e recursos de segurança do sistema são preparados de acordo com a plataforma.

As dependências compartilhadas do código-fonte estão localizadas no mesmo nível `citizenchain/`, incluindo regras de cadeia, protocolos de código QR e núcleos de assinatura. Arquivo de bloqueio CC58 corrigido com outras dependências; cabeçalhos públicos e vinculações Dart geradas devem ser consistentes.

A entrada de compilação nativa declarada por esta máquina:

```sh
node scripts/build.mjs native Android
node scripts/build.mjs native Apple
```

Selecione uma plataforma por vez; o script nativo depende de seu diretório de ferramentas declarado para gerar o projeto de saída completo. Windows, LinuxARM e pacotes de plataformas oficiais são construídos, aceitos, montados e entregues de acordo com [Fluxos de trabalho para cada plataforma](../../../../.github/workflows/) e [`scripts/automation.mjs`](../../../../scripts/automation.mjs).

A entrada de retorno principal pode começar em `cargo test --locked`; o acesso completo à plataforma também deve verificar o C ABI público, host nativo, ligação Dart e consumo de Flutter. Passar no teste principal não significa que todas as plataformas ou dispositivos reais foram aceitos.

<a id="source"></a>

## Navegação do código-fonte

| caminho | Responsabilidades |
|---|---|
| [`core/src/`](../../../../core/src/) | O único núcleo de negócios Rust, capacidades, cadeias, contas, transações e ABI pública |
| [`core/cpp/`](../../../../core/cpp/) | Pacote de digitalização de imagens e ponte Dart |
| [`include/`](../../../../include/) | Arquivos de cabeçalho C públicos e contratos de tipo |
| [`lib/`](../../../../lib/) | Interface Dart, modelo, ligação nativa e regressão de consumo |
| [`android/`](../../../../android/)、[`darwin/`](../../../../darwin/) | Anfitriões da plataforma Android e Apple |
| [`windows/`](../../../../windows/)、[`linux/`](../../../../linux/) | Host de desktop e fiação de recursos do sistema |
| [`smoldot/`](../../../../smoldot/) | Upstream do cliente light bloqueado e descrição de sua origem |
| [`scripts/`](../../../../scripts/) | Construção de plataforma, seleção de dependências, aceitação e montagem formal |

## Documentação e Licença

Descrição da função [Descrição do recurso do SDK](../../../../CitizenSDK.md) · [CitizenChain](https://github.com/crcfrcn/citizenchain) · [CitizenApp](https://github.com/crcfrcn/citizenapp) · [Carteiras offline](https://github.com/crcfrcn/citizenwallet)

O código próprio independente adota [MIT](../../../../LICENSE-MIT). O escopo aplicável das exceções upstream Apache, GPL e Classpath é encontrado no texto [LICENSE](../../../../LICENSE) e [Texto GPL](../../../../LICENSE-GPL-3.0).

---

Esta tradução é uma tradução automática; os comandos, caminhos e nomes de interface permanecem os mesmos e o significado técnico está sujeito ao texto original em chinês simplificado. [简体中文](../../../../README.md)
