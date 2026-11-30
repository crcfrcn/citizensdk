//! 归并同功能ABI合同，保留原模块、测试函数及断言资源边界。 / The ABI contract is merged with the same function, and the original module, test function and assertions resource boundaries are retained.

mod abi_layout {
//! 验证公开C接口及宿主、SQLite和结果结构的固定布局与常量。 / Verify the fixed layout and constants of the public C interface and host, SQLite and result structure.

use std::mem::align_of;
use std::mem::offset_of;
use std::mem::size_of;

use citizensdk::abi::value::CitizenSdkAccountBalanceInfo;
use citizensdk::abi::value::CitizenSdkAccountId;
use citizensdk::abi::value::CitizenSdkAccountNonceInfo;
use citizensdk::abi::value::CitizenSdkBlockBodyInfo;
use citizensdk::abi::value::CitizenSdkBlockHeaderInfo;
use citizensdk::abi::value::CitizenSdkBlockRef;
use citizensdk::abi::value::CitizenSdkBytesView;
use citizensdk::abi::value::CitizenSdkCapabilitySnapshot;
use citizensdk::abi::value::CitizenSdkCapabilityStatus;
use citizensdk::abi::value::CitizenSdkChainSyncStatusInfo;
use citizensdk::abi::value::CitizenSdkCreateOptions;
use citizensdk::abi::value::CitizenSdkDefaultAccountChangeInfo;
use citizensdk::abi::value::CitizenSdkEvent;
use citizensdk::abi::value::CitizenSdkEventType;
use citizensdk::abi::value::CitizenSdkExecutionInfo;
use citizensdk::abi::value::CitizenSdkExportedStateInfo;
use citizensdk::abi::value::CitizenSdkFailureStage;
use citizensdk::abi::value::CitizenSdkFeeSnapshotInfo;
use citizensdk::abi::value::CitizenSdkHostBoolResultV1;
use citizensdk::abi::value::CitizenSdkHostBytesKind;
use citizensdk::abi::value::CitizenSdkHostBytesResultV1;
use citizensdk::abi::value::CitizenSdkHostId128;
use citizensdk::abi::value::CitizenSdkHostSecretVaultV1;
use citizensdk::abi::value::CitizenSdkHostStatusResultV1;
use citizensdk::abi::value::CitizenSdkHostVaultAvailability;
use citizensdk::abi::value::CitizenSdkHostVaultAvailabilityResultV1;
use citizensdk::abi::value::CitizenSdkHostWalletKeyRefV1;
use citizensdk::abi::value::CitizenSdkMutableBytesView;
use citizensdk::abi::value::CitizenSdkPreparedTransactionInfo;
use citizensdk::abi::value::CitizenSdkPreparedWalletInfo;
use citizensdk::abi::value::CitizenSdkResultInfo;
use citizensdk::abi::value::CitizenSdkResultKind;
use citizensdk::abi::value::CitizenSdkRuntimeContextInfo;
use citizensdk::abi::value::CitizenSdkSigningOutcomeInfo;
use citizensdk::abi::value::CitizenSdkTransactionExecutionId;
use citizensdk::abi::value::CitizenSdkTransactionExecutionInfo;
use citizensdk::abi::value::CitizenSdkTransactionExecutionStatus;
use citizensdk::abi::value::CitizenSdkTransactionHistoryPageInfo;
use citizensdk::abi::value::CitizenSdkTransactionHistoryRecordInfo;
use citizensdk::abi::value::CitizenSdkTransactionHistoryStatus;
use citizensdk::abi::value::CitizenSdkU128;
use citizensdk::abi::value::CitizenSdkWalletAccountInfo;
use citizensdk::abi::value::CitizenSdkWalletOrigin;
use citizensdk::abi::value::CitizenSdkWalletProfileInfo;
use citizensdk::abi::value::CitizenSdkWalletStateAccountInfo;
use citizensdk::abi::value::CitizenSdkWalletStateInfo;
use citizensdk::abi::value::CitizenSdkWalletWordCount;
use citizensdk::abi::value::CitizenSdkWatchEventInfo;
use citizensdk::abi::value::CITIZENSDK_ABI_VERSION;
use citizensdk::abi::value::CITIZENSDK_CAPABILITY_COUNT;
use citizensdk::abi::value::CITIZENSDK_HOST_DEK_BYTES;

macro_rules! assert_layout {
    ($type:ty, $size:expr, $align:expr, {$($field:ident: $offset:expr),+ $(,)?}) => {{
        assert_eq!(size_of::<$type>(), $size, concat!(stringify!($type), " size"));
        assert_eq!(align_of::<$type>(), $align, concat!(stringify!($type), " align"));
        $(
            assert_eq!(
                offset_of!($type, $field),
                $offset,
                concat!(stringify!($type), ".", stringify!($field), " offset"),
            );
        )+
    }};
}

#[test]
fn original_public_layout_remains_frozen() {
    assert_eq!(CITIZENSDK_ABI_VERSION, 4);
    assert_eq!(CITIZENSDK_CAPABILITY_COUNT, 10);
    assert_eq!(CitizenSdkFailureStage::Admission as u32, 1);
    assert_eq!(CitizenSdkFailureStage::Validation as u32, 2);
    assert_eq!(CitizenSdkFailureStage::Authentication as u32, 3);
    assert_eq!(CitizenSdkFailureStage::Persistence as u32, 4);
    assert_eq!(CitizenSdkFailureStage::Provider as u32, 5);
    assert_eq!(CitizenSdkFailureStage::Verification as u32, 6);
    assert_eq!(CitizenSdkFailureStage::Cancellation as u32, 7);
    assert_eq!(CitizenSdkFailureStage::Teardown as u32, 8);
    assert_eq!(CitizenSdkEventType::HistoryChanged as u32, 5);
    assert_eq!(CitizenSdkEventType::FinalizedBlockChanged as u32, 6);

    assert_layout!(CitizenSdkBytesView, 16, 8, { data: 0, len: 8 });
    assert_layout!(CitizenSdkU128, 16, 8, { low: 0, high: 8 });
    assert_layout!(CitizenSdkAccountId, 32, 1, { bytes: 0 });
    assert_layout!(CitizenSdkCreateOptions, 72, 8, {
        struct_size: 0,
        abi_version: 4,
        country_code: 8,
        network_config: 24,
        system_name: 40,
        system_version: 56,
    });
    assert_layout!(CitizenSdkBlockRef, 56, 8, {
        struct_size: 0,
        abi_version: 4,
        hash: 8,
        number: 40,
        finality: 48,
        reserved: 52,
    });
    assert_layout!(CitizenSdkCapabilityStatus, 16, 4, {
        name: 0,
        reason: 4,
        supported: 8,
        available: 9,
        enabled: 10,
        ready: 11,
        reserved: 12,
    });
    assert_layout!(CitizenSdkCapabilitySnapshot, 184, 8, {
        struct_size: 0,
        abi_version: 4,
        revision: 8,
        count: 16,
        reserved: 20,
        statuses: 24,
    });
    assert_layout!(CitizenSdkEvent, 48, 8, {
        struct_size: 0,
        abi_version: 4,
        event_type: 8,
        reserved: 12,
        sequence: 16,
        request_id: 24,
        result: 32,
        capability_revision: 40,
    });
    assert_layout!(CitizenSdkResultInfo, 32, 8, {
        struct_size: 0,
        abi_version: 4,
        error_code: 8,
        kind: 12,
        payload_len: 16,
        error_message_len: 24,
    });
    assert_layout!(CitizenSdkSigningOutcomeInfo, 112, 8, {
        struct_size: 0,
        abi_version: 4,
        status: 8,
        transport: 12,
        account_id: 16,
        payload_hash: 48,
        expires_at: 80,
        signature_len: 88,
        session_id_len: 96,
        transport_request_len: 104,
    });
    assert_layout!(CitizenSdkDefaultAccountChangeInfo, 112, 8, {
        struct_size: 0,
        abi_version: 4,
        status: 8,
        transport: 12,
        current_default_account_id: 16,
        payload_hash: 48,
        expires_at: 80,
        committed_revision: 88,
        session_id_len: 96,
        transport_request_len: 104,
    });
    assert_layout!(CitizenSdkRuntimeContextInfo, 80, 8, {
        struct_size: 0,
        abi_version: 4,
        block: 8,
        spec_version: 64,
        transaction_version: 68,
        metadata_len: 72,
    });
    assert_layout!(CitizenSdkChainSyncStatusInfo, 136, 8, {
        struct_size: 0,
        abi_version: 4,
        peer_count: 8,
        is_syncing: 16,
        is_usable: 17,
        reserved: 18,
        best: 24,
        finalized: 80,
    });
    assert_layout!(CitizenSdkBlockHeaderInfo, 168, 8, {
        struct_size: 0,
        abi_version: 4,
        block: 8,
        parent_hash: 64,
        state_root: 96,
        extrinsics_root: 128,
        digest_len: 160,
    });
    assert_layout!(CitizenSdkBlockBodyInfo, 80, 8, {
        struct_size: 0,
        abi_version: 4,
        block: 8,
        extrinsic_count: 64,
        reserved: 68,
        total_bytes: 72,
    });
    assert_layout!(CitizenSdkWatchEventInfo, 112, 8, {
        struct_size: 0,
        abi_version: 4,
        status: 8,
        peer_count: 12,
        has_block: 16,
        has_replacement_hash: 17,
        reserved: 18,
        block: 24,
        replacement_hash: 80,
    });
    assert_layout!(CitizenSdkExecutionInfo, 88, 8, {
        struct_size: 0,
        abi_version: 4,
        status: 8,
        reason_or_dispatch_variant: 12,
        has_block: 16,
        has_extrinsic_index: 17,
        has_module: 18,
        reserved: 19,
        block: 24,
        extrinsic_index: 80,
        pallet_index: 84,
        error_index: 85,
        reserved_tail: 86,
    });
    assert_layout!(CitizenSdkExportedStateInfo, 80, 8, {
        struct_size: 0,
        abi_version: 4,
        format_version: 8,
        reserved: 12,
        finalized: 16,
        database_len: 72,
    });
    assert_eq!(CitizenSdkCapabilitySnapshot::default().count, 10);
}

#[test]
fn host_v1_layout_and_constants_are_exact() {
    assert_eq!(CITIZENSDK_HOST_DEK_BYTES, 32);

    assert_layout!(CitizenSdkMutableBytesView, 16, 8, { data: 0, len: 8 });

    assert_layout!(CitizenSdkHostId128, 16, 1, { bytes: 0 });

    assert_layout!(CitizenSdkHostWalletKeyRefV1, 32, 4, {
        struct_size: 0,
        abi_version: 4,
        wallet_index: 8,
        reserved: 12,
        generation: 16,
    });
    assert_layout!(CitizenSdkHostStatusResultV1, 24, 8, {
        struct_size: 0,
        abi_version: 4,
        host_operation_id: 8,
        error_code: 16,
        reserved: 20,
    });
    assert_layout!(CitizenSdkHostBoolResultV1, 32, 8, {
        struct_size: 0,
        abi_version: 4,
        host_operation_id: 8,
        error_code: 16,
        value: 20,
        reserved: 21,
    });
    assert_layout!(CitizenSdkHostVaultAvailabilityResultV1, 24, 8, {
        struct_size: 0,
        abi_version: 4,
        host_operation_id: 8,
        error_code: 16,
        availability: 20,
    });
    assert_layout!(CitizenSdkHostBytesResultV1, 40, 8, {
        struct_size: 0,
        abi_version: 4,
        host_operation_id: 8,
        error_code: 16,
        kind: 20,
        bytes: 24,
    });
    assert_layout!(CitizenSdkHostSecretVaultV1, 80, 8, {
        struct_size: 0,
        abi_version: 4,
        context: 8,
        availability: 16,
        ensure_wallet_kek: 24,
        has_wallet_kek: 32,
        wrap_dek: 40,
        unwrap_dek: 48,
        retire_wallet_kek: 56,
        authorize_add_accounts: 64,
        has_any_wallet_key: 72,
    });

    assert_eq!(CitizenSdkHostVaultAvailability::Available as u32, 1);
    assert_eq!(
        CitizenSdkHostVaultAvailability::NoStrongUserAuthentication as u32,
        2
    );
    assert_eq!(CitizenSdkHostVaultAvailability::Unsupported as u32, 3);
    assert_eq!(CitizenSdkHostVaultAvailability::Unavailable as u32, 4);
    assert_eq!(CitizenSdkHostBytesKind::WrappedDek as u32, 1);
}

#[test]
fn account_wallet_and_history_layout_and_constants_are_exact() {
    assert_layout!(CitizenSdkAccountBalanceInfo, 144, 8, {
        struct_size: 0,
        abi_version: 4,
        block: 8,
        account_id: 64,
        free_fen: 96,
        reserved_fen: 112,
        total_fen: 128,
    });
    assert_layout!(CitizenSdkAccountNonceInfo, 104, 8, {
        struct_size: 0,
        abi_version: 4,
        best_block: 8,
        account_id: 64,
        nonce: 96,
    });
    assert_layout!(CitizenSdkFeeSnapshotInfo, 120, 8, {
        struct_size: 0,
        abi_version: 4,
        best_block: 8,
        fee_rate_parts: 64,
        reserved: 68,
        minimum_fee_fen: 72,
        existential_deposit_fen: 88,
        FLAT_FEE: 104,
    });
    assert_layout!(CitizenSdkWalletProfileInfo, 96, 8, {
        struct_size: 0,
        abi_version: 4,
        present: 8,
        origin: 12,
        wallet_index: 16,
        account_count: 20,
        created_at_millis: 24,
        master_account_id: 32,
        active_account_id: 64,
    });
    assert_layout!(CitizenSdkWalletAccountInfo, 72, 8, {
        struct_size: 0,
        abi_version: 4,
        index: 8,
        is_active: 12,
        account_id: 16,
        created_at_millis: 48,
        cc58_address_len: 56,
        name_len: 64,
    });
    assert_layout!(CitizenSdkWalletStateInfo, 64, 8, {
        struct_size: 0,
        abi_version: 4,
        revision: 8,
        account_count: 16,
        has_default_account: 20,
        default_account_id: 24,
        removed_account_count: 56,
    });
    assert_layout!(CitizenSdkWalletStateAccountInfo, 88, 8, {
        struct_size: 0,
        abi_version: 4,
        sign_mode: 8,
        wallet_index: 12,
        has_account_index: 16,
        account_index: 20,
        is_default: 24,
        reserved: 28,
        account_id: 32,
        created_at_millis: 64,
        cc58_address_len: 72,
        name_len: 80,
    });
    assert_layout!(CitizenSdkPreparedWalletInfo, 16, 8, {
        struct_size: 0,
        abi_version: 4,
        prepared_wallet: 8,
    });
    assert_layout!(CitizenSdkPreparedTransactionInfo, 168, 8, {
        struct_size: 0,
        abi_version: 4,
        prepared_transaction: 8,
        preparation_id: 16,
        source_account_id: 32,
        call_data_hash: 64,
        best_block: 96,
        runtime_spec_number: 152,
        transaction_format_number: 156,
        nonce: 160,
    });
    assert_layout!(CitizenSdkTransactionExecutionId, 16, 1, { bytes: 0 });
    assert_layout!(CitizenSdkTransactionExecutionInfo, 288, 8, {
        struct_size: 0,
        abi_version: 4,
        status: 8,
        transport: 12,
        execution_id: 16,
        source_account_id: 32,
        call_data_hash: 64,
        transaction_hash: 96,
        expires_at: 128,
        has_block: 136,
        has_extrinsic_index: 140,
        has_dispatch_failure: 144,
        has_module_failure: 148,
        has_replacement_hash: 152,
        dispatch_variant: 156,
        pallet_index: 160,
        error_index: 164,
        block: 168,
        extrinsic_index: 224,
        replacement_hash: 228,
        session_id_len: 264,
        transport_request_len: 272,
        pool_rejection_reason_len: 280,
    });
    assert_layout!(CitizenSdkTransactionHistoryPageInfo, 40, 8, {
        struct_size: 0,
        abi_version: 4,
        revision: 8,
        record_count: 16,
        has_next_before_execution_id: 20,
        next_before_execution_id: 24,
    });
    assert_layout!(CitizenSdkTransactionHistoryRecordInfo, 336, 8, {
        struct_size: 0,
        abi_version: 4,
        execution_id: 8,
        source_account_id: 24,
        call_data_hash: 56,
        transaction_hash: 88,
        status: 120,
        has_block: 124,
        block: 128,
        has_execution: 184,
        has_replacement_hash: 188,
        execution: 192,
        replacement_hash: 280,
        created_at_millis: 312,
        updated_at_millis: 320,
        pool_rejection_reason_len: 328,
    });

    assert_eq!(CitizenSdkResultKind::AccountBalance as u32, 9);
    assert_eq!(CitizenSdkResultKind::AccountNonce as u32, 10);
    assert_eq!(CitizenSdkResultKind::FeeSnapshot as u32, 11);
    assert_eq!(CitizenSdkResultKind::WalletProfile as u32, 12);
    assert_eq!(CitizenSdkResultKind::WalletAccounts as u32, 13);
    assert_eq!(CitizenSdkResultKind::Signature as u32, 14);
    assert_eq!(CitizenSdkResultKind::PreparedWallet as u32, 15);
    assert_eq!(CitizenSdkResultKind::TransactionHistoryPage as u32, 17);
    assert_eq!(CitizenSdkResultKind::PreparedTransaction as u32, 27);
    assert_eq!(CitizenSdkResultKind::TransactionExecution as u32, 28);
    assert_eq!(
        CitizenSdkTransactionExecutionStatus::ExternalPending as u32,
        1
    );
    assert_eq!(
        CitizenSdkTransactionExecutionStatus::FinalizedSuccess as u32,
        2
    );
    assert_eq!(
        CitizenSdkTransactionExecutionStatus::FinalizedFailed as u32,
        3
    );
    assert_eq!(CitizenSdkTransactionExecutionStatus::PoolRejected as u32, 4);
    assert_eq!(CitizenSdkTransactionHistoryStatus::Pending as u32, 1);
    assert_eq!(
        CitizenSdkTransactionHistoryStatus::FinalizedFailed as u32,
        5
    );
    assert_eq!(CitizenSdkWalletWordCount::Words12 as u32, 12);
    assert_eq!(CitizenSdkWalletWordCount::Words18 as u32, 18);
    assert_eq!(CitizenSdkWalletWordCount::Words24 as u32, 24);
    assert_eq!(CitizenSdkWalletOrigin::Created as u32, 1);
    assert_eq!(CitizenSdkWalletOrigin::Imported as u32, 2);
    assert_eq!(CitizenSdkTransactionHistoryStatus::Pending as u32, 1);
    assert_eq!(CitizenSdkTransactionHistoryStatus::InBlock as u32, 2);
    assert_eq!(CitizenSdkTransactionHistoryStatus::PoolRejected as u32, 3);
    assert_eq!(
        CitizenSdkTransactionHistoryStatus::FinalizedSuccess as u32,
        4
    );
    assert_eq!(
        CitizenSdkTransactionHistoryStatus::FinalizedFailed as u32,
        5
    );
}

#[test]
fn sqlite_resource_layout_is_separate_from_existing_host_tables() {
    assert_layout!(citizensdk::abi::value::CitizenSdkSqlValue,32,8,{kind:0,reserved:4,integer:8,bytes:16});
    assert_layout!(citizensdk::abi::value::CitizenSdkStoreV1,64,8,{struct_size:0,abi_version:4,context:8,run:16,execute:24,query:32,begin:40,end:48,wal:56});
}

#[test]
fn stores_resource_group_layout_is_fixed() {
    assert_layout!(citizensdk::abi::value::CitizenSdkStoresV1,48,8,{struct_size:0,abi_version:4,public:8,secure:16,vault:24,scope:32});
}

}

