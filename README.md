# 公民 SDK

公民 SDK 为 Android、iOS、macOS、Windows 和 Linux ARM64 提供五个独立的原生发行版。工作流按平台计算版本、验收和发布。iOS 与 macOS 从同一个 Apple 源码目录构建。

| 平台 | 交付物 | 入口 |
|---|---|---|
| Android ARM64 | AAR、POM、证书验证器依赖 | Kotlin `CitizenSdk` |
| iOS ARM64 | XCFramework，包含真机和模拟器 | Swift `CitizenSdk` |
| macOS ARM64 | XCFramework | Swift `CitizenSdk` |
| Windows x64 | DLL、导入库和 `sdk.h` | C ABI |
| Linux ARM64 | SO 和 `sdk.h` | C ABI |

五端使用 `core/` 的同一份 Cargo 清单和锁编译 Rust Core。链规、CC58、签名库、二维码协议和 ZXing 按各自正式依赖引用。

| 源码 | 功能 |
|---|---|
| `core/lib.rs` | 共用 Rust 入口。直接使用固定版 smoldot 进行同步和验证，并处理实例、结果和事件。 |
| `core/wallet.rs` | 创建、恢复和管理钱包及账户。 |
| `core/sign.rs` | 签名、验签和签名载荷。 |
| `core/tx.rs` | 交易准备、提交、跟踪和执行结果。 |
| `core/history.rs` | 本地交易历史、查询与分页。 |
| `core/qr.rs` | QR_V1、冷签会话及 ZXing 图像接口。 |
| `core/abi.h` | 五端公共 C ABI 声明。 |
| `desktop/desktop.h`、`desktop/desktop.cc` | Linux 和 Windows 共用的桌面 ABI、宿主生命周期和请求处理。 |
| `apple/apple.swift` | iOS 和 macOS 共用的 Swift SDK。 |
| `apple/ios.swift`、`apple/macos.swift` | UIKit 和 AppKit 的平台接入。 |

系统金库、授权、SQLite 和相机由平台原生入口接入。smoldot 直接使用正式链规中的引导节点。上游源码及原锁保留在 `smoldot/`。

## 构建与验收

将 `citizenchain` 检出到与本仓同级的目录。使用 Rust 1.97.1 运行目标平台的核心回归，例如 `CARGO_TARGET_DIR="$(mktemp -d)" cargo +1.97.1 test --locked --manifest-path core/Cargo.toml --lib`。完整原生包由目标平台的工作流构建。各工作流在对应系统或工具链核验交付物，并生成独立的带摘要发布包。

选择目标平台和架构的正式版，并校验发布包摘要。桌面应用把 `chains/` 目录作为原生宿主配置的链规目录。Linux ARM64 使用系统 SQLite、OpenSSL、TPM2、GLib、GTK 和 GStreamer。Android 将发布包的 `maven/` 配为 Gradle 仓库，依赖 `org.citizen.sdk:citizensdk:<版本>`。Apple 应用直接链接对应平台的 XCFramework。

Windows 工作流默认只构建和验收。指定 `publish: true` 可在验收通过后创建 Windows 正式版。验收检查 x64 DLL、导入库和公开导出，并直接加载 DLL 核对 ABI 版本。离线链生命周期由 Rust 测试覆盖，文件权限、SQLite、金库、凭据和二维码由现有原生合同测试覆盖。真实 TPM 测试保留隔离执行入口，普通验收将该项记为跳过。

[单平台正式发布](https://github.com/crcfrcn/citizensdk/releases) · [许可证](LICENSE)

### 公民付

Android 和 Apple SDK 提供按次、续费签约和终止的类型化准备接口，通过既有交易执行和冷热签完成提交。C ABI 的 `citizensdk_citizenpay` 使用 `{"genesisHash":"0x…","action":{…}}`，三种交易分别使用 `payOnce`、`startRecurring`、`terminate`。金额为本链最小单位的十进制字符串，签约期次 0 为首付款。

使用 `agreement`、`payment`、`recipient` 或 `agreements` 查询已验证最终块状态；`agreements` 续页携带上页返回的最终块锚点和游标。查询返回实际到账结果，签约交易的最终确认另由交易执行接口报告。

平台会员使用 `prepareCitizenAppSubscription`，传入服务端冻结的 `quote` 和所选 `signer`。SDK 在最终块核对钱包余额、CID 绑定与收款机构，然后返回普通交易准备句柄。余额为零时应先充值。

最终查询使用 `citizenAppAgreement(agreementId)`、`citizenAppAuthorization(payerCid, authorizationId)` 和 `citizenAppPayment(agreementId, period)`。首付为第 0 期，补差按授权号查，零补差返回 `Applied`。金额与费用取自回执，结果携带链 ID、创世哈希及查询最终块锚点。
