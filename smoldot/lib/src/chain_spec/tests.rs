// Smoldot
// Copyright (C) 2019-2022  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.

// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <http://www.gnu.org/licenses/>.

#![cfg(test)]

use super::{Bootnode, ChainSpec, CheckpointToChainInformationError};

#[test]
fn can_decode_polkadot_genesis() {
    let spec = &include_bytes!("./tests/example.json")[..];
    let specs = ChainSpec::from_json_bytes(spec).unwrap();
    assert_eq!(specs.id(), "polkadot");

    // code_substitutes field
    assert_eq!(specs.client_spec.code_substitutes.get(&1), None);
    assert!(specs.client_spec.code_substitutes.get(&5203203).is_some());

    // bootnodes field
    assert_eq!(
        specs.boot_nodes().collect::<Vec<_>>(),
        vec![
            Bootnode::Parsed {
                multiaddr: "/dns4/p2p.cc1-0.polkadot.network/tcp/30100".into(),
                peer_id: vec![
                    0, 36, 8, 1, 18, 32, 71, 154, 61, 188, 212, 39, 215, 192, 217, 22, 168, 87,
                    162, 148, 234, 176, 0, 195, 4, 31, 109, 123, 175, 185, 26, 169, 218, 92, 192,
                    0, 126, 111
                ]
            },
            Bootnode::Parsed {
                multiaddr: "/dns4/cc1-1.parity.tech/tcp/30333".into(),
                peer_id: vec![
                    0, 36, 8, 1, 18, 32, 82, 103, 22, 131, 223, 29, 166, 147, 119, 199, 217, 185,
                    69, 70, 87, 73, 165, 110, 224, 141, 138, 44, 217, 75, 191, 55, 156, 212, 204,
                    41, 11, 59
                ]
            },
            Bootnode::UnrecognizedFormat("/some/wrong/multiaddress")
        ]
    );
}

#[test]
fn relay_chain_para_id_either_both_present_or_absent() {
    ChainSpec::from_json_bytes(
        r#"{
            "name": "Test",
            "id": "test",
            "bootNodes": [],
            "genesis": {
              "raw": {
                "top": {},
                "childrenDefault": {}
              }
            }
          }
          "#,
    )
    .unwrap();

    ChainSpec::from_json_bytes(
        r#"{
            "name": "Test",
            "id": "test",
            "bootNodes": [],
            "relay_chain": "foo",
            "para_id": 1,
            "genesis": {
              "raw": {
                "top": {},
                "childrenDefault": {}
              }
            }
          }
          "#,
    )
    .unwrap();

    ChainSpec::from_json_bytes(
        r#"{
            "name": "Test",
            "id": "test",
            "bootNodes": [],
            "relayChain": "foo",
            "paraId": 1,
            "genesis": {
              "raw": {
                "top": {},
                "childrenDefault": {}
              }
            }
          }
          "#,
    )
    .unwrap();

    assert!(
        ChainSpec::from_json_bytes(
            r#"{
            "name": "Test",
            "id": "test",
            "bootNodes": [],
            "relayChain": "foo",
            "genesis": {
              "raw": {
                "top": {},
                "childrenDefault": {}
              }
            }
          }
          "#,
        )
        .is_err()
    );

    assert!(
        ChainSpec::from_json_bytes(
            r#"{
            "name": "Test",
            "id": "test",
            "bootNodes": [],
            "paraId": 1,
            "genesis": {
              "raw": {
                "top": {},
                "childrenDefault": {}
              }
            }
          }
          "#,
        )
        .is_err()
    );
}

#[test]
fn issue_598() {
    // Regression test for a panic.
    let chain_spec = ChainSpec::from_json_bytes(include_bytes!("./tests/issue-598.json")).unwrap();
    assert!(matches!(
        chain_spec
            .light_sync_state()
            .unwrap()
            .to_chain_information(),
        Err(CheckpointToChainInformationError::GenesisBlockCheckpoint)
    ));
}

#[test]
fn complete_runtime_genesis_allows_pow_genesis_checkpoint() {
    // 完整链规保留创世code和patch，轻节点使用同一文件中的块0同步锚。
    // Complete runtime genesis is retained while light sync uses the same document's checkpoint.
    let chain_spec = ChainSpec::from_json_bytes(
        br#"{
            "name": "TestChain",
            "id": "test-chain",
            "bootNodes": [],
            "properties": null,
            "genesis": {
              "runtimeGenesis": {"code": "0x0061736d01000000", "patch": {}}
            },
            "lightSyncState": {
              "finalizedBlockHeader": "0x000000000000000000000000000000000000000000000000000000000000000000444444444444444444444444444444444444444444444444444444444444444403170a2e7597b7b7e3d84c05391d139a62b157e78786d8c082f29dcf4c11131400",
              "grandpaAuthoritySet": "0x043719c39cf92462da2e22a7dfa760f463c801dd86a27a4151d24935e42692e5b50100000000000000000000000000000000000000"
            }
          }"#,
    )
    .unwrap();

    assert!(chain_spec.serialize().contains("0x0061736d01000000"));
    let info = chain_spec
        .light_sync_state()
        .unwrap()
        .to_chain_information()
        .unwrap();
    assert_eq!(info.as_ref().finalized_block_header.number, 0);
}