mod symbol_contract {
//! 逐项核对Rust导出和C头声明，拒绝未授权RPC、私钥及旧符号。 / Check the Rust export and C header declaration item by item, and reject unauthorized RPC, private key and old symbols.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

// 独立显式清单固定170项；各函数与公开头逐项一致，不从生产头生成预期。 / The independent explicit list is fixed to 170 items; each function is consistent with the public header item by item, and does not generate expectations from the production header.
const EXPECTED_EXPORTS: [&str; 170] = [
    "citizensdk_storage_open",
    "citizensdk_storage_info",
    "citizensdk_storage_field",
    "citizensdk_storage_close",
    "citizensdk_networks",
    "citizensdk_validate_network",
    "citizensdk_instance_scope",
    "citizensdk_add_next_wallet_account_with_algorithm",
    "citizensdk_add_wallet_accounts_with_algorithm",
    "citizensdk_default_account_algorithm",
    "citizensdk_qr_consume_sign_response_bytes",
    "citizensdk_result_get_signature_bytes",
    "citizensdk_account_id_decode",
    "citizensdk_account_id_encode",
    "citizensdk_cc58_decode",
    "citizensdk_cc58_encode",
    "citizensdk_cc58_prefix",
    "citizensdk_attach",
    "citizensdk_detach",
    "citizensdk_invoke",
    "citizensdk_add_next_wallet_account",
    "citizensdk_delete_diagnostic_wallet",
    "citizensdk_encode_signing_payload",
    "citizensdk_private_key_cancel",
    "citizensdk_private_key_finish",
    "citizensdk_private_key_open",
    "citizensdk_private_key_reveal",
    "citizensdk_qr_encode_document",
    "citizensdk_qr_prepare_account_authorization",
    "citizensdk_qr_validate_sign_response",
    "citizensdk_rename_diagnostic_wallet",
    "citizensdk_rename_wallet",
    "citizensdk_repair_hot_wallet",
    "citizensdk_set_active_wallet",
    "citizensdk_sign_and_delete_wallet",
    "citizensdk_validate_wallet_input",
    "citizensdk_wallet_profile_copy_name",
    "citizensdk_wallet_state_copy_diagnostic_text",
    "citizensdk_wallet_state_get_active_wallet",
    "citizensdk_wallet_state_get_diagnostic_at",
    "citizensdk_wallet_state_get_diagnostic_cleanup_account",
    "citizensdk_wallet_state_get_diagnostic_count",
    "citizensdk_wallet_state_get_initialization",
    "citizensdk_chain_codec",
    "citizensdk_get_finalized_block_range",
    "citizensdk_result_get_block_range",
    "citizensdk_wallet_state_retain",
    "citizensdk_wallet_state_get_removed_account",
    "citizensdk_abi_version",
    "citizensdk_add_wallet_accounts",
    "citizensdk_begin_default_account_change",
    "citizensdk_begin_signing",
    "citizensdk_call_runtime_api",
    "citizensdk_cancel_signing_session",
    "citizensdk_cancel_request",
    "citizensdk_commit_wallet_creation",
    "citizensdk_consume_default_account_change",
    "citizensdk_consume_external_signature",
    "citizensdk_create",
    "citizensdk_create_options_size",
    "citizensdk_validate_modules",
    "citizensdk_accept_request_sequence",
    "citizensdk_verify_signature",
    "citizensdk_delete_wallet",
    "citizensdk_delete_wallet_account",
    "citizensdk_destroy",
    "citizensdk_export_state",
    "citizensdk_execute_prepared_transaction",
    "citizensdk_get_account_nonce",
    "citizensdk_get_best_fee_snapshot",
    "citizensdk_get_best_head",
    "citizensdk_get_block_body_at",
    "citizensdk_get_block_header_at",
    "citizensdk_get_capabilities",
    "citizensdk_get_finalized_account_balance",
    "citizensdk_get_finalized_account_balances",
    "citizensdk_get_genesis_hash",
    "citizensdk_get_finalized_head",
    "citizensdk_get_finalized_block_at",
    "citizensdk_get_lifecycle",
    "citizensdk_get_runtime_context_at",
    "citizensdk_get_storage_at",
    "citizensdk_get_storage_batch_at",
    "citizensdk_get_storage_keys_paged",
    "citizensdk_get_sync_status",
    "citizensdk_decode_system_events",
    "citizensdk_hash_extrinsic",
    "citizensdk_get_system_events_at",
    "citizensdk_get_transaction_history",
    "citizensdk_get_wallet_profile",
    "citizensdk_get_wallet_state",
    "citizensdk_import_cold_account_id",
    "citizensdk_import_cold_account_cc58",
    "citizensdk_import_state",
    "citizensdk_import_wallet",
    "citizensdk_last_error_copy",
    "citizensdk_prepare_wallet_creation",
    "citizensdk_prepare_transaction",
    "citizensdk_prepared_transaction_release",
    "citizensdk_prepared_wallet_copy_mnemonic",
    "citizensdk_prepared_wallet_release",
    "citizensdk_reconcile_wallet_cleanup",
    "citizensdk_refresh_capabilities",
    "citizensdk_resolve_finalized_block",
    "citizensdk_qr_cancel_sign_request",
    "citizensdk_qr_consume_sign_response",
    "citizensdk_qr_create_sign_request",
    "citizensdk_review_qr_sign_request",
    "citizensdk_sign_qr_request",
    "citizensdk_result_copy_qr",
    "citizensdk_qr_encode_account_id",
    "citizensdk_qr_reset_scan",
    "citizensdk_qr_parse",
    "citizensdk_qr_transport_open",
    "citizensdk_qr_transport_step",
    "citizensdk_qr_transport_close",
    "citizensdk_rename_wallet_account",
    "citizensdk_rename_account",
    "citizensdk_delete_account",
    "citizensdk_reorder_wallet_accounts_without_default_change",
    "citizensdk_result_copy_error_message",
    "citizensdk_result_copy_block_body_extrinsic",
    "citizensdk_result_copy_storage",
    "citizensdk_result_copy_storage_batch_item",
    "citizensdk_result_estimate_fee",
    "citizensdk_result_get_account_balance",
    "citizensdk_result_get_account_balance_count",
    "citizensdk_result_get_account_balance_at",
    "citizensdk_result_get_account_nonce",
    "citizensdk_result_get_block_ref",
    "citizensdk_result_get_block_body_info",
    "citizensdk_result_get_block_header",
    "citizensdk_result_get_execution",
    "citizensdk_result_get_exported_state",
    "citizensdk_result_get_fee_snapshot",
    "citizensdk_result_get_hash",
    "citizensdk_result_get_info",
    "citizensdk_result_get_failure_stage",
    "citizensdk_result_get_prepared_wallet",
    "citizensdk_result_get_prepared_transaction",
    "citizensdk_result_get_transaction_execution",
    "citizensdk_result_get_transaction_history_page",
    "citizensdk_result_get_transaction_history_record",
    "citizensdk_result_get_runtime_context",
    "citizensdk_result_get_signature",
    "citizensdk_result_get_signing_outcome",
    "citizensdk_result_get_storage_batch_count",
    "citizensdk_result_get_sync_status",
    "citizensdk_result_get_wallet_account",
    "citizensdk_result_get_wallet_account_count",
    "citizensdk_result_get_wallet_profile",
    "citizensdk_result_get_wallet_state",
    "citizensdk_result_get_wallet_state_account",
    "citizensdk_result_get_default_account_change",
    "citizensdk_result_get_watch_event",
    "citizensdk_result_release",
    "citizensdk_set_active_wallet_account",
    "citizensdk_set_event_callback",
    "citizensdk_sign_wallet_payload",
    "citizensdk_start",
    "citizensdk_stop",
    "citizensdk_submit_extrinsic",
    "citizensdk_subscribe_capability_changes",
    "citizensdk_sync_transaction_history",
    "citizensdk_transaction_execution_cancel",
    "citizensdk_transaction_execution_consume_qr_response",
    "citizensdk_unsubscribe_capability_changes",
    "citizensdk_verify_transaction_at",
    "citizensdk_wallet_word_suggestions",
    "citizensdk_watch_extrinsic",
];

fn rust_exports(source: &str) -> BTreeSet<String> {
    let lines: Vec<_> = source.lines().collect();
    let mut exports = BTreeSet::new();
    for (index, line) in lines.iter().enumerate() {
        if line.trim() != "#[no_mangle]" {
            continue;
        }
        let declaration = lines
            .iter()
            .skip(index + 1)
            .find(|candidate| candidate.contains("fn "))
            .unwrap_or_else(|| panic!("no_mangle without a function declaration"));
        let function = declaration
            .split("fn ")
            .nth(1)
            .and_then(|value| value.split(['(', '<']).next())
            .unwrap_or_else(|| panic!("cannot parse exported declaration: {declaration}"));
        // 宏模板不计作公开符号；禁用分支的实际名称由宏调用单独核对。 / The macro template is not counted as a public symbol; the actual name of the disabled branch is checked separately by the macro call.
        if function == "$name" {
            continue;
        }
        assert!(
            function.starts_with("citizensdk_"),
            "unexpected export {function}"
        );
        assert!(
            exports.insert(function.to_owned()),
            "duplicate export {function}"
        );
    }
    exports
}

#[test]
fn retired_private_view_exports_are_absent() {
    let source = include_str!("../../src/abi/wallet.rs");
    assert!(!source.contains("fn citizensdk_internal_"));
    for name in [
        "citizensdk_private_key_open",
        "citizensdk_private_key_reveal",
        "citizensdk_private_key_cancel",
        "citizensdk_private_key_finish",
    ] {
        assert!(EXPECTED_EXPORTS.contains(&name));
    }
    assert!(!include_str!("../../../include/citizensdk.h").contains("citizensdk_internal_"));
    assert!(!include_str!("../../../include/citizensdk_types.h").contains("citizensdk_internal_"));
}

fn without_block_comments(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(start) = rest.find("/*") {
        output.push_str(&rest[..start]);
        let after_start = &rest[start + 2..];
        let end = after_start
            .find("*/")
            .unwrap_or_else(|| panic!("unterminated C block comment"));
        output.push(' ');
        rest = &after_start[end + 2..];
    }
    output.push_str(rest);
    output
}

fn header_declarations(header: &str) -> BTreeMap<String, String> {
    let uncommented = without_block_comments(header);
    let declarations = uncommented
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let mut exports = BTreeMap::new();
    for raw in declarations.split(';') {
        if !raw.contains("CITIZENSDK_API") {
            continue;
        }
        let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut search = normalized.as_str();
        let mut parsed = None;
        while let Some(start) = search.find("citizensdk_") {
            let candidate = &search[start..];
            let name_len = candidate
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .unwrap_or(candidate.len());
            let name = &candidate[..name_len];
            if candidate[name_len..].trim_start().starts_with('(') {
                parsed = Some(name.to_owned());
                break;
            }
            search = &candidate[name_len..];
        }
        let name =
            parsed.unwrap_or_else(|| panic!("cannot parse public declaration: {normalized}"));
        assert!(
            exports.insert(name.clone(), normalized).is_none(),
            "duplicate header declaration {name}"
        );
    }
    exports
}

// 传输入口在qr特性之外，宏调用只提供实际导出名，预期仍由独立显式清单定义。 / In addition to the qr feature, the transmission entrance only provides the actual export name, and it is expected that it will still be defined by an independent explicit list.
pub(super) fn transport_exports(source: &str) -> BTreeSet<String> {
    let common = source.split_once("#[cfg(feature = \"qr\")]")
        .expect("QR enabled branch must exist").0;
    let mut exports = BTreeSet::new();
    let mut calls = 0;
    for rest in common.split("qr_protocol::export_transport!(").skip(1) {
        calls += 1;
        let arguments = rest.split_once(");").expect("transport macro must close").0;
        let names: Vec<_> = arguments.split(',').map(str::trim).collect();
        assert_eq!(names.len(), 3, "transport macro must expose three functions");
        for name in names {
            assert!(name.starts_with("citizensdk_") && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_'), "invalid transport export {name}");
            assert!(exports.insert(name.to_owned()), "duplicate transport export {name}");
        }
    }
    assert_eq!(calls, 1, "transport macro must have one owner");
    exports
}

fn qr_exports(source: &str) -> BTreeSet<String> {
    let (enabled, disabled) = source.split_once("#[cfg(not(feature = \"qr\"))]")
        .expect("QR implementations must remain mutually exclusive");
    let qr = rust_exports(enabled);
    let mut unavailable = rust_exports(disabled);
    for line in disabled.lines().map(str::trim) {
        if let Some(call) = line.strip_prefix("qr_unavailable!(") {
            let name = call.split_once('(').expect("QR stub must name a function").0;
            assert!(unavailable.insert(name.to_owned()), "duplicate disabled QR export {name}");
        }
    }
    assert_eq!(qr, unavailable, "enabled and disabled QR exports differ");
    let mut qr = qr;
    for export in transport_exports(source) {
        assert!(qr.insert(export.clone()), "duplicate QR export {export}");
    }
    qr
}

#[test]
fn qr_branches_reject_duplicates_and_missing_exports() {
    let source = include_str!("../../src/abi/qr.rs");
    let marker = "#[cfg(not(feature = \"qr\"))]";
    let duplicate = "#[no_mangle]\npub unsafe extern \"C\" fn citizensdk_qr_parse() {}\n";
    let enabled_duplicate = source.replacen(marker, &format!("{duplicate}{marker}"), 1);
    let disabled_duplicate = format!("{source}\n{duplicate}");
    let missing = source.replace("qr_unavailable!(citizensdk_qr_parse(", "qr_unavailable!(citizensdk_qr_unreviewed(");
    for invalid in [enabled_duplicate, disabled_duplicate, missing] {
        assert!(std::panic::catch_unwind(|| qr_exports(&invalid)).is_err());
    }
}

#[test]
fn transport_exports_have_exact_c_and_rust_signatures() {
    let declarations = header_declarations(include_str!("../../../include/citizensdk.h"));
    assert_eq!(declarations["citizensdk_qr_transport_open"],
        "CITIZENSDK_API uint32_t citizensdk_qr_transport_open(uint32_t mode, const uint8_t *input, size_t length)");
    assert_eq!(declarations["citizensdk_qr_transport_step"],
        "CITIZENSDK_API intptr_t citizensdk_qr_transport_step(uint32_t handle, const uint8_t *input, size_t length, uint8_t *output, size_t capacity)");
    assert_eq!(declarations["citizensdk_qr_transport_close"],
        "CITIZENSDK_API void citizensdk_qr_transport_close(uint32_t handle)");
    let _: unsafe extern "C" fn(u32, *const u8, usize) -> u32 = citizensdk::abi::qr::citizensdk_qr_transport_open;
    let _: unsafe extern "C" fn(u32, *const u8, usize, *mut u8, usize) -> isize = citizensdk::abi::qr::citizensdk_qr_transport_step;
    let _: extern "C" fn(u32) = citizensdk::abi::qr::citizensdk_qr_transport_close;
}

#[test]
fn transport_exports_reject_missing_duplicate_and_unreviewed_names() {
    let source = include_str!("../../src/abi/qr.rs");
    let call = "qr_protocol::export_transport!(citizensdk_qr_transport_open, citizensdk_qr_transport_step, citizensdk_qr_transport_close);";
    for invalid in [
        source.replace(call, ""),
        source.replacen(call, &format!("{call}\n{call}"), 1),
        source.replace("citizensdk_qr_transport_step,", "citizensdk_qr_transport_open,"),
    ] {
        assert!(std::panic::catch_unwind(|| qr_exports(&invalid)).is_err());
    }
    let changed = source.replace("citizensdk_qr_transport_step,", "citizensdk_qr_transport_unknown,");
    let exports = qr_exports(&changed);
    let expected: BTreeSet<_> = EXPECTED_EXPORTS.iter().map(|name| (*name).to_owned()).collect();
    assert!(!exports.is_subset(&expected), "unreviewed transport name was accepted");
}

#[test]
fn rust_and_c_publish_exactly_the_reviewed_product_symbols() {
    let expected: BTreeSet<_> = EXPECTED_EXPORTS
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let source = include_str!("../../src/abi/mod.rs");
    let mut rust = rust_exports(source);
    // Android 专用系统证书初始化只供 JNI 内部调用，不扩大跨平台公开 C ABI。 / Android private system certificate initialization is only for JNI internal calls, and does not expand cross-platform public C ABI.
    assert!(source.contains("#[cfg(target_os = \"android\")]\n#[no_mangle]\npub unsafe extern \"C\" fn citizensdk_android_init_tls"));
    assert!(rust.remove("citizensdk_android_init_tls"));
    let wallet = rust_exports(include_str!("../../src/abi/wallet.rs"));
    let qr = qr_exports(include_str!("../../src/abi/qr.rs"));
    let transaction = rust_exports(include_str!("../../src/abi/transaction.rs"));
    for export in wallet {
        assert!(
            rust.insert(export.clone()),
            "duplicate Rust export {export}"
        );
    }
    for export in qr {
        assert!(
            rust.insert(export.clone()),
            "duplicate Rust export {export}"
        );
    }
    for export in transaction {
        assert!(
            rust.insert(export.clone()),
            "duplicate Rust export {export}"
        );
    }
    let presence = rust_exports(include_str!("../../src/wallet/host.rs"));
    for export in presence {
        assert!(
            rust.insert(export.clone()),
            "duplicate Rust export {export}"
        );
    }
    let header: BTreeSet<_> = header_declarations(include_str!("../../../include/citizensdk.h"))
        .into_keys()
        .collect();

    assert_eq!(header.len(), 170, "C declaration count changed");
    assert_eq!(rust, expected, "Rust export set changed");
    assert_eq!(header, expected, "C declaration set changed");
    assert!(!rust.contains("citizensdk_set_default_wallet_account"));
    assert!(!header.contains("citizensdk_set_default_wallet_account"));
}

#[test]
fn product_header_has_only_the_reviewed_mnemonic_crossings() {
    let declarations = header_declarations(include_str!("../../../include/citizensdk.h"));
    let mnemonic_crossings: BTreeSet<_> = declarations
        .iter()
        .filter(|(_, declaration)| declaration.contains("mnemonic"))
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        mnemonic_crossings,
        BTreeSet::from([
            "citizensdk_add_wallet_accounts",
            "citizensdk_add_wallet_accounts_with_algorithm",
            "citizensdk_add_next_wallet_account_with_algorithm",
            "citizensdk_import_wallet",
            "citizensdk_prepared_wallet_copy_mnemonic",
            "citizensdk_add_next_wallet_account",
        ])
    );

    for name in [
        "citizensdk_add_wallet_accounts",
        "citizensdk_add_next_wallet_account",
        "citizensdk_import_wallet",
    ] {
        let declaration = &declarations[name];
        assert!(declaration.contains("citizensdk_bytes_view_t mnemonic"));
        assert!(!declaration.contains("uint8_t *buffer"));
    }

    let copy = &declarations["citizensdk_prepared_wallet_copy_mnemonic"];
    assert!(copy.contains("citizensdk_handle_t handle"));
    assert!(copy.contains("citizensdk_prepared_wallet_handle_t prepared_wallet"));
    assert!(copy.contains("uint8_t *buffer"));
    assert!(copy.contains("uint64_t *out_required"));

    let release = &declarations["citizensdk_prepared_wallet_release"];
    assert!(release.contains("citizensdk_handle_t handle"));
    assert!(release.contains("citizensdk_prepared_wallet_handle_t prepared_wallet"));

    // 同时冻结Rust的准备资源owner；三种导入/追加都使用原受控输入与Core校验。 / At the same time, freeze the reserve resource owner of Rust; all three imports/additions use the original controlled input and Core verification.
    let wallet_source = include_str!("../../src/abi/wallet.rs")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(wallet_source.contains(
        "fn citizensdk_prepared_wallet_copy_mnemonic( handle: CitizenSdkHandle, \
         prepared_wallet: CitizenSdkPreparedWalletHandle,"
    ));
    assert!(wallet_source.contains(
        "fn citizensdk_prepared_wallet_release( handle: CitizenSdkHandle, \
         prepared_wallet: CitizenSdkPreparedWalletHandle,"
    ));
    assert!(wallet_source.contains(
        "fn citizensdk_import_wallet( handle: CitizenSdkHandle, mnemonic: CitizenSdkBytesView,"
    ));
    assert!(wallet_source.contains(
        "fn citizensdk_add_wallet_accounts( handle: CitizenSdkHandle, \
         mnemonic: CitizenSdkBytesView,"
    ));
}

#[test]
fn product_exports_have_no_provider_rpc_or_secret_escape_hatch() {
    let header = include_str!("../../../include/citizensdk.h");
    let declarations = header_declarations(header);
    // 只允许绑定实例与receiver的既定四签名；同名改参数也必须失败。 / Only the established four signatures of the binding instance and the receiver are allowed; the parameter of the same name must also fail.
    assert_eq!(declarations["citizensdk_private_key_open"],
        "CITIZENSDK_API citizensdk_error_code_t citizensdk_private_key_open( citizensdk_handle_t handle, const citizensdk_account_id_t *account_id, const citizensdk_private_key_receiver_v1_t *receiver, uint64_t *out_secret_id, citizensdk_request_id_t *out_request_id)");
    for name in [
        "citizensdk_private_key_reveal",
        "citizensdk_private_key_cancel",
        "citizensdk_private_key_finish",
    ] {
        assert_eq!(declarations[name],
            format!("CITIZENSDK_API citizensdk_error_code_t {name}( citizensdk_handle_t handle, uint64_t secret_id)"));
    }
    let exported_surface = declarations
        .iter()
        // 仅既定四项receiver允许私钥词项，下面独立核对完整签名，不能按前缀放行。 / Only the established four receivers allow private key terms, and the complete signature is checked independently below, and cannot be released by prefix.
        .filter(|(name, _)| {
            ![
                "citizensdk_private_key_open",
                "citizensdk_private_key_reveal",
                "citizensdk_private_key_cancel",
                "citizensdk_private_key_finish",
            ]
            .contains(&name.as_str())
        })
        .map(|(name, declaration)| format!("{name} {declaration}"))
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase();

    for forbidden in [
        "private_key",
        "mini_secret",
        "rpc_method",
        "json_rpc",
        "raw_rpc",
        "smoldot_",
        "citizen_sr25519_",
        "account_crypto_",
        "export_secret",
        "get_secret",
    ] {
        assert!(
            !exported_surface.contains(forbidden),
            "forbidden public escape hatch {forbidden}"
        );
    }
    assert!(!header.contains("smoldot.h"));
    assert!(
        !declarations
            .keys()
            .any(|name| name.contains("signed_extrinsic") && name.contains("result")),
        "signed extrinsic result export is forbidden"
    );

    let types = include_str!("../../../include/citizensdk_types.h");
    assert!(types.contains("CITIZENSDK_CAPABILITY_COUNT 10U"));
    for retired in [
        "CITIZENSDK_HOST_SECRET_ACCOUNT_MINI_SECRET",
        "citizensdk_host_secret_ref_v1",
        "citizensdk_host_hash32",
    ] {
        assert!(
            !types.contains(retired),
            "retired Host business identity: {retired}"
        );
    }
    assert!(!types.contains("UINT32_C("));
    assert!(!types.contains("INT32_C("));
}

#[test]
fn private_metadata_symbols_have_one_fixed_owner() {
    let source = include_str!("../../src/store/sqlite.rs");
    let expected = BTreeSet::from([
        "citizensdk_store_generation",
        "citizensdk_store_generations",
        "citizensdk_store_object",
    ]);
    let actual = source
        .lines()
        .filter_map(|line| line.strip_prefix("pub unsafe extern \"C\" fn "))
        .filter_map(|line| line.split('(').next())
        .filter(|name| name.starts_with("citizensdk_"))
        .collect::<BTreeSet<_>>();
    assert_eq!(actual, expected);
    for name in expected {
        assert!(!include_str!("../../../include/citizensdk.h").contains(name));
    }
}

#[test]
fn compiled_c_assertions_cover_the_independent_public_function_set() {
    let table = include_str!("c.c");
    let names = table
        .split("ABI_FUNCTION(")
        .skip(1)
        .filter_map(|value| value.split(',').next())
        .map(str::trim)
        .filter(|name| name.starts_with("citizensdk_"))
        .collect::<BTreeSet<_>>();
    let auxiliary = BTreeSet::from([
        "citizensdk_dart_api_major", "citizensdk_dart_emit",
        "citizensdk_qr_image_decode_luminance", "citizensdk_qr_image_decode_luminance_all",
        "citizensdk_qr_image_encode_text", "citizensdk_qr_image_zxing_version",
    ]);
    assert_eq!(names.intersection(&auxiliary).copied().collect::<BTreeSet<_>>(), auxiliary);
    let names = names.difference(&auxiliary).copied().collect::<BTreeSet<_>>();
    let expected = EXPECTED_EXPORTS.into_iter().collect::<BTreeSet<_>>();
    assert_eq!(names, expected);
}

}

