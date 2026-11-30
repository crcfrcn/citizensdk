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

// 这里只索引同一来源文件，不维护第二份网络参数或摘要清单。 / Index only the same source file, without maintaining duplicate network parameters or digest manifests.
const FILES:&[(&str,&[u8])]=&[
    ("AD",include_bytes!("../../../chains/citizenchain-ad.json") as &[u8]),
    ("AE",include_bytes!("../../../chains/citizenchain-ae.json") as &[u8]),
    ("AF",include_bytes!("../../../chains/citizenchain-af.json") as &[u8]),
    ("AG",include_bytes!("../../../chains/citizenchain-ag.json") as &[u8]),
    ("AL",include_bytes!("../../../chains/citizenchain-al.json") as &[u8]),
    ("AM",include_bytes!("../../../chains/citizenchain-am.json") as &[u8]),
    ("AO",include_bytes!("../../../chains/citizenchain-ao.json") as &[u8]),
    ("AR",include_bytes!("../../../chains/citizenchain-ar.json") as &[u8]),
    ("AT",include_bytes!("../../../chains/citizenchain-at.json") as &[u8]),
    ("AU",include_bytes!("../../../chains/citizenchain-au.json") as &[u8]),
    ("AZ",include_bytes!("../../../chains/citizenchain-az.json") as &[u8]),
    ("BA",include_bytes!("../../../chains/citizenchain-ba.json") as &[u8]),
    ("BB",include_bytes!("../../../chains/citizenchain-bb.json") as &[u8]),
    ("BD",include_bytes!("../../../chains/citizenchain-bd.json") as &[u8]),
    ("BE",include_bytes!("../../../chains/citizenchain-be.json") as &[u8]),
    ("BF",include_bytes!("../../../chains/citizenchain-bf.json") as &[u8]),
    ("BG",include_bytes!("../../../chains/citizenchain-bg.json") as &[u8]),
    ("BH",include_bytes!("../../../chains/citizenchain-bh.json") as &[u8]),
    ("BI",include_bytes!("../../../chains/citizenchain-bi.json") as &[u8]),
    ("BJ",include_bytes!("../../../chains/citizenchain-bj.json") as &[u8]),
    ("BN",include_bytes!("../../../chains/citizenchain-bn.json") as &[u8]),
    ("BO",include_bytes!("../../../chains/citizenchain-bo.json") as &[u8]),
    ("BR",include_bytes!("../../../chains/citizenchain-br.json") as &[u8]),
    ("BS",include_bytes!("../../../chains/citizenchain-bs.json") as &[u8]),
    ("BT",include_bytes!("../../../chains/citizenchain-bt.json") as &[u8]),
    ("BW",include_bytes!("../../../chains/citizenchain-bw.json") as &[u8]),
    ("BY",include_bytes!("../../../chains/citizenchain-by.json") as &[u8]),
    ("BZ",include_bytes!("../../../chains/citizenchain-bz.json") as &[u8]),
    ("CA",include_bytes!("../../../chains/citizenchain-ca.json") as &[u8]),
    ("CD",include_bytes!("../../../chains/citizenchain-cd.json") as &[u8]),
    ("CF",include_bytes!("../../../chains/citizenchain-cf.json") as &[u8]),
    ("CG",include_bytes!("../../../chains/citizenchain-cg.json") as &[u8]),
    ("CH",include_bytes!("../../../chains/citizenchain-ch.json") as &[u8]),
    ("CI",include_bytes!("../../../chains/citizenchain-ci.json") as &[u8]),
    ("CL",include_bytes!("../../../chains/citizenchain-cl.json") as &[u8]),
    ("CM",include_bytes!("../../../chains/citizenchain-cm.json") as &[u8]),
    ("CN",include_bytes!("../../../chains/citizenchain-cn.json") as &[u8]),
    ("CO",include_bytes!("../../../chains/citizenchain-co.json") as &[u8]),
    ("CR",include_bytes!("../../../chains/citizenchain-cr.json") as &[u8]),
    ("CU",include_bytes!("../../../chains/citizenchain-cu.json") as &[u8]),
    ("CV",include_bytes!("../../../chains/citizenchain-cv.json") as &[u8]),
    ("CY",include_bytes!("../../../chains/citizenchain-cy.json") as &[u8]),
    ("CZ",include_bytes!("../../../chains/citizenchain-cz.json") as &[u8]),
    ("DE",include_bytes!("../../../chains/citizenchain-de.json") as &[u8]),
    ("DJ",include_bytes!("../../../chains/citizenchain-dj.json") as &[u8]),
    ("DK",include_bytes!("../../../chains/citizenchain-dk.json") as &[u8]),
    ("DM",include_bytes!("../../../chains/citizenchain-dm.json") as &[u8]),
    ("DO",include_bytes!("../../../chains/citizenchain-do.json") as &[u8]),
    ("DZ",include_bytes!("../../../chains/citizenchain-dz.json") as &[u8]),
    ("EC",include_bytes!("../../../chains/citizenchain-ec.json") as &[u8]),
    ("EE",include_bytes!("../../../chains/citizenchain-ee.json") as &[u8]),
    ("EG",include_bytes!("../../../chains/citizenchain-eg.json") as &[u8]),
    ("ER",include_bytes!("../../../chains/citizenchain-er.json") as &[u8]),
    ("ES",include_bytes!("../../../chains/citizenchain-es.json") as &[u8]),
    ("ET",include_bytes!("../../../chains/citizenchain-et.json") as &[u8]),
    ("FI",include_bytes!("../../../chains/citizenchain-fi.json") as &[u8]),
    ("FJ",include_bytes!("../../../chains/citizenchain-fj.json") as &[u8]),
    ("FM",include_bytes!("../../../chains/citizenchain-fm.json") as &[u8]),
    ("FR",include_bytes!("../../../chains/citizenchain-fr.json") as &[u8]),
    ("GA",include_bytes!("../../../chains/citizenchain-ga.json") as &[u8]),
    ("GB",include_bytes!("../../../chains/citizenchain-gb.json") as &[u8]),
    ("GD",include_bytes!("../../../chains/citizenchain-gd.json") as &[u8]),
    ("GE",include_bytes!("../../../chains/citizenchain-ge.json") as &[u8]),
    ("GH",include_bytes!("../../../chains/citizenchain-gh.json") as &[u8]),
    ("GM",include_bytes!("../../../chains/citizenchain-gm.json") as &[u8]),
    ("GN",include_bytes!("../../../chains/citizenchain-gn.json") as &[u8]),
    ("GQ",include_bytes!("../../../chains/citizenchain-gq.json") as &[u8]),
    ("GR",include_bytes!("../../../chains/citizenchain-gr.json") as &[u8]),
    ("GT",include_bytes!("../../../chains/citizenchain-gt.json") as &[u8]),
    ("GW",include_bytes!("../../../chains/citizenchain-gw.json") as &[u8]),
    ("GY",include_bytes!("../../../chains/citizenchain-gy.json") as &[u8]),
    ("HN",include_bytes!("../../../chains/citizenchain-hn.json") as &[u8]),
    ("HR",include_bytes!("../../../chains/citizenchain-hr.json") as &[u8]),
    ("HT",include_bytes!("../../../chains/citizenchain-ht.json") as &[u8]),
    ("HU",include_bytes!("../../../chains/citizenchain-hu.json") as &[u8]),
    ("ID",include_bytes!("../../../chains/citizenchain-id.json") as &[u8]),
    ("IE",include_bytes!("../../../chains/citizenchain-ie.json") as &[u8]),
    ("IL",include_bytes!("../../../chains/citizenchain-il.json") as &[u8]),
    ("IN",include_bytes!("../../../chains/citizenchain-in.json") as &[u8]),
    ("IQ",include_bytes!("../../../chains/citizenchain-iq.json") as &[u8]),
    ("IR",include_bytes!("../../../chains/citizenchain-ir.json") as &[u8]),
    ("IS",include_bytes!("../../../chains/citizenchain-is.json") as &[u8]),
    ("IT",include_bytes!("../../../chains/citizenchain-it.json") as &[u8]),
    ("JM",include_bytes!("../../../chains/citizenchain-jm.json") as &[u8]),
    ("JO",include_bytes!("../../../chains/citizenchain-jo.json") as &[u8]),
    ("JP",include_bytes!("../../../chains/citizenchain-jp.json") as &[u8]),
    ("KE",include_bytes!("../../../chains/citizenchain-ke.json") as &[u8]),
    ("KG",include_bytes!("../../../chains/citizenchain-kg.json") as &[u8]),
    ("KH",include_bytes!("../../../chains/citizenchain-kh.json") as &[u8]),
    ("KI",include_bytes!("../../../chains/citizenchain-ki.json") as &[u8]),
    ("KM",include_bytes!("../../../chains/citizenchain-km.json") as &[u8]),
    ("KN",include_bytes!("../../../chains/citizenchain-kn.json") as &[u8]),
    ("KP",include_bytes!("../../../chains/citizenchain-kp.json") as &[u8]),
    ("KR",include_bytes!("../../../chains/citizenchain-kr.json") as &[u8]),
    ("KW",include_bytes!("../../../chains/citizenchain-kw.json") as &[u8]),
    ("KZ",include_bytes!("../../../chains/citizenchain-kz.json") as &[u8]),
    ("LA",include_bytes!("../../../chains/citizenchain-la.json") as &[u8]),
    ("LB",include_bytes!("../../../chains/citizenchain-lb.json") as &[u8]),
    ("LC",include_bytes!("../../../chains/citizenchain-lc.json") as &[u8]),
    ("LI",include_bytes!("../../../chains/citizenchain-li.json") as &[u8]),
    ("LK",include_bytes!("../../../chains/citizenchain-lk.json") as &[u8]),
    ("LR",include_bytes!("../../../chains/citizenchain-lr.json") as &[u8]),
    ("LS",include_bytes!("../../../chains/citizenchain-ls.json") as &[u8]),
    ("LT",include_bytes!("../../../chains/citizenchain-lt.json") as &[u8]),
    ("LU",include_bytes!("../../../chains/citizenchain-lu.json") as &[u8]),
    ("LV",include_bytes!("../../../chains/citizenchain-lv.json") as &[u8]),
    ("LY",include_bytes!("../../../chains/citizenchain-ly.json") as &[u8]),
    ("MA",include_bytes!("../../../chains/citizenchain-ma.json") as &[u8]),
    ("MC",include_bytes!("../../../chains/citizenchain-mc.json") as &[u8]),
    ("MD",include_bytes!("../../../chains/citizenchain-md.json") as &[u8]),
    ("ME",include_bytes!("../../../chains/citizenchain-me.json") as &[u8]),
    ("MG",include_bytes!("../../../chains/citizenchain-mg.json") as &[u8]),
    ("MH",include_bytes!("../../../chains/citizenchain-mh.json") as &[u8]),
    ("MK",include_bytes!("../../../chains/citizenchain-mk.json") as &[u8]),
    ("ML",include_bytes!("../../../chains/citizenchain-ml.json") as &[u8]),
    ("MM",include_bytes!("../../../chains/citizenchain-mm.json") as &[u8]),
    ("MN",include_bytes!("../../../chains/citizenchain-mn.json") as &[u8]),
    ("MR",include_bytes!("../../../chains/citizenchain-mr.json") as &[u8]),
    ("MT",include_bytes!("../../../chains/citizenchain-mt.json") as &[u8]),
    ("MU",include_bytes!("../../../chains/citizenchain-mu.json") as &[u8]),
    ("MV",include_bytes!("../../../chains/citizenchain-mv.json") as &[u8]),
    ("MW",include_bytes!("../../../chains/citizenchain-mw.json") as &[u8]),
    ("MX",include_bytes!("../../../chains/citizenchain-mx.json") as &[u8]),
    ("MY",include_bytes!("../../../chains/citizenchain-my.json") as &[u8]),
    ("MZ",include_bytes!("../../../chains/citizenchain-mz.json") as &[u8]),
    ("NA",include_bytes!("../../../chains/citizenchain-na.json") as &[u8]),
    ("NE",include_bytes!("../../../chains/citizenchain-ne.json") as &[u8]),
    ("NG",include_bytes!("../../../chains/citizenchain-ng.json") as &[u8]),
    ("NI",include_bytes!("../../../chains/citizenchain-ni.json") as &[u8]),
    ("NL",include_bytes!("../../../chains/citizenchain-nl.json") as &[u8]),
    ("NO",include_bytes!("../../../chains/citizenchain-no.json") as &[u8]),
    ("NP",include_bytes!("../../../chains/citizenchain-np.json") as &[u8]),
    ("NR",include_bytes!("../../../chains/citizenchain-nr.json") as &[u8]),
    ("NZ",include_bytes!("../../../chains/citizenchain-nz.json") as &[u8]),
    ("OM",include_bytes!("../../../chains/citizenchain-om.json") as &[u8]),
    ("PA",include_bytes!("../../../chains/citizenchain-pa.json") as &[u8]),
    ("PE",include_bytes!("../../../chains/citizenchain-pe.json") as &[u8]),
    ("PG",include_bytes!("../../../chains/citizenchain-pg.json") as &[u8]),
    ("PH",include_bytes!("../../../chains/citizenchain-ph.json") as &[u8]),
    ("PK",include_bytes!("../../../chains/citizenchain-pk.json") as &[u8]),
    ("PL",include_bytes!("../../../chains/citizenchain-pl.json") as &[u8]),
    ("PS",include_bytes!("../../../chains/citizenchain-ps.json") as &[u8]),
    ("PT",include_bytes!("../../../chains/citizenchain-pt.json") as &[u8]),
    ("PW",include_bytes!("../../../chains/citizenchain-pw.json") as &[u8]),
    ("PY",include_bytes!("../../../chains/citizenchain-py.json") as &[u8]),
    ("QA",include_bytes!("../../../chains/citizenchain-qa.json") as &[u8]),
    ("RO",include_bytes!("../../../chains/citizenchain-ro.json") as &[u8]),
    ("RS",include_bytes!("../../../chains/citizenchain-rs.json") as &[u8]),
    ("RU",include_bytes!("../../../chains/citizenchain-ru.json") as &[u8]),
    ("RW",include_bytes!("../../../chains/citizenchain-rw.json") as &[u8]),
    ("SA",include_bytes!("../../../chains/citizenchain-sa.json") as &[u8]),
    ("SB",include_bytes!("../../../chains/citizenchain-sb.json") as &[u8]),
    ("SC",include_bytes!("../../../chains/citizenchain-sc.json") as &[u8]),
    ("SD",include_bytes!("../../../chains/citizenchain-sd.json") as &[u8]),
    ("SE",include_bytes!("../../../chains/citizenchain-se.json") as &[u8]),
    ("SG",include_bytes!("../../../chains/citizenchain-sg.json") as &[u8]),
    ("SI",include_bytes!("../../../chains/citizenchain-si.json") as &[u8]),
    ("SK",include_bytes!("../../../chains/citizenchain-sk.json") as &[u8]),
    ("SL",include_bytes!("../../../chains/citizenchain-sl.json") as &[u8]),
    ("SM",include_bytes!("../../../chains/citizenchain-sm.json") as &[u8]),
    ("SN",include_bytes!("../../../chains/citizenchain-sn.json") as &[u8]),
    ("SO",include_bytes!("../../../chains/citizenchain-so.json") as &[u8]),
    ("SR",include_bytes!("../../../chains/citizenchain-sr.json") as &[u8]),
    ("SS",include_bytes!("../../../chains/citizenchain-ss.json") as &[u8]),
    ("ST",include_bytes!("../../../chains/citizenchain-st.json") as &[u8]),
    ("SV",include_bytes!("../../../chains/citizenchain-sv.json") as &[u8]),
    ("SY",include_bytes!("../../../chains/citizenchain-sy.json") as &[u8]),
    ("SZ",include_bytes!("../../../chains/citizenchain-sz.json") as &[u8]),
    ("TD",include_bytes!("../../../chains/citizenchain-td.json") as &[u8]),
    ("TG",include_bytes!("../../../chains/citizenchain-tg.json") as &[u8]),
    ("TH",include_bytes!("../../../chains/citizenchain-th.json") as &[u8]),
    ("TJ",include_bytes!("../../../chains/citizenchain-tj.json") as &[u8]),
    ("TL",include_bytes!("../../../chains/citizenchain-tl.json") as &[u8]),
    ("TM",include_bytes!("../../../chains/citizenchain-tm.json") as &[u8]),
    ("TN",include_bytes!("../../../chains/citizenchain-tn.json") as &[u8]),
    ("TO",include_bytes!("../../../chains/citizenchain-to.json") as &[u8]),
    ("TR",include_bytes!("../../../chains/citizenchain-tr.json") as &[u8]),
    ("TT",include_bytes!("../../../chains/citizenchain-tt.json") as &[u8]),
    ("TV",include_bytes!("../../../chains/citizenchain-tv.json") as &[u8]),
    ("TZ",include_bytes!("../../../chains/citizenchain-tz.json") as &[u8]),
    ("UA",include_bytes!("../../../chains/citizenchain-ua.json") as &[u8]),
    ("UG",include_bytes!("../../../chains/citizenchain-ug.json") as &[u8]),
    ("US",include_bytes!("../../../chains/citizenchain-us.json") as &[u8]),
    ("UY",include_bytes!("../../../chains/citizenchain-uy.json") as &[u8]),
    ("UZ",include_bytes!("../../../chains/citizenchain-uz.json") as &[u8]),
    ("VA",include_bytes!("../../../chains/citizenchain-va.json") as &[u8]),
    ("VC",include_bytes!("../../../chains/citizenchain-vc.json") as &[u8]),
    ("VE",include_bytes!("../../../chains/citizenchain-ve.json") as &[u8]),
    ("VN",include_bytes!("../../../chains/citizenchain-vn.json") as &[u8]),
    ("VU",include_bytes!("../../../chains/citizenchain-vu.json") as &[u8]),
    ("WS",include_bytes!("../../../chains/citizenchain-ws.json") as &[u8]),
    ("YE",include_bytes!("../../../chains/citizenchain-ye.json") as &[u8]),
    ("ZA",include_bytes!("../../../chains/citizenchain-za.json") as &[u8]),
    ("ZM",include_bytes!("../../../chains/citizenchain-zm.json") as &[u8]),
    ("ZW",include_bytes!("../../../chains/citizenchain-zw.json") as &[u8]),
];

