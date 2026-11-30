//! 定义合同与Engine的真实错误类别、失败阶段及错误转换。 / Define the real error category, failure stage and error conversion of the contract and Engine.

#![forbid(unsafe_code)]

// 定义Engine公开错误类别及稳定失败阶段。 / Define Engine public error categories and stable failure stages.

use core::fmt;

/// 在C ABI之前使用的稳定的Rust侧故障类别将它们映射到 数字公开错误代码。
/// Stable Rust-side failure categories used before the C ABI maps them to
/// numeric public error codes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EngineError {
    /// 运行时元数据格式不正常、不受支持或有尾随字节。 / Runtime metadata is malformed, unsupported, or has trailing bytes.
    InvalidMetadata(String),
    /// `System.Events`无法用确切的元数据完全解码。 / `System.Events` cannot be decoded completely with the exact metadata.
    InvalidEvents(String),
    /// 证据结合了不同的块或与其经过验证的锚点相矛盾。 / Evidence combines different blocks or contradicts its verified anchor.
    BlockContextMismatch(String),
    /// 请求的操作没有能力依赖性。 / A capability dependency is unavailable for the requested operation.
    CapabilityUnavailable(String),
    /// 提供商、打字店或已验证的合同拒绝了操作。 稳定的类型代码一直保留到语言绑定。
    /// A provider, typed store, or validated contract rejected an operation.
    /// The stable typed code is retained all the way to language bindings.
    Contract(ContractError),
    /// SDK 自有查看已撤销；区别于金库返回的生物认证取消。 / The SDK-owned reveal operation has been revoked; distinguish this from biometric-authentication cancellation returned by the vault.
    Cancelled,
    /// 内部同步状态被毒害，不再值得信赖。 / Internal synchronized state was poisoned and is no longer trustworthy.
    StatePoisoned,
}

impl fmt::Display for EngineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMetadata(reason) => {
                write!(formatter, "invalid runtime metadata: {reason}")
            }
            Self::InvalidEvents(reason) => write!(formatter, "invalid System.Events: {reason}"),
            Self::BlockContextMismatch(reason) => {
                write!(formatter, "verified block context mismatch: {reason}")
            }
            Self::CapabilityUnavailable(reason) => {
                write!(formatter, "capability unavailable: {reason}")
            }
            Self::Contract(error) => write!(formatter, "typed contract failed: {error}"),
            Self::Cancelled => formatter.write_str("SDK operation was cancelled"),
            Self::StatePoisoned => formatter.write_str("engine synchronized state is poisoned"),
        }
    }
}

impl EngineError {
    pub fn contract(code: ContractErrorCode, message: impl Into<String>) -> Self {
        Self::Contract(ContractError::new(code, message))
    }

    pub fn contract_at(
        stage: FailureStage,
        code: ContractErrorCode,
        message: impl Into<String>,
    ) -> Self {
        Self::Contract(ContractError::at_stage(code, stage, message))
    }

    pub(crate) const fn contract_code(&self) -> Option<ContractErrorCode> {
        match self {
            Self::Contract(error) => Some(error.code()),
            _ => None,
        }
    }

    /// 稳定阶段由真实失败边界决定，不要求绑定层解析英文诊断文本。 / The stability stage is determined by the real failure boundary, and the binding layer is not required to parse the English diagnostic text.
    pub const fn failure_stage(&self) -> FailureStage {
        match self {
            Self::InvalidMetadata(_) => FailureStage::Validation,
            Self::InvalidEvents(_) | Self::BlockContextMismatch(_) => FailureStage::Verification,
            Self::CapabilityUnavailable(_) => FailureStage::Admission,
            Self::Contract(error) => error.stage(),
            Self::Cancelled => FailureStage::Cancellation,
            Self::StatePoisoned => FailureStage::Teardown,
        }
    }
}

impl From<ContractError> for EngineError {
    fn from(error: ContractError) -> Self {
        Self::Contract(error)
    }
}

impl std::error::Error for EngineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Contract(error) => Some(error),
            _ => None,
        }
    }
}

// 合同层稳定错误类别；C ABI 数字码不在本层冻结。 / Contract layer stability error category; C ABI digital code is not frozen in this layer.

use std::error::Error;

/// Engine 可以稳定分类的合同错误。 / Engine can stably classify contract errors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContractErrorCode {
    InvalidArgument,
    InvalidState,
    Unsupported,
    Unavailable,
    NotReady,
    NotFound,
    Conflict,
    Integrity,
    AuthenticationCancelled,
    AuthenticationRequired,
    KeyInvalidated,
    PermissionDenied,
    Storage,
    Network,
    Decode,
    Timeout,
    Internal,
}