mod wallet_abi_contract {
//! 验证钱包二维码公开符号、数据布局及秘密跨界限制。 / Verify the wallet QR code public symbol, data layout and secret cross-border restrictions.

use std::collections::BTreeSet;
use std::mem::align_of;
use std::mem::size_of;

use citizensdk::abi::value::CitizenSdkAccountBalanceInfo;
use citizensdk::abi::value::CitizenSdkAccountId;
use citizensdk::abi::value::CitizenSdkAccountNonceInfo;
use citizensdk::abi::value::CitizenSdkFeeSnapshotInfo;
use citizensdk::abi::value::CitizenSdkHostBoolResultV1;
use citizensdk::abi::value::CitizenSdkHostBytesResultV1;
use citizensdk::abi::value::CitizenSdkHostId128;
use citizensdk::abi::value::CitizenSdkHostSecretVaultV1;
use citizensdk::abi::value::CitizenSdkHostStatusResultV1;
use citizensdk::abi::value::CitizenSdkHostVaultAvailabilityResultV1;
use citizensdk::abi::value::CitizenSdkHostWalletKeyRefV1;
use citizensdk::abi::value::CitizenSdkMutableBytesView;
use citizensdk::abi::value::CitizenSdkPreparedWalletInfo;
use citizensdk::abi::value::CitizenSdkResultKind;
use citizensdk::abi::value::CitizenSdkTransactionHistoryPageInfo;
use citizensdk::abi::value::CitizenSdkTransactionHistoryRecordInfo;
use citizensdk::abi::value::CitizenSdkU128;
use citizensdk::abi::value::CitizenSdkWalletAccountInfo;
use citizensdk::abi::value::CitizenSdkWalletProfileInfo;
use citizensdk::abi::value::CitizenSdkWalletStateAccountInfo;
use citizensdk::abi::value::CitizenSdkWalletStateInfo;

fn rust_exports(source: &str) -> BTreeSet<String> {
    let lines: Vec<_> = source.lines().collect();
    let mut exports = BTreeSet::new();
    for (index, line) in lines.iter().enumerate() {
        if line.trim() != "#[no_mangle]" {
            continue;
        }
        let declaration = lines
            .iter()
            .skip(index + 1)
            .find(|candidate| candidate.contains("fn "))
            .unwrap_or_else(|| panic!("no_mangle without function declaration"));
        let name = declaration
            .split("fn ")
            .nth(1)
            .and_then(|value| value.split(['(', '<']).next())
            .unwrap_or_else(|| panic!("cannot parse export: {declaration}"));
        if name == "$name" {
            continue; // 裁剪构建的宏模板不是额外公开符号。 / The macro template constructed by cropping is not an additional public symbol.
        }
        assert!(exports.insert(name.to_owned()), "duplicate export {name}");
    }
    exports
}

fn header_functions(header: &str) -> BTreeSet<String> {
    let bytes = header.as_bytes();
    let mut functions = BTreeSet::new();
    let mut offset = 0;
    while let Some(relative) = header[offset..].find("citizensdk_") {
        let start = offset + relative;
        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_lowercase()
                || bytes[end].is_ascii_digit()
                || bytes[end] == b'_')
        {
            end += 1;
        }
        let following = header[end..].trim_start();
        if following.starts_with('(') {
            functions.insert(header[start..end].to_owned());
        }
        offset = end.max(start + 1);
    }
    functions
}

