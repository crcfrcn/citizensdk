//! 校验单文件国家资料；只读发行目录与实例网络上下文分离。 / Validate single-file country data; separate the read-only distribution catalog from the instance network context.
use std::sync::Arc;
use blake2::digest::{Update, VariableOutput};
use blake2::Blake2bVar;
use serde_json::Value;
use crate::abi::error::{FfiError,FfiResult};
use crate::error::{ContractError,ContractErrorCode,ContractResult};
use super::{ChainIdentity,Hash32};

/// 字段只在验证工厂中建立，实例只能借用只读网络事实。 / Construct fields only in the validating factory; instances may borrow only read-only network facts.
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct ChainConfig {
    pub(crate) country_code:String,
    pub(crate) identity:ChainIdentity,
    pub(crate) cc58_prefix:u16,
    pub(crate) token_symbol:String,
    pub(crate) token_decimals:u8,
    pub(crate) bootstrap_url:Option<String>,
    properties:serde_json::Map<String,Value>,
}
impl ChainConfig {
    pub fn country_code(&self)->&str { &self.country_code }
    pub fn identity(&self)->&ChainIdentity { &self.identity }
    pub fn cc58_prefix(&self)->u16 { self.cc58_prefix }
    pub fn token_symbol(&self)->&str { &self.token_symbol }
    pub fn token_decimals(&self)->u8 { self.token_decimals }
    pub fn scope(&self)->String { format!("{}-{}",self.identity.chain_id(),hex::encode(self.identity.genesis_hash().as_bytes())) }
    pub fn info(&self)->Value {
        let mut info=self.properties.clone();
        info.insert("chainId".into(),self.identity.chain_id().into());
        info.insert("protocolId".into(),self.identity.protocol_id().into());
        Value::Object(info)
    }
}
#[derive(Clone,Debug)]
pub struct VerifiedAssets {
    pub chain_spec:String,
    pub config:Arc<ChainConfig>,
}

// 完整链规及索引由公民链公共模块拥有。 / The chain owner supplies complete documents and their index.
use chains::FILES;