pub fn country_bytes(country:&str)->FfiResult<&'static [u8]> {
    FILES.iter().find(|(code,_)|*code==country).map(|(_,bytes)|*bytes)
        .ok_or_else(||FfiError::new(crate::abi::value::CitizenSdkErrorCode::Unsupported,"国家代码不在发行目录中"))
}
pub fn countries()->FfiResult<Value> {
    let mut list=Vec::with_capacity(FILES.len());
    for (code,bytes) in FILES {
        let v:Value=serde_json::from_slice(bytes).map_err(|_|FfiError::invalid("国家目录JSON无效"))?;
        if v["id"]!=format!("citizenchain-{}",code.to_ascii_lowercase()) || v["properties"]["countryCode"]!=*code {
            return Err(FfiError::invalid("国家文件索引与身份不一致"));
        }
        let p=&v["properties"];
        let enabled=p["enabled"].as_bool().ok_or_else(||FfiError::invalid("国家启用标记无效"))?;
        list.push(serde_json::json!({"countryCode":code,"enabled":enabled,"status":p["status"]}));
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
    let v:Value=serde_json::from_slice(bytes).map_err(|_|FfiError::invalid("国家文件JSON无效"))?;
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
    let prefix=p.get("cc58Format").and_then(Value::as_u64).filter(|n|*n<16384 && ![46,47].contains(n))
        .ok_or_else(||FfiError::invalid("国家CC58前缀无效"))? as u16;
    let decimals=p.get("tokenDecimals").and_then(Value::as_u64).and_then(|n|u8::try_from(n).ok())
        .ok_or_else(||FfiError::invalid("币种精度无效"))?;
    let symbol=text("tokenSymbol")?.to_owned();
    for key in ["bootstrapUrl","apiUrl","mediaUrl","supportUrl","rpcUrl"] {
        if let Some(value)=p.get(key) {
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
        || v["genesis"]["stateRootHash"]!=format!("0x{}",hex::encode(&header[33..65])) {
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
        v["properties"]["cc58Format"]=(5000+i).into();
        v["lightSyncState"]["finalizedBlockHeader"]=format!("0x{}",hex::encode(&h)).into();
        v["properties"]["genesisHash"]=format!("0x{}",hex::encode(blake2b256(&h).unwrap())).into();
        v["genesis"]["stateRootHash"]=format!("0x{}",hex::encode(&h[33..65])).into();
        parse_network(c,&serde_json::to_vec(&v).unwrap()).unwrap()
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
    #[test] fn trusted_snapshot_checks_header_and_keeps_standard_light_spec() {
        let n=validate_network("CN",country_bytes("CN").unwrap(),crate::capability::Modules::full().bits()).unwrap();
        assert_eq!(n.config.identity.genesis_hash().as_bytes(),&hex::decode("18847a5dfd263272f2e7727836fe6582f8c4463ff48609df7b96d5e4d9dd24dd").unwrap()[..]);
        assert!(!n.chain_spec.contains("runtimeGenesis"));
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
        for (key,value) in [("sdkMinVersion",Value::from("99.0.0")),("cc58Format",Value::from(16384)),("tokenSymbol",Value::from("")),("apiUrl",Value::from("http://invalid.example"))] {
            let mut v:Value=serde_json::from_slice(country_bytes("CN").unwrap()).unwrap();v["properties"][key]=value;
            assert!(parse_network("CN",&serde_json::to_vec(&v).unwrap()).is_err(),"{key}");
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