#[test]
fn base_wallet_and_qr_exports_are_exact_and_disjoint() {
    let source = include_str!("../../src/abi/mod.rs");
    let mut base = rust_exports(source);
    // Android 系统证书初始化仅是 JNI 内部符号，不能混入钱包/QR 的公开 ABI 计数。 / Android system certificate initialization is only an internal symbol of JNI and cannot be mixed into the public ABI count of the wallet/QR.
    assert!(source.contains("#[cfg(target_os = \"android\")]\n#[no_mangle]\npub unsafe extern \"C\" fn citizensdk_android_init_tls"));
    assert!(base.remove("citizensdk_android_init_tls"));
    let wallet = rust_exports(include_str!("../../src/abi/wallet.rs"));
    let source = include_str!("../../src/abi/qr.rs");
    let (enabled, disabled) = source.split_once("#[cfg(not(feature = \"qr\"))]")
        .expect("QR implementations must remain mutually exclusive");
    let qr = rust_exports(enabled);
    let mut unavailable = rust_exports(disabled);
    for line in disabled.lines().map(str::trim) {
        if let Some(call) = line.strip_prefix("qr_unavailable!(") {
            let name = call.split_once('(').expect("QR stub must name a function").0;
            assert!(unavailable.insert(name.to_owned()), "duplicate disabled QR export {name}");
        }
    }
    assert_eq!(qr, unavailable, "enabled and disabled QR exports differ");
    // 钱包、账户编解码和交易事件工具按同一 170 项公开 C 符号集合核对。 / Wallets, account encoding and decoding and transaction event tools are checked according to the same 170 public C symbol collections.
    assert_eq!(base.len(), 69);
    for symbol in [
        "citizensdk_account_id_decode",
        "citizensdk_account_id_encode",
        "citizensdk_cc58_decode",
        "citizensdk_cc58_encode",
        "citizensdk_cc58_prefix",
        "citizensdk_decode_system_events",
        "citizensdk_hash_extrinsic",
    ] {
        assert!(
            base.contains(symbol),
            "missing base ABI symbol: {symbol}"
        );
    }
    assert_eq!(wallet.len(), 74);
    assert_eq!(qr.len(), 13);
    let mut qr = qr;
    for export in super::symbol_contract::transport_exports(source) {
        assert!(qr.insert(export.clone()), "duplicate QR export {export}");
    }
    assert_eq!(qr.len(), 16);
    assert!(base.is_disjoint(&wallet));
    assert!(base.is_disjoint(&qr));
    assert!(wallet.is_disjoint(&qr));

    let expected_wallet: BTreeSet<_> = [
        "citizensdk_add_next_wallet_account_with_algorithm",
        "citizensdk_add_wallet_accounts_with_algorithm",
        "citizensdk_default_account_algorithm",
        "citizensdk_add_next_wallet_account",
        "citizensdk_delete_diagnostic_wallet",
        "citizensdk_encode_signing_payload",
        "citizensdk_private_key_cancel",
        "citizensdk_private_key_finish",
        "citizensdk_private_key_open",
        "citizensdk_private_key_reveal",
        "citizensdk_rename_diagnostic_wallet",
        "citizensdk_rename_wallet",
        "citizensdk_repair_hot_wallet",
        "citizensdk_set_active_wallet",
        "citizensdk_sign_and_delete_wallet",
        "citizensdk_validate_wallet_input",
        "citizensdk_wallet_profile_copy_name",
        "citizensdk_wallet_state_copy_diagnostic_text",
        "citizensdk_wallet_state_get_active_wallet",
        "citizensdk_wallet_state_get_diagnostic_at",
        "citizensdk_wallet_state_get_diagnostic_cleanup_account",
        "citizensdk_wallet_state_get_diagnostic_count",
        "citizensdk_wallet_state_get_initialization",
        "citizensdk_chain_codec",
        "citizensdk_get_finalized_block_range",
        "citizensdk_result_get_block_range",
        "citizensdk_wallet_state_retain",
        "citizensdk_wallet_state_get_removed_account",
        "citizensdk_wallet_word_suggestions",
        "citizensdk_get_genesis_hash",
        "citizensdk_get_finalized_account_balances",
        "citizensdk_get_finalized_account_balance",
        "citizensdk_get_account_nonce",
        "citizensdk_get_best_fee_snapshot",
        "citizensdk_get_wallet_profile",
        "citizensdk_get_wallet_state",
        "citizensdk_import_cold_account_id",
        "citizensdk_import_cold_account_cc58",
        "citizensdk_reorder_wallet_accounts_without_default_change",
        "citizensdk_rename_account",
        "citizensdk_delete_account",
        "citizensdk_prepare_wallet_creation",
        "citizensdk_prepared_wallet_copy_mnemonic",
        "citizensdk_prepared_wallet_release",
        "citizensdk_commit_wallet_creation",
        "citizensdk_import_wallet",
        "citizensdk_add_wallet_accounts",
        "citizensdk_set_active_wallet_account",
        "citizensdk_rename_wallet_account",
        "citizensdk_delete_wallet_account",
        "citizensdk_delete_wallet",
        "citizensdk_reconcile_wallet_cleanup",
        "citizensdk_sign_wallet_payload",
        "citizensdk_begin_signing",
        "citizensdk_consume_external_signature",
        "citizensdk_cancel_signing_session",
        "citizensdk_begin_default_account_change",
        "citizensdk_consume_default_account_change",
        "citizensdk_result_get_account_balance",
        "citizensdk_result_get_account_balance_count",
        "citizensdk_result_get_account_balance_at",
        "citizensdk_result_get_account_nonce",
        "citizensdk_result_get_fee_snapshot",
        "citizensdk_result_estimate_fee",
        "citizensdk_result_get_wallet_profile",
        "citizensdk_result_get_wallet_state",
        "citizensdk_result_get_wallet_state_account",
        "citizensdk_result_get_wallet_account_count",
        "citizensdk_result_get_wallet_account",
        "citizensdk_result_get_signature",
        "citizensdk_result_get_signature_bytes",
        "citizensdk_result_get_signing_outcome",
        "citizensdk_result_get_default_account_change",
        "citizensdk_result_get_prepared_wallet",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(wallet, expected_wallet);

    let transaction = rust_exports(include_str!("../../src/abi/transaction.rs"));
    let expected_transaction: BTreeSet<_> = [
        "citizensdk_prepare_transaction",
        "citizensdk_prepared_transaction_release",
        "citizensdk_result_get_prepared_transaction",
        "citizensdk_execute_prepared_transaction",
        "citizensdk_transaction_execution_consume_qr_response",
        "citizensdk_transaction_execution_cancel",
        "citizensdk_result_get_transaction_execution",
        "citizensdk_get_transaction_history",
        "citizensdk_sync_transaction_history",
        "citizensdk_result_get_transaction_history_page",
        "citizensdk_result_get_transaction_history_record",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(transaction, expected_transaction);

    let presence = rust_exports(include_str!("../../src/wallet/host.rs"));
    assert!(presence.is_empty());
    assert!(presence.is_disjoint(&base));
    assert!(presence.is_disjoint(&wallet));
    assert!(presence.is_disjoint(&qr));
    assert!(presence.is_disjoint(&transaction));
    let header = header_functions(include_str!("../../../include/citizensdk.h"));
    let all: BTreeSet<_> = base
        .union(&wallet)
        .chain(qr.iter())
        .chain(transaction.iter())
        .chain(presence.iter())
        .cloned()
        .collect();
    assert_eq!(header, all);
}

#[test]
fn new_exports_allow_only_the_reviewed_receiver_not_raw_rpc_or_secret_getters() {
    let wallet = rust_exports(include_str!("../../src/abi/wallet.rs"));
    for symbol in wallet {
        if [
            "citizensdk_private_key_open",
            "citizensdk_private_key_reveal",
            "citizensdk_private_key_cancel",
            "citizensdk_private_key_finish",
        ]
        .contains(&symbol.as_str())
        {
            continue; // 四入口的精确签名和receiver布局由C/符号合同另行冻结。 / The precise signature and receiver layout of the fourth entrance are separately frozen by the C/symbol contract.
        }
        for forbidden in [
            "rpc",
            "private_key",
            "mini_secret",
            "raw_signer",
            "signed_extrinsic",
        ] {
            assert!(!symbol.contains(forbidden), "forbidden export {symbol}");
        }
    }
}

#[test]
fn appended_result_values_and_portable_product_layouts_are_frozen() {
    assert_eq!(CitizenSdkResultKind::AccountBalance as u32, 9);
    assert_eq!(CitizenSdkResultKind::AccountNonce as u32, 10);
    assert_eq!(CitizenSdkResultKind::FeeSnapshot as u32, 11);
    assert_eq!(CitizenSdkResultKind::WalletProfile as u32, 12);
    assert_eq!(CitizenSdkResultKind::WalletAccounts as u32, 13);
    assert_eq!(CitizenSdkResultKind::Signature as u32, 14);
    assert_eq!(CitizenSdkResultKind::PreparedWallet as u32, 15);
    assert_eq!(CitizenSdkResultKind::TransactionHistoryPage as u32, 17);
    assert_eq!(CitizenSdkResultKind::AccountBalances as u32, 18);
    assert_eq!(CitizenSdkResultKind::QrReview as u32, 19);
    assert_eq!(CitizenSdkResultKind::QrSigned as u32, 20);
    assert_eq!(CitizenSdkResultKind::WalletState as u32, 21);
    // 复合准备仅追加31，既有结果编号保持不变。 / Only 31 will be added to the compound preparation, and the existing result number will remain unchanged.
    assert!(include_str!("../../../include/citizensdk_types.h")
        .contains("#define CITIZENSDK_RESULT_ACCOUNT_BALANCES 18U"));

    assert_eq!(size_of::<CitizenSdkU128>(), 16);
    assert_eq!(align_of::<CitizenSdkU128>(), 8);
    assert_eq!(size_of::<CitizenSdkAccountId>(), 32);
    assert_eq!(size_of::<CitizenSdkAccountBalanceInfo>(), 144);
    assert_eq!(size_of::<CitizenSdkAccountNonceInfo>(), 104);
    assert_eq!(size_of::<CitizenSdkFeeSnapshotInfo>(), 120);
    assert_eq!(size_of::<CitizenSdkWalletProfileInfo>(), 96);
    assert_eq!(size_of::<CitizenSdkWalletAccountInfo>(), 72);
    assert_eq!(size_of::<CitizenSdkWalletStateInfo>(), 64);
    assert_eq!(size_of::<CitizenSdkWalletStateAccountInfo>(), 88);
    assert_eq!(size_of::<CitizenSdkPreparedWalletInfo>(), 16);
    assert_eq!(size_of::<CitizenSdkTransactionHistoryPageInfo>(), 40);
    assert_eq!(size_of::<CitizenSdkTransactionHistoryRecordInfo>(), 336);
}

#[test]
fn chain_query_sources_keep_one_engine_path_and_no_wallet_probe_or_secret_dependency() {
    let source = include_str!("../../src/abi/wallet.rs");
    let genesis = source
        .split("pub unsafe extern \"C\" fn citizensdk_get_genesis_hash(")
        .nth(1)
        .unwrap_or_else(|| panic!("missing genesis entry"))
        .split("#[no_mangle]")
        .next()
        .unwrap_or_default();
    assert!(genesis.contains("runtime.engine().genesis_hash()?"));
    assert!(!genesis.contains("refresh_provider_capabilities"));
    assert!(!genesis.contains("accept_and_write"));
    let balances = source
        .split("pub unsafe extern \"C\" fn citizensdk_get_finalized_account_balances(")
        .nth(1)
        .unwrap_or_else(|| panic!("missing batch entry"))
        .split("#[no_mangle]")
        .next()
        .unwrap_or_default();
    assert!(balances.contains("accept_and_write(runtime, out_request_id"));
    assert!(balances.contains("runtime.engine().finalized_account_balances(accounts)"));
    assert!(balances.contains("account_count == 0"));
    assert!(balances.contains("if !accounts.is_empty()"));
    assert!(balances.contains("runtime.refresh_chain_readiness()?"));
    for forbidden in [
        "refresh_provider_capabilities",
        "wallet_profile",
        "secret_vault",
        "get_storage",
        "requests::accept(",
    ] {
        assert!(
            !balances.contains(forbidden),
            "batch entry must not bypass Engine: {forbidden}"
        );
    }
    for (symbol, accessor) in [
        (
            "citizensdk_result_get_account_balance_count",
            "ownership::account_balance_count(result)?",
        ),
        (
            "citizensdk_result_get_account_balance_at",
            "ownership::account_balance_at(result, index)?",
        ),
    ] {
        let declaration = format!("pub unsafe extern \"C\" fn {symbol}(");
        let projection = source
            .split(declaration.as_str())
            .nth(1)
            .unwrap_or_else(|| panic!("missing batch projection"))
            .split("#[no_mangle]")
            .next()
            .unwrap_or_default();
        assert!(projection.contains(accessor));
        assert!(
            !projection.contains("ownership::get("),
            "per-item read must not clone the complete batch"
        );
    }
}

#[test]
fn host_v1_layout_matches_the_c_header_contract() {
    assert_eq!(size_of::<CitizenSdkMutableBytesView>(), 16);
    assert_eq!(size_of::<CitizenSdkHostId128>(), 16);
    assert_eq!(size_of::<CitizenSdkHostWalletKeyRefV1>(), 32);
    assert_eq!(size_of::<CitizenSdkHostStatusResultV1>(), 24);
    assert_eq!(size_of::<CitizenSdkHostBoolResultV1>(), 32);
    assert_eq!(size_of::<CitizenSdkHostVaultAvailabilityResultV1>(), 24);
    assert_eq!(size_of::<CitizenSdkHostBytesResultV1>(), 40);
    assert_eq!(size_of::<CitizenSdkHostSecretVaultV1>(), 80);
}

#[test]
fn header_exposes_mutable_dek_output_but_no_plaintext_completion_kind() {
    let types = include_str!("../../../include/citizensdk_types.h");
    assert!(types.contains("citizensdk_mutable_bytes_view_t plaintext_dek_out"));
    assert!(types.contains("CITIZENSDK_HOST_BYTES_WRAPPED_DEK"));
    assert!(!types.contains("HOST_BYTES_PLAINTEXT_DEK"));
    assert!(!types.contains("host_sign"));
}

#[test]
fn module_validation_rejects_invalid_or_uncompiled_combinations() {
    use {citizensdk::abi::citizensdk_validate_modules, citizensdk::abi::value::CitizenSdkErrorCode};
    use citizensdk::capability::Modules;
    for bits in [
        0,
        64,
        Modules::ALL | 64,
        Modules::TRANSACTIONS,
        Modules::HISTORY,
    ] {
        assert_eq!(
            citizensdk_validate_modules(bits),
            CitizenSdkErrorCode::InvalidArgument.as_i32()
        );
    }
    let compiled = (if cfg!(feature = "wallet") {
        Modules::WALLET
    } else {
        0
    }) | (if cfg!(feature = "signing") {
        Modules::SIGNING
    } else {
        0
    }) | (if cfg!(feature = "chain") {
        Modules::CHAIN
    } else {
        0
    }) | (if cfg!(feature = "transactions") {
        Modules::TRANSACTIONS
    } else {
        0
    }) | (if cfg!(feature = "history") {
        Modules::HISTORY
    } else {
        0
    }) | (if cfg!(feature = "qr") { Modules::QR } else { 0 });
    for bits in [
        Modules::WALLET,
        Modules::SIGNING,
        Modules::CHAIN,
        Modules::CHAIN | Modules::TRANSACTIONS,
        Modules::CHAIN | Modules::HISTORY,
        Modules::QR,
        Modules::QR | Modules::SIGNING | Modules::CHAIN,
        Modules::ALL,
    ] {
        let expected = if bits & !compiled == 0 {
            CitizenSdkErrorCode::Ok
        } else {
            CitizenSdkErrorCode::Unsupported
        };
        assert_eq!(citizensdk_validate_modules(bits), expected.as_i32());
    }
}

#[cfg(feature = "signing")]
#[test]
#[expect(
    unsafe_code,
    reason = "公开C ABI测试必须跨raw-pointer边界，借用存续与长度由本用例固定"
)]
fn pure_signature_verification_needs_no_wallet_vault_or_chain_instance() {
    use citizensdk::{
        abi::citizensdk_verify_signature,
        abi::value::{CitizenSdkBytesView, CitizenSdkErrorCode},
    };
    fn bytes(value: &str) -> Vec<u8> {
        value
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| {
                let pair = std::str::from_utf8(pair).expect("公开金标为ASCII");
                u8::from_str_radix(pair, 16).expect("公开金标为hex")
            })
            .collect()
    }
    fn view(value: &[u8]) -> CitizenSdkBytesView {
        CitizenSdkBytesView {
            data: value.as_ptr(),
            len: value.len() as u64,
        }
    }
    // 只读取既有公开交易金标的公钥、消息和签名，不导入或生成私钥。 / Only read the public key, message and signature of the existing public transaction golden fixtures, and do not import or generate private key.
    let vector: serde_json::Value =
        serde_json::from_str(include_str!("../transfer.json"))
            .expect("公开金标JSON");
    let public_key = bytes(vector["transfer"]["source_account_id"].as_str().unwrap());
    let account = CitizenSdkAccountId {
        bytes: public_key.try_into().expect("32字节公钥"),
    };
    let signature = bytes(
        vector["public_test_signature"]["signature"]
            .as_str()
            .unwrap(),
    );
    let mut message = bytes(vector["expected"]["signing_message"].as_str().unwrap());
    let mut valid = 0;
    // SAFETY: 公开夹具字节与输出在每次同步调用期间存续；短签名仍必须由生产入口拒绝。 / SAFETY: Public fixtures bytes and outputs survive during each synchronous call; short signatures must still be rejected by the production entrance.
    unsafe {
        assert_eq!(
            citizensdk_verify_signature(&account, view(&signature), view(&message), &mut valid),
            CitizenSdkErrorCode::Ok.as_i32()
        );
        assert_eq!(valid, 1);
        message[0] ^= 1;
        assert_eq!(
            citizensdk_verify_signature(&account, view(&signature), view(&message), &mut valid),
            CitizenSdkErrorCode::Ok.as_i32()
        );
        assert_eq!(valid, 0);
        assert_eq!(
            citizensdk_verify_signature(
                &account,
                view(&signature[..63]),
                view(&message),
                &mut valid
            ),
            CitizenSdkErrorCode::InvalidArgument.as_i32()
        );
    }
}

