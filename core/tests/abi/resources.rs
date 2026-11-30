//! 为ABI黑盒测试提供真实SQLite机械资源表。 / Provide a real SQLite mechanical resource table for ABI black box testing.

#![allow(unsafe_code)]

use citizensdk::{abi, chain, error, sign, store, transaction};
#[path = "../store/db.rs"]
mod db;

// 黑盒测试只提供真实SQLite机械资源，不注入链、钱包或历史业务实现。 / Black box testing only provides real SQLite mechanical resources, without injecting chains, wallets or historical business implementation.
pub struct Resources {
    _public: Option<Box<db::Resource>>,
    public_config: Option<crate::abi::value::CitizenSdkStoreV1>,
}
impl Resources {
    pub fn new(modules: u32) -> Self {
        let public =
            (modules & citizensdk::capability::Modules::CHAIN != 0).then(|| Box::new(db::Resource::new()));
        let public_config = public.as_ref().map(|value| value.config());
        Self {
            _public: public,
            public_config,
        }
    }
    pub fn config(&self) -> crate::abi::value::CitizenSdkStoresV1 {
        crate::abi::value::CitizenSdkStoresV1 {
            struct_size: std::mem::size_of::<crate::abi::value::CitizenSdkStoresV1>() as u32,
            abi_version: crate::abi::value::CITIZENSDK_ABI_VERSION,
            public: self
                .public_config
                .as_ref()
                .map_or(std::ptr::null(), std::ptr::from_ref),
            secure: std::ptr::null(),
            vault: std::ptr::null(),
            scope: citizensdk::abi::value::CitizenSdkBytesView {data:b"citizenchain-cn-18847a5dfd263272f2e7727836fe6582f8c4463ff48609df7b96d5e4d9dd24dd/legacy".as_ptr(),len:87},
        }
    }
}
