//! 通过真实原始指针C接口验证实例创建前重新核验链资产。 / Re-verify the chain assets before creating the real primitive pointer C interface verification instance.

#![allow(unsafe_code)]
// 此黑盒夹具验证真实链资产；纯本地模块不读取这些资产。 / This black box fixtures verifies real chain assets; the pure local module does not read these assets.
#![cfg(feature = "chain")]

mod resources;
use citizensdk::abi::citizensdk_create;
use citizensdk::abi::citizensdk_destroy;
use citizensdk::abi::value::CitizenSdkBytesView;
use citizensdk::abi::value::CitizenSdkCreateOptions;
use citizensdk::abi::value::CitizenSdkErrorCode;
use citizensdk::abi::value::CitizenSdkHandle;
use citizensdk::abi::value::CITIZENSDK_ABI_VERSION;
use {citizensdk::abi, citizensdk::store};

const CHAIN_SPEC: &[u8] = include_bytes!("../../../chains/citizenchain-cn.json");

fn view(bytes: &[u8]) -> CitizenSdkBytesView {
    CitizenSdkBytesView {
        data: bytes.as_ptr(),
        len: bytes.len() as u64,
    }
}

fn options(chain_spec: &[u8]) -> CitizenSdkCreateOptions {
    CitizenSdkCreateOptions {
        struct_size: std::mem::size_of::<CitizenSdkCreateOptions>() as u32,
        abi_version: CITIZENSDK_ABI_VERSION,
        country_code: view(b"CN"),
        network_config: view(chain_spec),
        system_name: view(b"CitizenSDK-test"),
        system_version: view(b"1.0.0"),
    }
}

#[test]
fn assets_are_reverified_before_instance_creation() {
    let resources = resources::Resources::new(citizensdk::capability::Modules::CHAIN);
    let mut drifted = CHAIN_SPEC.to_vec();
    drifted.push(b' ');
    let mut handle: CitizenSdkHandle = 0;
    // SAFETY：对于同步创建调用，所有视图都保持活跃。 / SAFETY: all views remain alive for the synchronous create call.
    let drift_code = unsafe {
        citizensdk_create(
            &options(&drifted),
            citizensdk::capability::Modules::CHAIN,
            &resources.config(),
            &mut handle,
        )
    };
    assert_eq!(drift_code, CitizenSdkErrorCode::Integrity.as_i32());
    assert_eq!(handle, 0);

    // SAFETY：打包的静态视图和输出指针是有效的。 / SAFETY: packaged static views and output pointer are valid.
    let code = unsafe {
        citizensdk_create(
            &options(CHAIN_SPEC),
            citizensdk::capability::Modules::CHAIN,
            &resources.config(),
            &mut handle,
        )
    };
    assert_eq!(code, CitizenSdkErrorCode::Ok.as_i32());
    assert_ne!(handle, 0);
    // SAFETY：句柄已通过创建返回，没有请求/结果。 / SAFETY: handle was returned by create and has no requests/results.
    assert_eq!(
        unsafe { citizensdk_destroy(handle) },
        CitizenSdkErrorCode::Ok.as_i32()
    );
}
