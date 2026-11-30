//! 定义模块和能力事实，并按实际资源计算能力状态。 / Define the module and capability facts, and calculate the capacity status according to the actual resources.

#![forbid(unsafe_code)]

// 依据模块选择和实际资源探测计算能力支持、就绪状态及失败原因。 / According to the module selection and actual resources to detect the computing capacity support, readiness status and failure reasons.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use crate::error::EngineError;

/// 构建、设备、主机配置和运行时报告的原始事实 对于一个正式的能力。
/// Raw facts reported by the build, device, host configuration, and runtime
/// for one formal capability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CapabilityProbe {
    pub name: CapabilityName,
    pub supported: bool,
    pub available: bool,
    pub enabled: bool,
    pub runtime_ready: bool,
    pub not_ready_reason: Option<CapabilityReason>,
}

/// 单调不断增加的能力修订的进程本地所有者。 / Process-local owner of the monotonically increasing capability revision.
///
/// 绑定不得独立发明修订。 跟踪器比较 完成十个能力语义，并且只有当 语义状态变化。 被拒绝的更新会留下最后一个有效的快照 未被触及的。
/// Bindings must not invent revisions independently. The tracker compares the
/// complete ten-capability semantics and advances exactly once only when that
/// semantic state changes. A rejected update leaves the last valid snapshot
/// untouched.
#[derive(Default)]
pub struct CapabilityTracker {
    current: Option<CapabilitySnapshot>,
}

impl CapabilityTracker {
    pub const fn new() -> Self {
        Self { current: None }
    }

    pub fn current(&self) -> Option<&CapabilitySnapshot> {
        self.current.as_ref()
    }

    pub fn update(
        &mut self,
        probes: Vec<CapabilityProbe>,
    ) -> Result<CapabilitySnapshot, EngineError> {
        let candidate = resolve_capabilities(0, probes)?;
        if let Some(current) = self.current.as_ref() {
            if current.statuses() == candidate.statuses() {
                return Ok(current.clone());
            }
        }
        let revision = match self.current.as_ref() {
            Some(current) => current.revision().checked_add(1).ok_or_else(|| {
                EngineError::CapabilityUnavailable(
                    "capability revision overflowed and cannot remain monotonic".to_owned(),
                )
            })?,
            None => 1,
        };
        let snapshot = CapabilitySnapshot::try_new(revision, candidate.statuses().to_vec())
            .map_err(EngineError::from)?;
        self.current = Some(snapshot.clone());
        Ok(snapshot)
    }
}

impl CapabilityProbe {
    pub const fn ready(name: CapabilityName) -> Self {
        Self {
            name,
            supported: true,
            available: true,
            enabled: true,
            runtime_ready: true,
            not_ready_reason: None,
        }
    }
}