#[cfg(feature = "signing")]
#[test]
#[expect(
    unsafe_code,
    reason = "验证公开C入口拒绝缺失宿主表，全部非空指针均指向本用例存续对象"
)]
fn local_signing_create_rejects_absent_or_partial_secure_resources() {
    use citizensdk::{
        abi::citizensdk_create,
        abi::value::{CitizenSdkCreateOptions, CitizenSdkErrorCode},
    };
    use citizensdk::capability::Modules;
    let empty = citizensdk::abi::value::CitizenSdkBytesView {
        data: std::ptr::null(),
        len: 0,
    };
    let options = CitizenSdkCreateOptions {
        struct_size: size_of::<CitizenSdkCreateOptions>() as u32,
        abi_version: citizensdk::abi::value::CITIZENSDK_ABI_VERSION,
        country_code: citizensdk::abi::value::CitizenSdkBytesView {data:b"CN".as_ptr(),len:2},
        network_config: citizensdk::abi::value::CitizenSdkBytesView {data:include_bytes!("../../../chains/citizenchain-cn.json").as_ptr(),len:include_bytes!("../../../chains/citizenchain-cn.json").len() as u64},
        system_name: empty,
        system_version: empty,
    };
    let mut handle = 0;
    // SAFETY: options和输出指针有效；空宿主表明确表示未提供资源，必须拒绝。 / SAFETY: options and output pointers are valid; the empty host table clearly indicates that no resources are provided and must be rejected.
    unsafe {
        assert_eq!(
            citizensdk_create(&options, Modules::SIGNING, std::ptr::null(), &mut handle),
            CitizenSdkErrorCode::InvalidArgument.as_i32()
        );
    }
    assert_eq!(handle, 0);
    let secure = citizensdk::abi::value::CitizenSdkStoreV1 {
        struct_size: size_of::<citizensdk::abi::value::CitizenSdkStoreV1>() as u32,
        abi_version: citizensdk::abi::value::CITIZENSDK_ABI_VERSION,
        context: std::ptr::null_mut(),
        run: None,
        execute: None,
        query: None,
        begin: None,
        end: None,
        wal: None,
    };
    let stores = citizensdk::abi::value::CitizenSdkStoresV1 {
        struct_size: size_of::<citizensdk::abi::value::CitizenSdkStoresV1>() as u32,
        abi_version: citizensdk::abi::value::CITIZENSDK_ABI_VERSION,
        public: std::ptr::null(),
        secure: &secure,
        vault: std::ptr::null(),
            scope: citizensdk::abi::value::CitizenSdkBytesView {data:b"citizenchain-cn-18847a5dfd263272f2e7727836fe6582f8c4463ff48609df7b96d5e4d9dd24dd/legacy".as_ptr(),len:87},
    };
    // SAFETY: 非空表在调用期间可读；缺失回调必须在接纳前拒绝，绝不执行。 / SAFETY: The non-empty table can be read during the call; the missing callback must be rejected before acceptance and will never be executed.
    unsafe {
        assert_eq!(
            citizensdk_create(&options, Modules::SIGNING, &stores, &mut handle),
            CitizenSdkErrorCode::InvalidArgument.as_i32()
        );
    }
    assert_eq!(handle, 0);
}

}
