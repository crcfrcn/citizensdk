//! 验证能力探测完整性、依赖关闭、显式原因及语义修订。 / Verification ability detection integrity, dependency shutdown, explicit cause and semantic revision.

use citizensdk::capability::resolve_capabilities;
use citizensdk::capability::CapabilityName;
use citizensdk::capability::CapabilityReason;
use citizensdk::capability::CapabilitySnapshot;
use citizensdk::capability::CapabilityProbe;
use citizensdk::capability::CapabilityTracker;

fn all_ready() -> Vec<CapabilityProbe> {
    CapabilityName::ALL
        .into_iter()
        .map(CapabilityProbe::ready)
        .collect()
}

fn probe_mut(probes: &mut [CapabilityProbe], name: CapabilityName) -> &mut CapabilityProbe {
    match probes.iter_mut().find(|probe| probe.name == name) {
        Some(probe) => probe,
        None => panic!("missing probe: {}", name.as_str()),
    }
}

#[test]
fn chain_read_failure_closes_chain_dependent_capabilities() {
    let mut probes = all_ready();
    let chain = probe_mut(&mut probes, CapabilityName::ChainRead);
    chain.runtime_ready = false;
    chain.not_ready_reason = Some(CapabilityReason::ChainUnsynced);

    let snapshot = match resolve_capabilities(7, probes) {
        Ok(snapshot) => snapshot,
        Err(error) => panic!("capability resolution failed: {error}"),
    };
    assert_eq!(snapshot.revision(), 7);
    assert_eq!(snapshot.statuses().len(), 10);
    assert_eq!(
        snapshot
            .status(CapabilityName::ChainRead)
            .and_then(|status| status.reason()),
        Some(CapabilityReason::ChainUnsynced)
    );
    for dependent in [
        CapabilityName::TransactionBuild,
        CapabilityName::TransactionSubmit,
        CapabilityName::TransactionVerify,
        CapabilityName::History,
        CapabilityName::BackgroundSync,
    ] {
        let status = match snapshot.status(dependent) {
            Some(status) => status,
            None => panic!("missing status: {}", dependent.as_str()),
        };
        assert!(!status.is_ready());
        assert_eq!(status.reason(), Some(CapabilityReason::DependencyNotReady));
    }
    assert!(snapshot
        .status(CapabilityName::WalletProfile)
        .is_some_and(|status| status.is_ready()));
}

#[test]
fn signing_requires_device_security_but_not_wallet_management() {
    let mut probes = all_ready();
    probe_mut(&mut probes, CapabilityName::TransactionBuild).enabled = false;
    probe_mut(&mut probes, CapabilityName::WalletProfile).enabled = false;
    probe_mut(&mut probes, CapabilityName::HardwareVault).supported = false;
    probe_mut(&mut probes, CapabilityName::UserAuthentication).supported = false;

    let snapshot = match resolve_capabilities(8, probes) {
        Ok(snapshot) => snapshot,
        Err(error) => panic!("capability resolution failed: {error}"),
    };
    assert!(snapshot
        .status(CapabilityName::TransactionSubmit)
        .is_some_and(|status| status.is_ready()));
    assert!(!snapshot
        .status(CapabilityName::LocalSigning)
        .is_some_and(|status| status.is_ready()));
    assert!(!snapshot
        .status(CapabilityName::HardwareVault)
        .is_some_and(|status| status.is_ready()));
}

#[test]
fn duplicate_or_missing_probes_fail_closed() {
    let mut probes = all_ready();
    let _ = probes.pop();
    assert!(resolve_capabilities(1, probes).is_err());

    let mut duplicate = all_ready();
    duplicate[9].name = CapabilityName::ChainRead;
    assert!(resolve_capabilities(2, duplicate).is_err());
}

#[test]
fn unavailable_probe_preserves_an_explicit_not_ready_reason() {
    let mut probes = all_ready();
    let wallet = probe_mut(&mut probes, CapabilityName::WalletProfile);
    wallet.available = false;
    wallet.runtime_ready = false;
    wallet.not_ready_reason = Some(CapabilityReason::DependencyNotReady);
    let snapshot = resolve_capabilities(9, probes)
        .unwrap_or_else(|error| panic!("capability resolution failed: {error}"));
    assert_eq!(
        snapshot
            .status(CapabilityName::WalletProfile)
            .and_then(|status| status.reason()),
        Some(CapabilityReason::DependencyNotReady)
    );
}

#[test]
fn tracker_advances_only_for_a_complete_semantic_change() {
    let mut tracker = CapabilityTracker::new();
    assert!(tracker.current().is_none());

    let first = match tracker.update(all_ready()) {
        Ok(snapshot) => snapshot,
        Err(error) => panic!("initial capability update failed: {error}"),
    };
    assert_eq!(first.revision(), 1);

    let unchanged = match tracker.update(all_ready()) {
        Ok(snapshot) => snapshot,
        Err(error) => panic!("unchanged capability update failed: {error}"),
    };
    assert_eq!(unchanged.revision(), 1);

    let mut changed = all_ready();
    let history = probe_mut(&mut changed, CapabilityName::History);
    history.runtime_ready = false;
    history.not_ready_reason = Some(CapabilityReason::StorageUnavailable);
    let second = match tracker.update(changed) {
        Ok(snapshot) => snapshot,
        Err(error) => panic!("changed capability update failed: {error}"),
    };
    assert_eq!(second.revision(), 2);
    assert_eq!(
        second
            .status(CapabilityName::History)
            .and_then(|status| status.reason()),
        Some(CapabilityReason::StorageUnavailable)
    );

    let mut invalid = all_ready();
    let _ = invalid.pop();
    assert!(tracker.update(invalid).is_err());
    assert_eq!(tracker.current().map(CapabilitySnapshot::revision), Some(2));
}

