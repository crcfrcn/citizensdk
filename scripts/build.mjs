#!/usr/bin/env node
// 编译Core、平台宿主与桥接组件；仅写build，不改变任务记录保留规则。 / Compile Core, platform host and bridge components; only write build, do not change the task record retention rules.
import {spawnSync} from 'node:child_process';
import {mkdirSync,mkdtempSync,writeFileSync,readFileSync,existsSync,cpSync,readdirSync} from 'node:fs';
import {resolve,join,dirname} from 'node:path';
const root=resolve(import.meta.dirname,'..'),tool='/Users/rhett/tataku',[command,target,input]=process.argv.slice(2);
if(command!=='protocol'&&command!=='chains'&&(command!=='native'||!['Apple','Android'].includes(target)))throw Error('本机原生编译用法：native Apple|Android');
const env=['chains','protocol'].includes(command)?{...process.env}:{...process.env,CARGO_HOME:join(tool,'rust/cargo'),RUSTUP_HOME:join(tool,'rust/rustup'),RUSTUP_TOOLCHAIN:'1.97.1',CARGO_PROFILE_RELEASE_STRIP:'none',FLUTTER_ROOT:join(tool,'flutter'),JAVA_HOME:join(tool,'java'),ANDROID_HOME:join(tool,'android'),DEVELOPER_DIR:join(tool,'Xcode.app/Contents/Developer'),PATH:join(tool,'bin')+':'+process.env.PATH};
const configIndex=process.argv.indexOf('--cargo-config'),cargoConfig=configIndex<0?null:process.argv[configIndex+1];
if(configIndex>=0&&!cargoConfig)throw Error('缺少Cargo配置路径');
const run=(cmd,args,cwd=root,extra={},capture=false)=>{if(cmd==='cargo'&&cargoConfig)args=['--config',resolve(cargoConfig),...args];const r=spawnSync(cmd,args,{cwd,env:{...env,...extra},encoding:'utf8',maxBuffer:64*1024*1024,stdio:capture?'pipe':['ignore',2,2]});if(r.error)throw r.error;if(r.status!==0)throw Error(cmd+'失败：'+(r.stderr||r.status));return r.stdout?.trim();};
const put=(p,s)=>{mkdirSync(dirname(p),{recursive:true});writeFileSync(p,s);},copy=(a,b)=>{mkdirSync(dirname(b),{recursive:true});cpSync(a,b,{recursive:true});};
// 按本仓声明交付公共Dart协议包；只在交付工程中改为包内相对路径。
// Ship the declared public Dart package and resolve its path only inside the delivery workspace.
function stageProtocol(directory,source){
 if(resolve(directory)===root||existsSync(join(directory,'.git')))throw Error('公共协议装配只能写交付工程');
 if(!source){
  const declared=/  citizen_protocol:\n    path: ([^\n]+)/u.exec(readFileSync(join(root,'pubspec.yaml'),'utf8'))?.[1];
  if(!declared)throw Error('SDK缺少公共Dart协议声明');
  source=resolve(root,declared);
 }
 const spec=readFileSync(join(source,'pubspec.yaml'),'utf8');
 if(!/^name: citizen_protocol$/m.test(spec)||!/^version: 1\.0\.0$/m.test(spec))throw Error('公共Dart协议声明不匹配');
 for(const name of ['pubspec.yaml','lib'])copy(join(source,name),join(directory,'protocol',name));
 const pub=join(directory,'pubspec.yaml'),before=readFileSync(pub,'utf8');
 const after=before.replace(/(  citizen_protocol:\n    path:) [^\n]+/u,'$1 protocol');
 if(after===before&&!before.includes('  citizen_protocol:\n    path: protocol\n'))throw Error('SDK未声明公共Dart协议包');
 writeFileSync(pub,after);
 const lock=join(directory,'pubspec.lock'),original=readFileSync(lock,'utf8');
 const records=v=>v.replace(/^  citizen_protocol:\n(?: {4}.*\n)*/m,'').split(/\r?\n/).filter(v=>v.trim()).join('\n');
 run(join(env.FLUTTER_ROOT||join(tool,'flutter'),'bin/flutter'),['pub','get',...(process.env.GITHUB_ACTIONS==='true'?[]:['--offline'])],directory);
 if(records(original)!==records(readFileSync(lock,'utf8')))throw Error('公共协议包装配改变了其它锁定依赖');
}
// 链规通过公民链公共接口原样交付，SDK源码不保存另一份。 / Export verbatim owner data through the public chains interface.
const exportChains=(directory,manifest=join(root,'Cargo.toml'))=>{
 const metadata=JSON.parse(run('cargo',['metadata','--locked','--format-version','1','--manifest-path',manifest],dirname(manifest),{},true));
 const owned=metadata.packages.find(p=>p.name==='chains');if(!owned)throw Error('缺少公民链公共链规模块声明');
 run('cargo',['run','--locked','--release','--manifest-path',owned.manifest_path,'--bin','chains','--','export',directory],dirname(manifest));
};
if(command==='protocol'){
 if(!target)throw Error('缺少SDK交付目录');stageProtocol(resolve(target),input?resolve(input):undefined);
 console.log(JSON.stringify({output:resolve(target)}));
}else if(command==='chains'){
 if(!target)throw Error('缺少完整链规交付目录');exportChains(resolve(target),input?resolve(input):join(root,'Cargo.toml'));
 console.log(JSON.stringify({output:resolve(target)}));
}else{
const base=join(root,'build');mkdirSync(base,{recursive:true});const work=mkdtempSync(join(base,target.toLowerCase()+'-')),output=join(work,'output');env.CARGO_TARGET_DIR=join(base,'rust');
for(const name of ['pubspec.yaml','pubspec.lock','LICENSE','LICENSE-MIT','lib','include','darwin','android'])if(existsSync(join(root,name)))copy(join(root,name),join(output,name));copy(join(root,'core/cpp'),join(output,'core/cpp'));exportChains(join(output,'chains'));stageProtocol(output);
const heads=join(work,'private');put(join(heads,'citizensdk_internal.h'),'#pragma once\n#include "citizensdk.h"\n#ifdef __cplusplus\nextern "C" {\n#endif\nint32_t citizensdk_store_generation(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,uint8_t*);\nint32_t citizensdk_store_generations(const citizensdk_store_v1_t*,citizensdk_host_wallet_key_ref_v1_t*,uint64_t,uint64_t*);\nint32_t citizensdk_store_object(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,const citizensdk_bytes_view_t*,const citizensdk_mutable_bytes_view_t*,uint64_t*,uint8_t*);\n#ifdef __cplusplus\n}\n#endif\n');put(join(heads,'module.modulemap'),'module CitizenSDKInternal { header "citizensdk_internal.h" export * }\n');
const cargo=(triple,type,extra={},rustc=[])=>{run('cargo',['rustc','--locked','--release','--manifest-path',join(root,'Cargo.toml'),'--lib','--crate-type',type,'--target',triple,...(rustc.length?['--',...rustc]:[])],root,extra);return join(env.CARGO_TARGET_DIR,triple,'release');};
const zxing=join(tool,'sources/zxing-cpp-3.1.1');if(!existsSync(join(zxing,'core/src/ZXingC.h')))throw Error('缺少完整ZXing-C++ 3.1.1源码');
const qr=(dir,args)=>{run('cmake',['-S',join(root,'core/cpp'),'-B',dir,'-G','Ninja','-DCMAKE_MAKE_PROGRAM='+join(tool,'bin/ninja'),'-DCMAKE_BUILD_TYPE=Release','-DCITIZENSDK_ZXING_SOURCE_DIR='+zxing,'-DCITIZENSDK_DART_INCLUDE_DIR='+join(tool,'flutter/bin/cache/dart-sdk/include'),...args]);run('cmake',['--build',dir,'--parallel','4']);return [join(dir,'libcitizensdk_qr.a'),join(dir,'libcitizensdk_dart.a'),join(dir,'zxing/core/libZXing.a')];};
if(target==='Apple'){
 const frames=[];for(const [triple,sdk,deployment]of [['aarch64-apple-ios','iphoneos','16.0'],['aarch64-apple-ios-sim','iphonesimulator','16.0'],['aarch64-apple-darwin','macosx','13.0']]){
 const sysroot=run('/usr/bin/xcrun',['--sdk',sdk,'--show-sdk-path'],root,{},true),core=cargo(triple,'staticlib',{IPHONEOS_DEPLOYMENT_TARGET:deployment,MACOSX_DEPLOYMENT_TARGET:'13.0'}),slice=join(work,triple),frame=join(slice,'CitizenSDK.framework');mkdirSync(join(frame,'Modules/CitizenSDK.swiftmodule'),{recursive:true});for(const name of ['citizensdk.h','citizensdk_types.h','citizensdk_qr.h','citizensdk_dart.h'])copy(join(root,'include',name),join(frame,'Headers',name));put(join(frame,'Headers/CitizenSDKPublic.h'),'#include "citizensdk.h"\n#include "citizensdk_qr.h"\n#include "citizensdk_dart.h"\n');put(join(frame,'Modules/module.modulemap'),'framework module CitizenSDK { umbrella header "CitizenSDKPublic.h" export * module * { export * } }\n');
 const libraries=[join(core,'libcitizensdk.a'),...qr(join(slice,'qr'),['-DCMAKE_SYSTEM_NAME='+(sdk==='macosx'?'Darwin':'iOS'),'-DCMAKE_OSX_SYSROOT='+sysroot,'-DCMAKE_OSX_ARCHITECTURES=arm64','-DCMAKE_OSX_DEPLOYMENT_TARGET='+deployment])],swiftTarget=sdk==='macosx'?'arm64-apple-macos13.0':sdk==='iphoneos'?'arm64-apple-ios16.0':'arm64-apple-ios16.0-simulator',module=sdk==='macosx'?'arm64-apple-macos':sdk==='iphoneos'?'arm64-apple-ios':'arm64-apple-ios-simulator';
 put(join(frame,'Info.plist'),JSON.stringify({CFBundleExecutable:'CitizenSDK',CFBundleIdentifier:'org.citizen.sdk',CFBundleName:'CitizenSDK',CFBundlePackageType:'FMWK',CFBundleVersion:'2.0.0',CFBundleShortVersionString:'2.0.0',MinimumOSVersion:deployment}));run('/usr/bin/plutil',['-convert','xml1',join(frame,'Info.plist')]);copy(join(output,'chains'),join(frame,'chains'));
 run('/usr/bin/xcrun',['--sdk',sdk,'swiftc','-language-mode','5','-parse-as-library','-emit-library','-emit-module','-enable-library-evolution','-module-name','CitizenSDK','-target',swiftTarget,'-sdk',sysroot,'-F',slice,'-I',heads,'-Xcc','-I'+join(frame,'Headers'),'-import-underlying-module','-emit-module-path',join(frame,'Modules/CitizenSDK.swiftmodule',module+'.swiftmodule'),'-emit-module-interface-path',join(frame,'Modules/CitizenSDK.swiftmodule',module+'.swiftinterface'),...readdirSync(join(root,'darwin/src')).filter(n=>n.endsWith('.swift')).map(n=>join(root,'darwin/src',n)),...libraries.flatMap(p=>['-Xlinker','-force_load','-Xlinker',p]),'-framework','Security','-framework','LocalAuthentication','-framework','AVFoundation','-framework','CoreVideo','-framework','ImageIO','-lsqlite3','-lc++','-lz','-liconv','-lresolv','-Xlinker','-install_name','-Xlinker','@rpath/CitizenSDK.framework/CitizenSDK','-o',join(frame,'CitizenSDK')]);frames.push(frame);}
 run('/usr/bin/xcrun',['xcodebuild','-create-xcframework',...frames.flatMap(p=>['-framework',p]),'-output',join(output,'darwin/CitizenSDK.xcframework')]);
}else{
 const ndk=join(tool,'android/ndk/28.2.13676358'),bin=join(ndk,'toolchains/llvm/prebuilt/darwin-x86_64/bin'),extra={CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER:join(bin,'aarch64-linux-android24-clang'),CC_aarch64_linux_android:join(bin,'aarch64-linux-android24-clang'),AR_aarch64_linux_android:join(bin,'llvm-ar')},core=cargo('aarch64-linux-android','cdylib',extra,['-C','link-arg=-Wl,-soname,libcitizensdk.so']),stage=join(work,'core/arm64-v8a');copy(join(core,'libcitizensdk.so'),join(stage,'libcitizensdk.so'));
 const metadata=JSON.parse(run('cargo',['metadata','--locked','--format-version','1','--filter-platform','aarch64-linux-android'],root,extra,true)),verifier=metadata.packages.find(p=>p.name==='rustls-platform-verifier-android');if(!verifier)throw Error('缺少原锁证书组件');copy(join(dirname(verifier.manifest_path),'maven'),join(output,'android/maven'));put(join(output,'android/src/AndroidManifest.xml'),'<manifest xmlns:android="http://schemas.android.com/apk/res/android" />');
 const gradle=join(work,'gradle-project');for(const name of ['settings.gradle','build.gradle','native/build.gradle'])put(join(gradle,name),'apply from: new File(System.getenv("CITIZENSDK_SOURCE_DIR"), "android/'+(name==='native/build.gradle'?'build.gradle':name)+'")\n');put(join(gradle,'local.properties'),'sdk.dir='+join(tool,'android')+'\ncmake.dir='+join(tool,'cmake')+'\n');run('gradle',['--no-daemon','--project-cache-dir',join(work,'gradle-cache'),'-p',gradle,':native:assembleRelease'],root,{...extra,CITIZENSDK_SOURCE_DIR:output,CITIZENSDK_WORK_DIR:work,CITIZENSDK_ANDROID_BUILD_DIR:join(work,'gradle-output'),CITIZENSDK_ANDROID_CORE_DIR:stage,CITIZENSDK_INTERNAL_INCLUDE_DIR:heads,CITIZENSDK_ZXING_SOURCE_DIR:zxing,CITIZENSDK_FLUTTER_ROOT:env.FLUTTER_ROOT});
 const aar=join(work,'gradle-output/native/outputs/aar/native-release.aar'),unpack=join(work,'aar');
 mkdirSync(unpack);run('/usr/bin/unzip',['-q',aar,'jni/arm64-v8a/libcitizensdk_jni.so','-d',unpack]);
 const coreLibrary=join(stage,'libcitizensdk.so'),jni=join(unpack,'jni/arm64-v8a/libcitizensdk_jni.so');
 // 手机按 ELF 库名解析依赖；构建机绝对路径不能进入 JNI 的 DT_NEEDED。 / The mobile phone resolves dependency by ELF library name; the absolute path of the builder cannot enter JNI's DT_NEEDED.
 const dynamic=file=>run(join(bin,'llvm-readelf'),['-d',file],root,{},true);
 if (!/\(SONAME\).*\[libcitizensdk\.so\]/.test(dynamic(coreLibrary))) throw Error('Android Core 的 DT_SONAME 必须为 libcitizensdk.so');
 const needed=[...dynamic(jni).matchAll(/\(NEEDED\).*\[([^\]]+)\]/g)].map(match=>match[1]);
 if (!needed.includes('libcitizensdk.so') || needed.some(name=>name.startsWith('/'))) throw Error('Android JNI 的 DT_NEEDED 必须按库名引用 libcitizensdk.so，且不得含绝对路径');
 copy(aar,join(output,'android/citizensdk.aar'));
 copy(coreLibrary,join(output,'android/src/main/jniLibs/arm64-v8a/libcitizensdk.so'));
 copy(jni,join(output,'android/src/main/jniLibs/arm64-v8a/libcitizensdk_jni.so'));
}
console.log(JSON.stringify({work,output}));
// 消费者只使用本轮输出，不能用裸Rust库冒充完整平台SDK。 / Consumers only use this round of output, and cannot use the naked Rust library to pretend to be the complete platform SDK.

}