/// 与业务无关的失败阶段。错误码回答“发生了什么”，阶段回答“在哪个 SDK 边界失败”。 / Failure stage that has nothing to do with the business. Answer "what happened" in the error code, and "in which SDK boundary failed" in the stage.
///
/// 该闭集不得承载 App action、pallet、页面或产品语义；绑定层可以稳定地把它投影到 / The closed set shall not carry App action, pallet, page or product semantics; the binding layer can be stably projected to
/// Android、Apple、Dart、Linux 和 Windows，而不解析诊断文本。 / Android, Apple, Dart, Linux and Windows without parsing the diagnostic text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FailureStage {
    Admission,
    Validation,
    Authentication,
    Persistence,
    Provider,
    Verification,
    Cancellation,
    Teardown,
}

impl FailureStage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admission => "admission",
            Self::Validation => "validation",
            Self::Authentication => "authentication",
            Self::Persistence => "persistence",
            Self::Provider => "provider",
            Self::Verification => "verification",
            Self::Cancellation => "cancellation",
            Self::Teardown => "teardown",
        }
    }
}

impl ContractErrorCode {
    /// 稳定、与语言无关的文本码；面向用户的本地化文案由绑定层处理。 / Stable and language-independent text code; user-oriented localized copy is processed by the binding layer.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidArgument => "invalid_argument",
            Self::InvalidState => "invalid_state",
            Self::Unsupported => "unsupported",
            Self::Unavailable => "unavailable",
            Self::NotReady => "not_ready",
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::Integrity => "integrity",
            Self::AuthenticationCancelled => "authentication_cancelled",
            Self::AuthenticationRequired => "authentication_required",
            Self::KeyInvalidated => "key_invalidated",
            Self::PermissionDenied => "permission_denied",
            Self::Storage => "storage",
            Self::Network => "network",
            Self::Decode => "decode",
            Self::Timeout => "timeout",
            Self::Internal => "internal",
        }
    }
}

/// 不包含秘密字节的合同错误。 / Contract errors that do not contain secret bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContractError {
    code: ContractErrorCode,
    stage: FailureStage,
    message: String,
}

impl ContractError {
    pub fn new(code: ContractErrorCode, message: impl Into<String>) -> Self {
        Self::at_stage(code, default_stage(code), message)
    }

    /// 在实际失败边界显式标注阶段；诊断文本仍不得包含秘密或原始链数据。 / In the explicit annotation stage of the actual failure boundary; the diagnostic text still must not contain secret or original chain data.
    pub fn at_stage(
        code: ContractErrorCode,
        stage: FailureStage,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            stage,
            message: message.into(),
        }
    }

    pub fn with_stage(mut self, stage: FailureStage) -> Self {
        self.stage = stage;
        self
    }

    pub const fn code(&self) -> ContractErrorCode {
        self.code
    }

    pub const fn stage(&self) -> FailureStage {
        self.stage
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

const fn default_stage(code: ContractErrorCode) -> FailureStage {
    match code {
        ContractErrorCode::InvalidArgument | ContractErrorCode::Decode => FailureStage::Validation,
        ContractErrorCode::AuthenticationCancelled
        | ContractErrorCode::AuthenticationRequired
        | ContractErrorCode::KeyInvalidated
        | ContractErrorCode::PermissionDenied => FailureStage::Authentication,
        ContractErrorCode::Storage => FailureStage::Persistence,
        ContractErrorCode::Unavailable
        | ContractErrorCode::Network
        | ContractErrorCode::Timeout => FailureStage::Provider,
        ContractErrorCode::Integrity => FailureStage::Verification,
        ContractErrorCode::Internal => FailureStage::Teardown,
        ContractErrorCode::InvalidState
        | ContractErrorCode::Unsupported
        | ContractErrorCode::NotReady
        | ContractErrorCode::NotFound
        | ContractErrorCode::Conflict => FailureStage::Admission,
    }
}

impl fmt::Display for ContractError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code.as_str(), self.message)
    }
}

impl Error for ContractError {}

pub type ContractResult<T> = Result<T, ContractError>;
#[cfg(test)]
mod tests {
    //! 验证业务无关的稳定失败阶段及明确边界阶段优先级。 / Verify the stable failure stage that has nothing to do with the business and clarify the priority of the boundary stage.

    use super::ContractError;
    use super::ContractErrorCode;
    use super::FailureStage;

    #[test]
    fn all_eight_stage_names_are_stable_and_business_neutral() {
        let stages = [
            FailureStage::Admission,
            FailureStage::Validation,
            FailureStage::Authentication,
            FailureStage::Persistence,
            FailureStage::Provider,
            FailureStage::Verification,
            FailureStage::Cancellation,
            FailureStage::Teardown,
        ];
        assert_eq!(
            stages.map(FailureStage::as_str),
            [
                "admission",
                "validation",
                "authentication",
                "persistence",
                "provider",
                "verification",
                "cancellation",
                "teardown",
            ]
        );
    }

    #[test]
    fn explicit_boundary_stage_overrides_only_the_orthogonal_stage() {
        let error = ContractError::new(ContractErrorCode::Network, "provider failed")
            .with_stage(FailureStage::Verification);
        assert_eq!(error.code(), ContractErrorCode::Network);
        assert_eq!(error.stage(), FailureStage::Verification);
        assert_eq!(error.message(), "provider failed");
    }
}