/// 解决精确的十项能力快照，并强制执行依赖性闭合。 / Resolve an exact ten-capability snapshot and enforce dependency closure.
///
/// 主机不能通过设置标志来准备依赖功能，而 先决条件不可用。 发现仍然是建议；敏感的引擎 操作仍然在呼叫时重新检查相应的功能。
/// A host cannot make a dependent capability ready by setting a flag while a
/// prerequisite is unavailable. Discovery remains advisory; sensitive Engine
/// operations still recheck the corresponding capability at call time.
pub fn resolve_capabilities(
    revision: u64,
    probes: Vec<CapabilityProbe>,
) -> Result<CapabilitySnapshot, EngineError> {
    let names: BTreeSet<_> = probes.iter().map(|probe| probe.name).collect();
    let expected: BTreeSet<_> = CapabilityName::ALL.into_iter().collect();
    if probes.len() != CapabilityName::ALL.len() || names != expected {
        return Err(EngineError::CapabilityUnavailable(
            "capability probes must contain every formal capability exactly once".to_owned(),
        ));
    }
    let by_name: BTreeMap<_, _> = probes
        .into_iter()
        .map(|probe| (probe.name, probe))
        .collect();

    let mut statuses = Vec::with_capacity(CapabilityName::ALL.len());
    for name in CapabilityName::ALL {
        let Some(probe) = by_name.get(&name).copied() else {
            return Err(EngineError::CapabilityUnavailable(
                "capability probe disappeared during resolution".to_owned(),
            ));
        };
        let base_ready = probe.supported && probe.available && probe.enabled && probe.runtime_ready;
        let dependencies_ready = dependencies(name)
            .iter()
            .all(|dependency| is_ready(*dependency, &by_name, &mut BTreeSet::new()));
        let ready = base_ready && dependencies_ready;
        let reason = if ready {
            None
        } else if !probe.supported {
            Some(CapabilityReason::BuildUnsupported)
        } else if !probe.available {
            // available=false 也用于“宿主探测尚未完成”。探测器给出的准确原因 / Available=false is also used for "host detection has not been completed". The exact reason given by the detector
            // 优先于默认设备原因，避免把未知状态误报成实体设备故障。 / Take precedence over the default device cause to avoid misreporting the unknown status as a physical device failure.
            Some(
                probe
                    .not_ready_reason
                    .unwrap_or(CapabilityReason::DeviceUnavailable),
            )
        } else if !probe.enabled {
            Some(CapabilityReason::HostDisabled)
        } else if !probe.runtime_ready {
            Some(
                probe
                    .not_ready_reason
                    .unwrap_or(CapabilityReason::DependencyNotReady),
            )
        } else {
            Some(CapabilityReason::DependencyNotReady)
        };
        let status = CapabilityStatus::try_new(
            name,
            probe.supported,
            probe.available,
            probe.enabled,
            ready,
            reason,
        )
        .map_err(EngineError::from)?;
        statuses.push(status);
    }
    CapabilitySnapshot::try_new(revision, statuses).map_err(EngineError::from)
}

fn is_ready(
    name: CapabilityName,
    probes: &BTreeMap<CapabilityName, CapabilityProbe>,
    visiting: &mut BTreeSet<CapabilityName>,
) -> bool {
    if !visiting.insert(name) {
        return false;
    }
    let ready = probes.get(&name).is_some_and(|probe| {
        probe.supported
            && probe.available
            && probe.enabled
            && probe.runtime_ready
            && dependencies(name)
                .iter()
                .all(|dependency| is_ready(*dependency, probes, visiting))
    });
    visiting.remove(&name);
    ready
}

const fn dependencies(name: CapabilityName) -> &'static [CapabilityName] {
    use CapabilityName::{BackgroundSync, ChainRead, HardwareVault, History, LocalSigning, TransactionBuild, UserAuthentication, WalletProfile};
    match name {
        CapabilityName::ChainRead | HardwareVault | UserAuthentication | WalletProfile => &[],
        TransactionBuild | CapabilityName::TransactionVerify => &[ChainRead],
        // 无需钱包/构建即可提交完整的签名外在文件 能力。 提供商的准备情况仍然是一个独立的探询。
        // A complete signed extrinsic can be submitted without wallet/build
        // capabilities. Provider readiness remains an independent probe.
        CapabilityName::TransactionSubmit => &[ChainRead],
        // 签名独立于钱包管理，但永远依赖真实设备金库与用户认证。 / Signing is independent of wallet management but always depends on the actual device vault and user authentication.
        LocalSigning => &[HardwareVault, UserAuthentication],
        History => &[ChainRead],
        BackgroundSync => &[ChainRead, History],
    }
}