pub fn country_bytes(country:&str)->FfiResult<&'static [u8]> {
    chains::country_bytes(country).map_err(|e| FfiError::new(crate::abi::value::CitizenSdkErrorCode::Unsupported,e))
}
pub fn countries()->FfiResult<Value> {
    let mut list=Vec::with_capacity(FILES.len());
    for (code,bytes) in FILES {
        let v=chains::validated(code).map_err(FfiError::invalid)?;
        if v["id"]!=format!("citizenchain-{}",code.to_ascii_lowercase()) || v["properties"]["countryCode"]!=*code {
            return Err(FfiError::invalid("国家文件索引与身份不一致"));
        }
        let p=&v["properties"];
        let enabled=p["enabled"].as_bool().ok_or_else(||FfiError::invalid("国家启用标记无效"))?;
        let names=&p["countryName"];
        list.push(serde_json::json!({"id":v["id"],"name":v["name"],"countryCode":code,"countryName":names,
            "enabled":enabled,"status":p["status"],"genesisHash":p["genesisHash"],"cc58Format":p["cc58Format"],
            "tokenSymbol":p["tokenSymbol"],"tokenDecimals":p["tokenDecimals"]}));
    }
    Ok(Value::Array(list))
}
pub fn network(country:&str)->FfiResult<VerifiedAssets> {
    parse_network(country,country_bytes(country)?)
}
pub fn verify_network(country:&str,bytes:&[u8])->FfiResult<VerifiedAssets> {
    if bytes!=country_bytes(country)? {
        return Err(FfiError::new(crate::abi::value::CitizenSdkErrorCode::Integrity,"国家文件与发行资料不一致"));
    }
    parse_network(country,bytes)
}
pub fn validate_network(country:&str,bytes:&[u8],modules:u32)->FfiResult<VerifiedAssets> {
    let selected=crate::capability::validate_modules(modules)?;
    let assets=verify_network(country,bytes)?;
    #[cfg(feature="chain")]
    if selected.contains(crate::capability::Modules::CHAIN) {
        smoldot::chain_spec::ChainSpec::from_json_bytes(bytes)
            .map_err(|error|FfiError::invalid(format!("轻链规或同步状态无效: {error}")))?;
    }
    #[cfg(not(feature="chain"))]
    let _=selected;
    Ok(assets)
}
fn parse_network(country:&str,bytes:&[u8])->FfiResult<VerifiedAssets> {
    if country.len()!=2 || !country.bytes().all(|c|c.is_ascii_uppercase()) {
        return Err(FfiError::invalid("国家代码须为两位大写字母"));
    }
    let v=if bytes==country_bytes(country)? {
        chains::validated(country).map_err(FfiError::invalid)?.clone()
    } else { chains::parse(country,bytes).map_err(FfiError::invalid)? };
    parse_value(country,bytes,v)
}
fn parse_value(country:&str,bytes:&[u8],v:Value)->FfiResult<VerifiedAssets> {
    let p=v["properties"].as_object().ok_or_else(||FfiError::invalid("国家元数据缺失"))?;
    if p.get("enabled")!=Some(&Value::Bool(true)) {
        return Err(FfiError::new(crate::abi::value::CitizenSdkErrorCode::Unsupported,"国家网络待完善或未启用"));
    }
    if p.get("countryCode").and_then(Value::as_str)!=Some(country)
        || v["id"]!=format!("citizenchain-{}",country.to_ascii_lowercase()) {
        return Err(FfiError::invalid("选择的国家与文件身份不一致"));
    }
    let text=|key:&str|->FfiResult<&str>{p.get(key).and_then(Value::as_str).filter(|s|!s.trim().is_empty()).ok_or_else(||FfiError::invalid(format!("国家字段{key}缺失")))};
    if !compatible_sdk_version(text("sdkMinVersion")?) {
        return Err(FfiError::new(crate::abi::value::CitizenSdkErrorCode::Unsupported,"国家文件要求更高SDK版本"));
    }
    let prefix=p.get("cc58Format").and_then(Value::as_u64).filter(|n|(1..=2027).contains(n))
        .ok_or_else(||FfiError::invalid("国家CC58前缀无效"))? as u16;
    let decimals=p.get("tokenDecimals").and_then(Value::as_u64).and_then(|n|u8::try_from(n).ok())
        .ok_or_else(||FfiError::invalid("币种精度无效"))?;
    let symbol=text("tokenSymbol")?.to_owned();
    text("website")?;
    for key in ["bootstrapUrl","apiUrl","mediaUrl","website","rpcUrl"] {
        if let Some(value)=p.get(key).filter(|value| !value.is_null()) {
            let value=value.as_str().ok_or_else(||FfiError::invalid("服务地址须为HTTPS字符串"))?;
            let url=url::Url::parse(value).map_err(|_|FfiError::invalid("服务地址无效"))?;
            if url.scheme()!="https" || !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
                return Err(FfiError::invalid("服务地址仅允许无凭据的HTTPS"));
            }
        }
    }
    let sync=&v["lightSyncState"];
    let header=decode_hex(sync["finalizedBlockHeader"].as_str().ok_or_else(||FfiError::invalid("创世头缺失"))?)?;
    if header.len()<98 || header[..32]!=[0u8;32] || header[32]!=0 {
        return Err(FfiError::invalid("同步状态须包含完整块0头"));
    }
    if decode_hex(sync["grandpaAuthoritySet"].as_str().ok_or_else(||FfiError::invalid("GRANDPA集合缺失"))?)?.is_empty() {
        return Err(FfiError::invalid("GRANDPA集合为空"));
    }
    let hash=blake2b256(&header)?;
    if text("genesisHash")?!=format!("0x{}",hex::encode(hash))
 {
        return Err(FfiError::invalid("创世头、冻结锚或状态根不一致"));
    }
    let id=v["id"].as_str().ok_or_else(||FfiError::invalid("链ID缺失"))?;
    let protocol=v["protocolId"].as_str().ok_or_else(||FfiError::invalid("协议ID缺失"))?;
    let config=ChainConfig {
        country_code:country.into(),
        identity:ChainIdentity::try_new(id,protocol,Hash32::from_bytes(hash)).map_err(FfiError::from)?,
        cc58_prefix:prefix,token_symbol:symbol,token_decimals:decimals,
        bootstrap_url:p.get("bootstrapUrl").and_then(Value::as_str).map(str::to_owned),
        properties:p.clone(),
    };
    Ok(VerifiedAssets {chain_spec:String::from_utf8(bytes.to_vec()).map_err(|_|FfiError::invalid("国家文件非UTF8"))?,config:Arc::new(config)})
}
static ENABLED:std::sync::LazyLock<Vec<Arc<ChainConfig>>>=std::sync::LazyLock::new(||FILES.iter().filter_map(|(c,_)|parse_network(c,country_bytes(c).ok()?).ok().map(|n|n.config)).collect());
pub(crate) fn registered_identity(identity:&ChainIdentity)->ContractResult<()> {
    if ENABLED.iter().any(|n|n.identity==*identity) {
        return Ok(());
    }
    #[cfg(test)]
    if test_networks().iter().any(|n|n.config.identity==*identity) {return Ok(());}
    Err(ContractError::new(ContractErrorCode::Integrity,"链身份不属于已启用发行网络"))
}
pub(crate) fn registered_prefix(prefix:u16)->bool {
    ENABLED.iter().any(|n|n.cc58_prefix==prefix)
    || {#[cfg(test)] {test_networks().iter().any(|n|n.config.cc58_prefix==prefix)}
        #[cfg(not(test))] {false}}
}
pub fn validate_scope(config:&ChainConfig,scope:&str)->FfiResult<()> {
    let (network,space)=scope.rsplit_once('/').ok_or_else(||FfiError::invalid("存储空间归属缺失"))?;
    if network!=config.scope() || !(space.len()==32 && space.bytes().all(|c|c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        || space=="legacy" && config.country_code=="CN") {
        return Err(FfiError::new(crate::abi::value::CitizenSdkErrorCode::Integrity,"存储空间与网络不一致"));
    }
    Ok(())
}
fn compatible_sdk_version(minimum:&str)->bool {
    let parse=|v:&str|->Option<Vec<u64>>{let n=v.split('.').map(str::parse::<u64>).collect::<Result<Vec<_>,_>>().ok()?;(n.len()==3).then_some(n)};
    match (parse(minimum),parse(env!("CARGO_PKG_VERSION"))) {(Some(m),Some(c))=>m<=c,_=>false}
}
fn decode_hex(value:&str)->FfiResult<Vec<u8>> {
    hex::decode(value.strip_prefix("0x").ok_or_else(||FfiError::invalid("十六进制缺少0x"))?)
        .map_err(|_|FfiError::invalid("十六进制数据无效"))
}
fn blake2b256(bytes:&[u8])->FfiResult<[u8;32]> {
    let mut out=[0u8;32];let mut hash=Blake2bVar::new(32).map_err(|_|FfiError::internal("BLAKE2参数无效"))?;
    hash.update(bytes);hash.finalize_variable(&mut out).map_err(|_|FfiError::internal("BLAKE2失败"))?;Ok(out)
}
#[cfg(test)]
pub(crate) fn test_networks()->Vec<VerifiedAssets> {
    ["XA","XB"].iter().enumerate().map(|(i,c)|{
        let mut v:Value=serde_json::from_slice(country_bytes("CN").unwrap()).unwrap();
        let mut h=decode_hex(v["lightSyncState"]["finalizedBlockHeader"].as_str().unwrap()).unwrap();
        h[33]^=(i as u8)+1;
        v["id"]=format!("citizenchain-{}",c.to_ascii_lowercase()).into();
        v["protocolId"]=v["id"].clone();
        v["properties"]["countryCode"]=(*c).into();
        v["properties"]["cc58Format"]=(500+i).into();
        v["lightSyncState"]["finalizedBlockHeader"]=format!("0x{}",hex::encode(&h)).into();
        v["properties"]["genesisHash"]=format!("0x{}",hex::encode(blake2b256(&h).unwrap())).into();
        {let bytes=serde_json::to_vec(&v).unwrap();parse_value(c,&bytes,v).unwrap()}
    }).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn all_countries_are_explicit_and_only_china_is_live() {
        let list=countries().unwrap();let list=list.as_array().unwrap();assert_eq!(list.len(),195);
        assert_eq!(list.iter().filter(|n|n["enabled"]==true).count(),1);
        for n in list {let c=n["countryCode"].as_str().unwrap();if c!="CN" {assert!(network(c).is_err());}}
    }
    #[test] fn all_country_files_have_the_same_public_fields_and_explicit_placeholders() {
        for (country,bytes) in FILES {
            let value:Value=serde_json::from_slice(bytes).unwrap();
            let root=value.as_object().unwrap();
            assert_eq!(root.len(),chains::ROOT_FIELDS.len(),"{country}");
            for key in chains::ROOT_FIELDS { assert!(root.contains_key(*key),"{country}.{key}"); }
            let props=value["properties"].as_object().unwrap();
            assert_eq!(props.len(),18,"{country}");
            for key in chains::PROPERTY_FIELDS { assert!(props.contains_key(*key),"{country}.{key}"); }
            if props["enabled"]==false {
                assert!(value["genesis"].is_null());assert!(value["lightSyncState"].is_null());
                assert!(props["sdkMinVersion"].is_null());assert!(props["apiUrl"].is_null());
                assert!(value["bootNodes"].as_array().unwrap().is_empty());
            }
        }
    }
    #[test] fn trusted_snapshot_checks_header_and_keeps_complete_shared_spec() {
        let n=validate_network("CN",country_bytes("CN").unwrap(),crate::capability::Modules::full().bits()).unwrap();
        assert_eq!(n.config.identity.genesis_hash().as_bytes(),&hex::decode("18847a5dfd263272f2e7727836fe6582f8c4463ff48609df7b96d5e4d9dd24dd").unwrap()[..]);
        assert_eq!(n.chain_spec.as_bytes(),chains::country_bytes("CN").unwrap());
        assert!(n.chain_spec.contains("runtimeGenesis"));
        assert!(serde_json::from_str::<Value>(&n.chain_spec).unwrap()["genesis"]["runtimeGenesis"]["code"].as_str().unwrap().len()>2);
    }
    #[test] fn callers_cannot_self_authorize_changed_bytes_or_relabel_china() {
        let mut bytes=country_bytes("CN").unwrap().to_vec();bytes.push(b' ');
        assert!(verify_network("CN",&bytes).is_err());assert!(verify_network("US",country_bytes("CN").unwrap()).is_err());
        let mut v:Value=serde_json::from_slice(country_bytes("CN").unwrap()).unwrap();
        v["properties"]["cc58Format"]=42.into();
        assert!(verify_network("CN",&serde_json::to_vec(&v).unwrap()).is_err());
        v["properties"]["genesisHash"]=format!("0x{}","00".repeat(32)).into();
        assert!(parse_network("CN",&serde_json::to_vec(&v).unwrap()).is_err());
    }
    #[test] fn malformed_versions_urls_and_parameters_fail() {
        for (key,value) in [("sdkMinVersion",Value::from("99.0.0")),("cc58Format",Value::from(16384)),("tokenSymbol",Value::from("")),("apiUrl",Value::from("http://invalid.example")),("website",Value::Null),("website",Value::from("http://invalid.example"))] {
            let mut v:Value=serde_json::from_slice(country_bytes("CN").unwrap()).unwrap();v["properties"][key]=value;
            assert!(parse_network("CN",&serde_json::to_vec(&v).unwrap()).is_err(),"{key}");
        }
        for key in ["full_name","short_name","full_name_zh","short_name_zh","full_name_en","short_name_en"] {
            for value in [Value::Null,Value::from(""),Value::from(" invalid"),Value::from("invalid\nname"),Value::from("\u{200f}name"),Value::from("name\u{2069}")] {
                let mut v:Value=serde_json::from_slice(country_bytes("CN").unwrap()).unwrap();
                v["properties"]["countryName"][key]=value;
                assert!(parse_network("CN",&serde_json::to_vec(&v).unwrap()).is_err(),"{key}");
            }
        }
    }
    #[test] fn independent_test_networks_do_not_mutate_each_other() {
        let pair=test_networks();assert_ne!(pair[0].config.identity,pair[1].config.identity);
        assert_ne!(pair[0].config.cc58_prefix,pair[1].config.cc58_prefix);
        assert_eq!(network("CN").unwrap().config.cc58_prefix,2027);
    }
    #[test] fn resource_scope_must_match_network_and_space() {
        let n=network("CN").unwrap();assert!(validate_scope(&n.config,&format!("{}/legacy",n.config.scope())).is_ok());
        assert!(validate_scope(&n.config,"citizenchain-us/legacy").is_err());
        assert!(validate_scope(&n.config,&format!("{}/../bad",n.config.scope())).is_err());
    }
}
