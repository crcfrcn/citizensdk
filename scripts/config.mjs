// 声明SDK公开平台、工具配置、共享认证源码需求及控制台动作。 / Declare the SDK public platform, tool configuration, shared authentication source code requirements and console actions.

export const manifest=Object.freeze({
  "schema": 1,
  "product_id": "citizensdk",
  "configuration": {
    "id": "citizensdk",
    "kind": "sdk",
    "title": "公民SDK配置",
    "items": []
  }
});
export function describeConfiguration(){return JSON.parse(JSON.stringify(manifest));}

// 四个平台各自拥有版本、验收和交付，不等待其它平台。 / Each platform owns its version, validation and release.
export const repository='crcfrcn/citizensdk';
// 共享交易认证核心的源码仓库；构建时优先复用本机公民链源码。 / Share the source code repository of the transaction authentication core; reuse the native CitizenChain source code when building.
export const chainRepository='crcfrcn/citizenchain';
export const tools=Object.freeze({node:'25.2.1',rust:'1.97.1',flutter:'3.47.2',ndk:'28.2.13676358',gradle:'9.1.0',cmake:'4.2.3'});

// C/C++宿主依赖沿用原来源版本，由工作流使用官方构建命令准备。 / The C/C++ host depends on the original source version and is prepared by the workflow using the official build command.
export const nativeSources=Object.freeze({
"sqlite":{"version": "3.53.4", "url": "https://www.sqlite.org/2026/sqlite-amalgamation-3530400.zip", "archive_root": "sqlite-amalgamation-3530400"},
"openssl":{"version": "3.5.8", "url": "https://github.com/openssl/openssl/releases/download/openssl-3.5.8/openssl-3.5.8.tar.gz", "archive_root": "openssl-3.5.8"},
"tpm2-tss":{"version": "4.2.0", "url": "https://github.com/tpm2-software/tpm2-tss/releases/download/4.2.0/tpm2-tss-4.2.0.tar.gz", "archive_root": "tpm2-tss-4.2.0"},
"zxing":{"version": "3.1.1", "url": "https://github.com/zxing-cpp/zxing-cpp/releases/download/v3.1.1/zxing-cpp-3.1.1.tar.gz", "archive_root": "zxing-cpp-3.1.1"}
});

// 本产品Workflow坐标声明。 / Workflow-coordinate declarations for this product.
export const platforms=Object.freeze({
 android:Object.freeze({name:'Android',host:'android',runner:'ubuntu-24.04',workflow:'android.yml'}),
 apple:Object.freeze({name:'Apple',host:'darwin',runner:'xcode-27',workflow:'apple.yml'}),
 windows:Object.freeze({name:'Windows',host:'windows',runner:'windows-2025',workflow:'windows.yml'}),
 'linux-arm':Object.freeze({name:'LinuxARM',host:'linux',runner:'ubuntu-24.04-arm',workflow:'linuxarm.yml'})
});
export const workflows=Object.freeze(Object.fromEntries(Object.entries(platforms).map(([key,value])=>[key,value.workflow])));
export function platformDetails(platform){
 const value=Object.hasOwn(platforms,platform)&&platforms[platform];
 if(!value)throw Error('SDK平台无效：'+platform);
 return value;
}

// 只返回声明数据；派发与观察归通用调用方，版本及交付归本仓YAML。 / Return declaration data only; the shared caller owns dispatch/observation, and this repository's YAML owns versions and delivery.
export function describeAction({flow,platform}){
 const workflow=workflows[platform];
 if(flow==='release'&&workflow)return {repository:"crcfrcn/citizensdk",workflow,ref:'main',inputs:{}};
 throw Error('本产品未声明该流程：'+flow+'·'+platform);
}