// 唯一模块选择校验；在创建任何系统资源之前执行。 / Unique module selection verification; executed before creating any system resources.
pub(crate) fn validate_modules(
    bits: u32,
) -> Result<crate::capability::Modules, crate::error::ContractError> {
    let modules = crate::capability::Modules::try_new(bits)?;
    let compiled = (if cfg!(feature = "wallet") {
        crate::capability::Modules::WALLET
    } else {
        0
    }) | (if cfg!(feature = "signing") {
        crate::capability::Modules::SIGNING
    } else {
        0
    }) | (if cfg!(feature = "chain") {
        crate::capability::Modules::CHAIN
    } else {
        0
    }) | (if cfg!(feature = "transactions") {
        crate::capability::Modules::TRANSACTIONS
    } else {
        0
    }) | (if cfg!(feature = "history") {
        crate::capability::Modules::HISTORY
    } else {
        0
    }) | (if cfg!(feature = "qr") {
        crate::capability::Modules::QR
    } else {
        0
    });
    if bits & !compiled != 0 {
        return Err(crate::error::ContractError::new(
            crate::error::ContractErrorCode::Unsupported,
            "requested modules are not compiled into this CitizenSDK build",
        ));
    }
    Ok(modules)
}

use crate::error::ContractError;
use crate::error::ContractErrorCode;
use crate::error::ContractResult;

/// 实例启用模块集合；位值与中央 CitizenSDK 字典保持一致。 / The instance enables the module collection; the bit value is consistent with the central CitizenSDK dictionary.
///
/// 模块选择与设备能力不同：未选模块不得装配资源；交易和历史必须显式选择链。 / Module selection is different from device capability: unselected modules are not allowed to assemble resources; transactions and history must explicitly select the chain.
/// 钱包与签名分别启用，钱包内部派生所需的密码学实现不代表开放公开签名入口。 / Wallets and signatures are enabled separately, and the cryptographic implementation required for internal derivation of the wallet does not mean that the public signature entrance is open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Modules(u32);

impl Modules {
    pub const WALLET: u32 = 1;
    pub const SIGNING: u32 = 2;
    pub const CHAIN: u32 = 4;
    pub const TRANSACTIONS: u32 = 8;
    pub const HISTORY: u32 = 16;
    pub const QR: u32 = 32;
    pub const ALL: u32 = 63;

    pub fn try_new(bits: u32) -> ContractResult<Self> {
        if bits == 0 || bits & !Self::ALL != 0 {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "modules 必须是非空且仅包含已登记模块位的集合",
            ));
        }
        if bits & (Self::TRANSACTIONS | Self::HISTORY) != 0 && bits & Self::CHAIN == 0 {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "交易或历史模块必须同时启用链模块",
            ));
        }
        Ok(Self(bits))
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    /// 判断请求的全部位，不能将任意一位相交误判为依赖已满足。 / Judging the total bit of the request, any intersection cannot be misjudged as the dependency is satisfied.
    pub const fn contains(self, bits: u32) -> bool {
        self.0 & bits == bits
    }

    pub const fn full() -> Self {
        Self(Self::ALL)
    }
}

/// CitizenSDK 唯一正式能力名；不得增加近义别名制造第二套能力语义。 / CitizenSDK is the only official capability name; it is not allowed to add a synonymous alias to create a second set of ability semantics.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum CapabilityName {
    ChainRead,
    TransactionBuild,
    TransactionSubmit,
    TransactionVerify,
    WalletProfile,
    LocalSigning,
    HardwareVault,
    UserAuthentication,
    History,
    BackgroundSync,
}
impl CapabilityName {
    pub const ALL: [Self; 10] = [
        Self::ChainRead,
        Self::TransactionBuild,
        Self::TransactionSubmit,
        Self::TransactionVerify,
        Self::WalletProfile,
        Self::LocalSigning,
        Self::HardwareVault,
        Self::UserAuthentication,
        Self::History,
        Self::BackgroundSync,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChainRead => "CHAIN_READ",
            Self::TransactionBuild => "TRANSACTION_BUILD",
            Self::TransactionSubmit => "TRANSACTION_SUBMIT",
            Self::TransactionVerify => "TRANSACTION_VERIFY",
            Self::WalletProfile => "WALLET_PROFILE",
            Self::LocalSigning => "LOCAL_SIGNING",
            Self::HardwareVault => "HARDWARE_VAULT",
            Self::UserAuthentication => "USER_AUTHENTICATION",
            Self::History => "HISTORY",
            Self::BackgroundSync => "BACKGROUND_SYNC",
        }
    }
}