#[test]
fn disabling_wallet_management_does_not_disable_signing() {
    let mut probes = all_ready();
    probe_mut(&mut probes, CapabilityName::WalletProfile).enabled = false;
    let snapshot = resolve_capabilities(1, probes).expect("完整能力合同");
    assert!(snapshot
        .status(CapabilityName::LocalSigning)
        .unwrap()
        .is_ready());
}

#[cfg(test)]
mod contract {
    //! 能力名称闭集、完整快照和状态不变量。 / Capability name closed set, complete snapshot and status invariable.

    use citizensdk::capability::CapabilityName;
    use citizensdk::capability::CapabilityReason;
    use citizensdk::capability::CapabilitySnapshot;
    use citizensdk::capability::CapabilityStatus;

    fn ready_statuses() -> Vec<CapabilityStatus> {
        CapabilityName::ALL
            .into_iter()
            .map(CapabilityStatus::ready)
            .collect()
    }

    #[test]
    fn capability_names_are_the_exact_public_contract() {
        let names: Vec<_> = CapabilityName::ALL
            .into_iter()
            .map(CapabilityName::as_str)
            .collect();
        assert_eq!(
            names,
            vec![
                "CHAIN_READ",
                "TRANSACTION_BUILD",
                "TRANSACTION_SUBMIT",
                "TRANSACTION_VERIFY",
                "WALLET_PROFILE",
                "LOCAL_SIGNING",
                "HARDWARE_VAULT",
                "USER_AUTHENTICATION",
                "HISTORY",
                "BACKGROUND_SYNC",
            ]
        );
    }

    #[test]
    fn capability_snapshot_is_complete_unique_and_revisioned() {
        let snapshot = match CapabilitySnapshot::try_new(17, ready_statuses()) {
            Ok(value) => value,
            Err(error) => panic!("完整能力快照被拒绝: {error}"),
        };
        assert_eq!(snapshot.revision(), 17);
        assert_eq!(snapshot.statuses().len(), 10);
        assert!(snapshot
            .status(CapabilityName::TransactionVerify)
            .is_some_and(CapabilityStatus::is_ready));

        let mut missing = ready_statuses();
        assert!(missing.pop().is_some());
        assert!(CapabilitySnapshot::try_new(18, missing).is_err());

        let mut duplicate = ready_statuses();
        duplicate[9] = CapabilityStatus::ready(CapabilityName::ChainRead);
        assert!(CapabilitySnapshot::try_new(19, duplicate).is_err());
    }

    #[test]
    fn ready_and_not_ready_states_cannot_be_ambiguous() {
        assert!(CapabilityStatus::try_new(
            CapabilityName::HardwareVault,
            true,
            true,
            true,
            true,
            Some(CapabilityReason::VaultLocked),
        )
        .is_err());
        assert!(CapabilityStatus::try_new(
            CapabilityName::HardwareVault,
            true,
            false,
            true,
            false,
            None,
        )
        .is_err());

        let unavailable = match CapabilityStatus::try_new(
            CapabilityName::HardwareVault,
            true,
            false,
            true,
            false,
            Some(CapabilityReason::DeviceUnavailable),
        ) {
            Ok(value) => value,
            Err(error) => panic!("合法的不可用能力被拒绝: {error}"),
        };
        assert!(!unavailable.is_ready());
        assert_eq!(
            unavailable.reason().map(CapabilityReason::as_str),
            Some("device_unavailable")
        );
        assert_eq!(
            CapabilityReason::EngineNotRunning.as_str(),
            "engine_not_running"
        );
    }

    #[test]
    fn modules_validate_every_combination_and_reject_unknown_bits() {
        use citizensdk::capability::Modules;
        assert_eq!(Modules::full().bits(), Modules::ALL);
        for bits in 0..=Modules::ALL {
            let valid = bits != 0
                && (bits & (Modules::TRANSACTIONS | Modules::HISTORY) == 0
                    || bits & Modules::CHAIN != 0);
            assert_eq!(Modules::try_new(bits).is_ok(), valid, "modules={bits}");
        }
        assert!(Modules::try_new(Modules::ALL | 64).is_err());
        assert!(Modules::try_new(u32::MAX).is_err());
        let wallet = Modules::try_new(Modules::WALLET).expect("钱包可独立选择");
        assert!(wallet.contains(Modules::WALLET));
        assert!(!wallet.contains(Modules::WALLET | Modules::SIGNING));
        assert!(Modules::try_new(Modules::SIGNING).is_ok());
        assert!(Modules::try_new(Modules::QR).is_ok());
    }
}
