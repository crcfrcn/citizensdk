// Smoldot
// Copyright (C) 2024 VoyagerRhett
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

//! PoW（工作量证明）区块头验证。 / PoW (Proof of Work) block header verification.
//!
//! 轻客户端的安全性主要依赖 GRANDPA 最终性，而非重新验证 PoW 哈希。 / Light-client security primarily depends on GRANDPA finality rather than repeating PoW hash verification.
//! 此模块验证区块头的 PoW 格式是否正确（seal 存在且可解码）， / This module verifies whether the PoW format of the block header is correct (seal exists and can be decoded),
//! 不重复执行完整的哈希难度计算。 / Do not repeat the complete hash difficulty calculation.

use crate::header;

/// PoW 验证配置。 / PoW verification configuration.
pub struct VerifyConfig<'a> {
    /// 待验证区块的头。 / The head of the block to be verified.
    pub block_header: header::HeaderRef<'a>,
    /// 上层传入的 PoW 难度目标；此入口只检查 seal 格式，不读取该值。 / PoW difficulty target supplied by the caller; this entry point checks only the seal format and does not read this value.
    pub difficulty: u128,
}

/// PoW 验证成功的结果。 / PoW verified the result of success.
pub struct VerifySuccess {
    /// seal 中的 nonce 值。 / The nonce value in seal.
    pub nonce: u64,
}

/// PoW 验证错误。 / PoW verification error.
#[derive(Debug, derive_more::Display, derive_more::Error)]
pub enum VerifyError {
    /// 区块头中没有 PoW seal。 / There is no PoW seal in the block header.
    MissingSeal,
    /// PoW seal 长度不是固定的 72 字节（8 字节 nonce 加 64 字节 sr25519 签名）。 / The PoW seal does not have the required fixed length of 72 bytes: an 8-byte nonce followed by a 64-byte sr25519 signature.
    InvalidSealFormat,
}

/// 验证 PoW 区块头格式。 / Verify the PoW block header format.
///
/// 检查 PoW seal 固定为 72 字节，并解码前 8 字节的 u64 nonce，不验证签名。 / Check that the PoW seal is exactly 72 bytes and decode its first 8 bytes as a u64 nonce, without verifying the signature.
/// 轻客户端不重复执行 blake2_256 哈希+难度验证，安全性由 GRANDPA 最终性保证。 / The light client does not repeat blake2_256 hash/difficulty verification; GRANDPA finality provides its security.
pub fn verify_header(config: VerifyConfig<'_>) -> Result<VerifySuccess, VerifyError> {
    // 1. 提取 PoW seal / 1. Extract PoW seal
    let seal_data = config
        .block_header
        .digest
        .pow_seal()
        .ok_or(VerifyError::MissingSeal)?;

    // 2. 严格解码 seal / 2. Strictly decode seal
    // citizenchain seal 唯一格式：SCALE 编码的 `(u64, sr25519::Signature)` / Citizenchain seal unique format: SCALE encoded `(u64, sr25519::Signature)`
    // = 8 字节 nonce(u64 定长 LE) + 64 字节 sr25519 签名 = 恰好 72 字节 / = 8 bytes nonce(u64 fixed length LE) + 64 bytes sr25519 signature = exactly 72 bytes
    // (定长数组无长度前缀)。CPU 矿工 (node/mining/src/cpu.rs) 与 GPU 矿工 (node/mining/src/gpu.rs) / Fixed-size arrays have no length prefix. Both the CPU miner (node/mining/src/cpu.rs) and the GPU miner (node/mining/src/gpu.rs)
    // 都只发这一种,故此处按精确长度断言,任何偏离一律拒绝,不做「≥8 字节」宽容。 / Only this one is sent, so here is according to the precise length assertions, any deviation is rejected, and "≥8 bytes" tolerance is not allowed.
    const POW_SEAL_LEN: usize = 8 + 64;
    if seal_data.len() != POW_SEAL_LEN {
        return Err(VerifyError::InvalidSealFormat);
    }
    let nonce = u64::from_le_bytes(
        seal_data[..8]
            .try_into()
            .map_err(|_| VerifyError::InvalidSealFormat)?,
    );

    Ok(VerifySuccess { nonce })
}