/// 能力尚未 ready 的稳定原因。 / The reason for the stability that the ability is not ready.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapabilityReason {
    BuildUnsupported,
    DeviceUnavailable,
    HostDisabled,
    EngineNotRunning,
    DependencyNotReady,
    UserAuthenticationRequired,
    VaultLocked,
    ChainStarting,
    ChainUnsynced,
    StorageUnavailable,
}

impl CapabilityReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BuildUnsupported => "build_unsupported",
            Self::DeviceUnavailable => "device_unavailable",
            Self::HostDisabled => "host_disabled",
            Self::EngineNotRunning => "engine_not_running",
            Self::DependencyNotReady => "dependency_not_ready",
            Self::UserAuthenticationRequired => "user_authentication_required",
            Self::VaultLocked => "vault_locked",
            Self::ChainStarting => "chain_starting",
            Self::ChainUnsynced => "chain_unsynced",
            Self::StorageUnavailable => "storage_unavailable",
        }
    }
}

/// 单项能力在当前构建、设备、宿主配置和运行时中的完整状态。 / The complete state of a single capability in the current build, device, host configuration and runtime.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityStatus {
    name: CapabilityName,
    supported: bool,
    available: bool,
    enabled: bool,
    ready: bool,
    reason: Option<CapabilityReason>,
}

impl CapabilityStatus {
    pub fn try_new(
        name: CapabilityName,
        supported: bool,
        available: bool,
        enabled: bool,
        ready: bool,
        reason: Option<CapabilityReason>,
    ) -> ContractResult<Self> {
        if ready && (!supported || !available || !enabled || reason.is_some()) {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "ready 能力必须同时 supported、available、enabled 且无失败原因",
            ));
        }
        if !ready && reason.is_none() {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "未 ready 的能力必须携带稳定原因",
            ));
        }
        Ok(Self {
            name,
            supported,
            available,
            enabled,
            ready,
            reason,
        })
    }

    pub fn ready(name: CapabilityName) -> Self {
        Self {
            name,
            supported: true,
            available: true,
            enabled: true,
            ready: true,
            reason: None,
        }
    }

    pub const fn name(&self) -> CapabilityName {
        self.name
    }

    pub const fn supported(&self) -> bool {
        self.supported
    }

    pub const fn available(&self) -> bool {
        self.available
    }

    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    pub const fn is_ready(&self) -> bool {
        self.ready
    }

    pub const fn reason(&self) -> Option<CapabilityReason> {
        self.reason
    }
}

/// 一次原子读取的完整能力快照。 / A snapshot of the complete capability of an atomic reading.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilitySnapshot {
    revision: u64,
    statuses: Vec<CapabilityStatus>,
}

impl CapabilitySnapshot {
    /// 快照必须把十个正式能力各包含一次，防止“未返回”被上层误当成 false 或 true。 / The snapshot must contain each of the ten official capabilities once to prevent "not returned" from being mistaken for false or true by the upper layer.
    pub fn try_new(revision: u64, mut statuses: Vec<CapabilityStatus>) -> ContractResult<Self> {
        let names: BTreeSet<_> = statuses.iter().map(CapabilityStatus::name).collect();
        let expected: BTreeSet<_> = CapabilityName::ALL.into_iter().collect();
        if statuses.len() != CapabilityName::ALL.len() || names != expected {
            return Err(ContractError::new(
                ContractErrorCode::InvalidArgument,
                "能力快照必须精确包含十个正式能力且不得重复",
            ));
        }
        statuses.sort_by_key(CapabilityStatus::name);
        Ok(Self { revision, statuses })
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn statuses(&self) -> &[CapabilityStatus] {
        &self.statuses
    }

    pub fn status(&self, name: CapabilityName) -> Option<&CapabilityStatus> {
        self.statuses.iter().find(|status| status.name() == name)
    }
}
