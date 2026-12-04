// 验证SDK构建隔离、原锁与缓存复用、版本边界及进程组收尾。 / Verify SDK construction isolation, original lockfile and cache reuse, version boundary and process group closing.

import test from 'node:test';
import {execFileSync,spawnSync} from 'node:child_process';
import assert from 'node:assert/strict';
import {mkdirSync,mkdtempSync,readFileSync,writeFileSync,rmSync,existsSync,symlinkSync,readlinkSync,readdirSync,statSync,lstatSync,renameSync,cpSync,unlinkSync} from 'node:fs';
import {dirname,isAbsolute,join,basename,relative,resolve} from 'node:path';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {describeAction,tools,nativeSources} from '../../scripts/config.mjs';
import * as productConfig from '../../scripts/config.mjs';
const root=fileURLToPath(new URL('../../',import.meta.url)).replace(/[\\/]$/u,'');
import {selectCc58,applyDependencies,claimCache,configureDesktopFlutter,createDesktopFlutter,createFlutterSourceView,clean,setVersion,flutterChecks,waitGroup,testOptions,testReport,run,instrumentationReport,sqliteLinkEnv,headerChecks,sdkName as platformName,verifyPackage as platformPackage,consume as platformConsume,verifyComplete as platformComplete,verifyConsumer as platformConsumer,assemblePackage,materializeDependencies,prepareTestFixture,inspectArchive,packagePlatform} from '../../scripts/automation.mjs';
const workflowFiles=['android.yml','apple.yml','windows.yml','linuxarm.yml'];
const workflowText=()=>workflowFiles.map(name=>readFileSync(join(root,'.github/workflows',name),'utf8')).join('\n');
const sdkName=version=>platformName(version,'android');
const verifyPackage=(directory,identity)=>platformPackage(directory,{platform:'android',...identity});
const consume=options=>platformConsume({platform:'android',...options});
const verifyComplete=project=>platformComplete(project,'android');
const verifyConsumer=(project,source=root,version,dependency)=>platformConsumer(project,source,version,dependency,'android');
function fixture(t){const base=join(root,'target/test');mkdirSync(base,{recursive:true});const work=mkdtempSync(join(base,'regression-'));t.after(()=>rmSync(work,{recursive:true,force:true}));return work;}

test('Unix收尾只读取准确进程组，无成员或已退出Z状态不被其他任务阻塞',async()=>{
 const env={LANG:'C'};
 for(const stdout of ['1 Ss\n14567 R+\n','4567 Z\n',' 4567 Z+\r\n 4567 Zs\r\n 8 Ss\r\n']){
  let reads=0;await waitGroup(4567,{env,inspect:(command,args,options)=>{
   reads++;assert.equal(command,'ps');assert.deepEqual(args,['-A','-o','pgid=','-o','stat=']);assert.deepEqual(options,{env,encoding:'utf8',maxBuffer:16*1024**2});return {status:0,stdout};
  },pause:async()=>assert.fail('已退出不能继续等待')});assert.equal(reads,1);
 }
});
test('Unix活动后代必须按原间隔等待至消失，不能将其他进程组当作本轮成员',async()=>{
 const snapshots=['4567 S+\n14567 R\n','4567 R\n','14567 R\n'],pauses=[];let reads=0;
 await waitGroup(4567,{attempts:2,inspect:()=>({status:0,stdout:snapshots[reads++]}),pause:async ms=>pauses.push(ms)});
 assert.equal(reads,3);assert.deepEqual(pauses,[100,100]);
});
test('Unix读取权限、解析或等待失败均保留现场，不把未知状态当退出',async()=>{
 const denied=Object.assign(new Error('synthetic read denial'),{code:'EPERM'});
 const cases=[
  ()=>{throw denied;},()=>({error:denied,status:null,stdout:''}),()=>({status:1,stdout:'1 Ss\n'}),
  ()=>({status:0,signal:'SIGTERM',stdout:'1 Ss\n'}),()=>({status:0,stdout:''}),
  ()=>({status:0,stdout:'invalid'}),()=>({status:0,stdout:'4567 S extra\n'}),
  ()=>({status:0,stdout:'9007199254740992 S\n'}),()=>({status:0,stdout:null}),
 ];
 for(const inspect of cases)await assert.rejects(waitGroup(4567,{inspect,pause:async()=>assert.fail('读取失败不能重试')}),error=>error.keepWork===true);
 await assert.rejects(waitGroup(4567,{inspect:()=>{throw denied;}}),error=>error.keepWork===true&&error.cause===denied);
 const interrupted=new Error('synthetic wait interruption');
 await assert.rejects(waitGroup(4567,{inspect:()=>({status:0,stdout:'4567 S\n'}),pause:async()=>{throw interrupted;}}),error=>error.keepWork===true&&error.cause===interrupted);
 for(const pid of [0,1,-1,NaN,2147483648])await assert.rejects(waitGroup(pid,{inspect:()=>assert.fail('非法组身份不能读取进程表')}),error=>error.keepWork===true);
});
test('Unix活动或未知成员超时仍失败，取消核对不增加原等待期限',async()=>{
 for(const state of ['S','R+','?','Zunknown'])for(const attempts of [0,2]){
  let reads=0;const pauses=[];await assert.rejects(waitGroup(4567,{attempts,inspect:()=>{reads++;return {status:0,stdout:'4567 '+state+'\n'};},pause:async ms=>pauses.push(ms)}),error=>error.keepWork===true);
  assert.equal(reads,attempts+1);assert.deepEqual(pauses,Array(attempts).fill(100));
 }
});
test('SDK四平台独立派发main且无手填输入，拒绝旧总包坐标',()=>{
 for(const [platform,workflow]of Object.entries(productConfig.workflows))
  assert.deepEqual(describeAction({flow:'release',platform,inputs:{arbitrary:'unchanged'}}),{repository:'crcfrcn/citizensdk',workflow,ref:'main',inputs:{}});
 assert.deepEqual(Object.keys(productConfig.workflows),['android','apple','windows','linux-arm']);
 for(const args of [{flow:'cleanup',platform:'android'},{flow:'release',platform:'sdk'},{flow:'release',platform:'ios'}])assert.throws(()=>describeAction(args));
});
test('隔离副本使用唯一根Cargo与真实Core，原锁和正式源码不被版本写入污染',t=>{
 const work=fixture(t),output=createFlutterSourceView(root,join(work,'project'));
 for(const name of ['Cargo.toml','Cargo.lock','core/src/lib.rs'])assert.ok(readFileSync(join(root,name)).equals(readFileSync(join(output,name))));
 for(const name of ['ffi','types','store','qr','sign','net'])assert.equal(existsSync(join(output,name)),false);
 assert.match(readFileSync(join(output,'Cargo.toml'),'utf8'),/path\s*=\s*"smoldot\/light-base"/u);
 setVersion(output,'1.2.3');assert.match(readFileSync(join(output,'pubspec.yaml'),'utf8'),/^version: 1\.2\.3$/mu);assert.doesNotMatch(readFileSync(join(root,'pubspec.yaml'),'utf8'),/^version: 1\.2\.3$/mu);assert.throws(()=>createFlutterSourceView(root,output));
});
test('自有源码目录最多三级，文件名不计入目录层级，上游与工具生成物沿用标准结构',()=>{
 // GitHub强制的工具配置目录由唯一工作流合同单独检查，不属于SDK源码目录。 / The tool configuration directory required by GitHub is checked separately by the unique workflow contract and does not belong to the SDK source code directory.
 const excluded=new Set(['.git','.github','target','build','.dart_tool','.gradle','node_modules','Pods','.DS_Store']);
 function visit(at,depth){const children=readdirSync(at,{withFileTypes:true}).filter(entry=>!excluded.has(entry.name)&&!(depth===0&&entry.name==='smoldot'));assert.ok(children.length>=2,at);for(const entry of children){if(entry.isDirectory()){assert.ok(depth+1<=3,join(at,entry.name));visit(join(at,entry.name),depth+1);}}}
 assert.equal(existsSync(join(root,'test')),false);assert.equal(existsSync(join(root,'tests')),false);for(const name of ['api','models','platform'])assert.equal(existsSync(join(root,'lib/test',name)),false);
 const directories=readdirSync(join(root,'lib'),{withFileTypes:true}).filter(entry=>entry.isDirectory()).map(entry=>entry.name).sort();assert.deepEqual(directories,['api','models','platform','test']);
 for(const name of directories)assert.equal(readdirSync(join(root,'lib',name),{withFileTypes:true}).some(entry=>entry.isDirectory()),false);
 for(const name of ['api_test.dart','contract_test.dart','models_test.dart','bind_test.dart','ffi_test.dart','fixture.dart','assets_test.dart','build.test.mjs','cpp.cc'])assert.ok(existsSync(join(root,'lib/test',name)),name);
 visit(root,0);
});
test('Android两种构建只消费唯一清单和配置，交付保留共同输入',t=>{
 const android=join(root,'android'),walk=directory=>readdirSync(directory,{withFileTypes:true}).flatMap(entry=>entry.isDirectory()?walk(join(directory,entry.name)):[join(directory,entry.name)]);
 const bindingPaths=execFileSync('git',['ls-files','--','android/src'],{cwd:root,encoding:'utf8'})
  .split(/\r?\n/u).filter(file=>/\/bind\.kt$/iu.test(file));
 assert.deepEqual(bindingPaths,['android/src/bind.kt']);
 const manifests=walk(android).filter(file=>basename(file)==='AndroidManifest.xml');
 assert.deepEqual(manifests,[join(android,'src/AndroidManifest.xml')]);
 assert.equal(existsSync(join(android,'native')),false);
 const config=readFileSync(join(android,'build.gradle'),'utf8'),filter=readFileSync(join(root,'.pubignore'),'utf8');
 assert.deepEqual(walk(android).filter(file=>basename(file)==='build.gradle'),[join(android,'build.gradle')]);
 assert.equal((config.match(/manifest\.srcFile\(new File\(androidRoot, 'src\/AndroidManifest[.]xml'\)\)/gu)||[]).length,1);
 assert.equal((config.match(/manifest\.srcFile\(/gu)||[]).length,2);
 assert.match(config,/if \(testManifest\) manifest[.]srcFile\(testManifest\)/u);
 assert.match(config,/System[.]getenv\('CITIZENSDK_TEST_MANIFEST'\)/u);
 assert.ok(config.includes("'src/AndroidManifest.xml'"));assert.ok(config.includes("'rules.pro'"));
 assert.equal((config.match(/tasks\.register\('prepareSdkAssets'/gu)||[]).length,1);
 assert.equal((config.match(/implementation 'rustls:rustls-platform-verifier:/gu)||[]).length,1);
 assert.doesNotMatch(config,/citizensdk-unconfigured|sourceSet\.java\.srcDirs|java\.exclude/u);
 assert.doesNotMatch(filter,/^\/android\/(?:src\/AndroidManifest\.xml|rules\.pro)$/mu);
 const output=createFlutterSourceView(root,join(fixture(t),'shared'));
 for(const name of ['android/src/AndroidManifest.xml','android/rules.pro'])assert.ok(readFileSync(join(output,name)).equals(readFileSync(join(root,name))));
});
test('Flutter交付保留唯一平面Android与Darwin源，不生成包目录副本',t=>{
 const work=fixture(t),output=createFlutterSourceView(root,join(work,'package'));
 for(const name of ['android/flutter/plugin.kt','android/src/sdk.kt','darwin/flutter/plugin.swift'])assert.ok(readFileSync(join(root,name)).equals(readFileSync(join(output,name))));
 assert.equal(existsSync(join(output,'android/src/main/kotlin')),false);
});

// 真实缓存解析与命令接续只替换进程执行，不启动合成工具或另建工具来源。 / Real cache parsing and command continuation only replace process execution, and do not start the synthetic tool or build another tool source.
test('Flutter两端接续工程记录的CMake和CTest，保留参数与各自环境',async t=>{
 const work=fixture(t),tools=join(work,'Flutter tools'),cmake=join(tools,'cmake'),ctest=join(tools,'ctest');mkdirSync(tools);writeFileSync(cmake,'synthetic');writeFileSync(ctest,'synthetic');
 writeFileSync(join(work,'CMakeCache.txt'),'# Flutter generated\r\nCMAKE_COMMAND:INTERNAL='+cmake+'\r\nCMAKE_CTEST_COMMAND:INTERNAL='+ctest+'\r\n');
 const env={CITIZENSDK_TEST_WORK_DIR:work},testEnv={...env,LD_LIBRARY_PATH:work};
 for(const label of ['LinuxFlutter','WindowsFlutter']){
  const calls=[];await flutterChecks(work,label,{env,testEnv,runImpl:async(command,args,options)=>{calls.push({command,args,options});}});
  assert.deepEqual(calls,[{command:cmake,args:['--build',work,'--config','Release','--target','citizensdk_flutter_test','--parallel'],options:{env}},{command:ctest,args:['--test-dir',work,'-C','Release','-L',label,'--no-tests=error','--output-on-failure'],options:{env:testEnv}}]);
 }
});
test('Flutter工程工具记录缺失、重复或路径无效时，在任何工具启动前失败',async t=>{
 const work=fixture(t),cmake=join(work,'cmake'),ctest=join(work,'ctest'),cache=join(work,'CMakeCache.txt');writeFileSync(cmake,'synthetic');writeFileSync(ctest,'synthetic');
 const valid='CMAKE_COMMAND:INTERNAL='+cmake+'\nCMAKE_CTEST_COMMAND:INTERNAL='+ctest+'\n';let calls=0;
 const runImpl=async()=>{calls++;};
 await assert.rejects(flutterChecks(work,'WindowsFlutter',{runImpl}),{code:'ENOENT'});
 for(const text of ['',valid.replace(/^CMAKE_COMMAND[^\n]*\n/u,''),valid.replace(/CMAKE_CTEST_COMMAND[^\n]*\n/u,''),valid+'CMAKE_COMMAND:INTERNAL='+cmake+'\n',valid+'CMAKE_CTEST_COMMAND:FILEPATH='+ctest+'\n',valid.replace('CMAKE_COMMAND:INTERNAL=','CMAKE_COMMAND:FILEPATH='),valid.replace(cmake,''),valid.replace(cmake,'relative/cmake'),valid.replace(ctest,join(work,'missing')),valid.replace(ctest,work)]){
  writeFileSync(cache,text);await assert.rejects(flutterChecks(work,'WindowsFlutter',{runImpl}),/Flutter工程工具/u);
 }
 assert.equal(calls,0);
});
test('Flutter构建或CTest真实失败直接传播，不重试或换回PATH工具',async t=>{
 const work=fixture(t),cmake=join(work,'cmake'),ctest=join(work,'ctest');writeFileSync(cmake,'synthetic');writeFileSync(ctest,'synthetic');writeFileSync(join(work,'CMakeCache.txt'),'CMAKE_COMMAND:INTERNAL='+cmake+'\nCMAKE_CTEST_COMMAND:INTERNAL='+ctest+'\n');
 for(const stage of [cmake,ctest]){
  const calls=[],failure=Error('synthetic process failure');await assert.rejects(flutterChecks(work,'WindowsFlutter',{runImpl:async command=>{calls.push(command);if(command===stage)throw failure;}}),error=>error===failure);
  assert.deepEqual(calls,stage===cmake?[cmake]:[cmake,ctest]);
 }
});
test('桌面工程保留官方模板的Dart语言版本与入口，SDK只替换依赖',async t=>{
 for(const windows of [false,true]){
  const work=fixture(t),project=join(work,'source'),sdk=join(work,'sdk');mkdirSync(project);writeFileSync(join(project,'pubspec.lock'),'original lock');
  const main='void main() { MainAxisAlignment value = .center; }',runner=join(work,'flutter-consumer');
  await configureDesktopFlutter({work,windows,platform:windows?'windows':'linux',sdk,project,env:{FLUTTER_ROOT:join(work,'tools')},run:async(command,args)=>{
   assert.equal(args[0],'create');assert.equal(args.at(-1),runner);mkdirSync(join(runner,'lib'),{recursive:true});
   writeFileSync(join(runner,'pubspec.yaml'),'name: original\nenvironment:\n  sdk: ^3.14.0\n');writeFileSync(join(runner,'lib/main.dart'),main);
  }});
  assert.match(readFileSync(join(runner,'pubspec.yaml'),'utf8'),/^  sdk: \^3\.14\.0$/mu);
  assert.equal(readFileSync(join(runner,'lib/main.dart'),'utf8'),main);
  assert.equal(readFileSync(join(runner,'pubspec.lock'),'utf8'),'original lock');
 }
});
test('桌面Flutter工程使用同一本轮原生安装链规，缺件直接失败',async t=>{
 for(const target of ['LinuxARM','Windows']){
  const work=fixture(t),installed=join(work,'native'),chains=join(installed,'share/citizensdk/chains');
  mkdirSync(chains,{recursive:true});writeFileSync(join(chains,'citizenchain-cn.json'),'synthetic installed country');
  const sdk=join(work,'flutter-sdk'),runner=join(work,'flutter-consumer');let calls=0;
  await createDesktopFlutter(root,work,{SDK_VERSION:'1.2.3',FLUTTER_ROOT:join(work,'tools')},target,installed,{runImpl:async(_command,args)=>{
   calls++;assert.equal(args[0],'create');
   assert.equal(readFileSync(join(sdk,'chains/citizenchain-cn.json'),'utf8'),'synthetic installed country');
   mkdirSync(runner);writeFileSync(join(runner,'pubspec.yaml'),'environment:\n  sdk: ^3.14.0\n');
  }});
  assert.equal(calls,1);
  assert.equal(readFileSync(join(chains,'citizenchain-cn.json'),'utf8'),'synthetic installed country');
  const missing=fixture(t);mkdirSync(join(missing,'native'));
  await assert.rejects(createDesktopFlutter(root,missing,{SDK_VERSION:'1.2.3'},target,join(missing,'native'),{runImpl:async()=>assert.fail('链规缺失不能进入Flutter')}),{code:'ENOENT'});
 }
});
test('缺少任一真实宿主不得冒充完整SDK',t=>{assert.throws(()=>verifyComplete(fixture(t)));});
test('缓存被占用时立即回到本轮目录，不等待或删除其他任务的锁',t=>{const work=fixture(t),first=claimCache(work),second=claimCache(work);try{assert.equal(second.cargo,join(work,'rust'));second.release();}finally{first.release();}});

test('SDK组包保留Apple标准内部链接，外部源码链接必须拒绝',t=>{
 const work=fixture(t),source=join(work,'source'),frame='darwin/CitizenSDK.xcframework/macos-arm64/CitizenSDK.framework';mkdirSync(join(source,frame,'Versions/A/Headers'),{recursive:true});writeFileSync(join(source,frame,'Versions/A/Headers/citizensdk.h'),'public');symlinkSync('A',join(source,frame,'Versions/Current'));symlinkSync('Versions/Current/Headers',join(source,frame,'Headers'));
 const output=createFlutterSourceView(source,join(work,'project'));assert.equal(readlinkSync(join(output,frame,'Headers')),'Versions/Current/Headers');assert.equal(readFileSync(join(output,frame,'Headers/citizensdk.h'),'utf8'),'public');
 writeFileSync(join(work,'outside'),'outside');symlinkSync('../outside',join(source,'escaped'));assert.throws(()=>createFlutterSourceView(source,join(work,'rejected')),/链接越界/u);
});

// 模拟Cargo同时保留正式库和deps同名副本；真实链接输入只允许来自所属工具的最终输出。 / Simulated Cargo retains a copy of the same name as the official library and deps at the same time; real link input only allows the final output from the tool to which it belongs.
test('Apple静态链接只消费正式输出，同名缓存副本不构成冲突或替代来源',t=>{
 const workflow=workflowText();
 const code=/<<'SDK_APPLE_LIBRARIES'\n([\s\S]*?)\n          SDK_APPLE_LIBRARIES/u.exec(workflow)?.[1];
 assert.ok(code);
 const start=code.indexOf('function appleLibraries('),end=code.indexOf('          console.log(',start);
 assert.ok(start>=0&&end>start);
 const appleLibraries=Function('lstatSync','join','return ('+code.slice(start,end).trim()+')')(lstatSync,join);
 const work=fixture(t),core=join(work,'release'),qr=join(work,'qr');
 const primary=[join(core,'libcitizensdk.a'),join(qr,'libcitizensdk_qr.a'),join(qr,'libcitizensdk_dart.a'),join(qr,'zxing/core/libZXing.a')];
 for(const [index,file]of primary.entries()){mkdirSync(join(file,'..'),{recursive:true});writeFileSync(file,'final-'+index);}
 for(const [index,file]of [join(core,'deps/libcitizensdk.a'),join(qr,'other/libZXing.a')].entries()){mkdirSync(join(file,'..'),{recursive:true});writeFileSync(file,'internal-'+index);}
 assert.deepEqual(appleLibraries(core,qr).map(file=>readFileSync(file,'utf8')),['final-0','final-1','final-2','final-3']);
 rmSync(primary[0]);assert.throws(()=>appleLibraries(core,qr),{code:'ENOENT'});
 writeFileSync(primary[0],'');assert.throws(()=>appleLibraries(core,qr),/缺失或为空/u);
});

const SHA='a'.repeat(40);

function packageFiles(t){
 const directory=fixture(t),source={sourceRun:1,sourceAttempt:1,sourceSha:SHA,version:'1.1.1'},name=sdkName(source.version),zip=Buffer.from('仅用于完整性边界的合成字节，不是SDK产物');
 const digest=value=>createHash('sha256').update(value).digest('hex'),proof={product_id:'citizensdk',platform:'android',software_version:source.version,git_commit_sha:SHA,producer_run_id:1,producer_run_attempt:1,dependencies:{cc58:{version:'1.51.2',tag:'v1.51.2',commit:'b'.repeat(40),lock_sha256:'c'.repeat(64)}},assets:[{name:name+'.zip',sha256:digest(zip)}]},json=JSON.stringify(proof);
 writeFileSync(join(directory,name+'.zip'),zip);writeFileSync(join(directory,name+'.json'),json);writeFileSync(join(directory,name+'.sha256'),digest(zip)+'  '+name+'.zip\n'+digest(json)+'  '+name+'.json\n');return {directory,source,name,proof};
}
test('本地产物完整且来源相符才允许装配；篡改、额外文件、链接、错误来源拒绝',async t=>{
 const valid=packageFiles(t);assert.deepEqual(await verifyPackage(valid.directory,valid.source),valid.proof);
 for(const version of [undefined,'../1.0.0','01.0.0','1.0.0\n','1'.repeat(65)])await assert.rejects(verifyPackage(valid.directory,{...valid.source,version}),/产物版本无效/u);
 for(const change of ['bytes','extra','link','source','json']){const value=packageFiles(t);
  if(change==='bytes')writeFileSync(join(value.directory,value.name+'.zip'),'changed');
  if(change==='extra')writeFileSync(join(value.directory,'extra'),'extra');
  if(change==='link'){rmSync(join(value.directory,value.name+'.zip'));symlinkSync(value.name+'.json',join(value.directory,value.name+'.zip'));}
  if(change==='source')value.source.sourceAttempt=2;if(change==='json')writeFileSync(join(value.directory,value.name+'.json'),'null');
  await assert.rejects(verifyPackage(value.directory,value.source));
 }
});

test('四个平台只等待本平台原生件和候选包，独立发布正式Release',()=>{
 assert.deepEqual(readdirSync(join(root,'.github/workflows')).sort(),[...workflowFiles].sort());
 for(const [platform,details]of Object.entries(productConfig.platforms)){
  const workflow=readFileSync(join(root,'.github/workflows',details.workflow),'utf8');
  assert.ok(workflow.includes('name: 公民SDK·'+details.name));
  assert.ok(workflow.includes('SDK_KEY: '+platform));
  assert.match(workflow,/complete:\n    needs:\n      - select\n      - native/u);
  assert.match(workflow,/publish:\n    needs:\n      - select\n      - complete\n      - consume_zip/u);
  assert.doesNotMatch(workflow,/matrix:|needs:.*(?:android|apple|windows|linux)|SDK_RUNNER|SDK_VALIDATION|workflow_call:|gh cache delete/u);
  assert.match(workflow,/node scripts\/automation.mjs consume/u);
  assert.match(workflow,/gh release create[\s\S]*--draft/u);
  assert.match(workflow,/gh release edit.*--draft=false --prerelease=false --latest=false/u);
  assert.match(workflow,/concurrency:\n  group:/u);
 }
});
test('工作流从正式Release自动递增，忽略草稿预发布并保留源码主版本下限',()=>{
 const workflow=workflowText();
 const block=/node --input-type=module >> "\$GITHUB_OUTPUT" <<'NODE'\n([\s\S]*?)          NODE/u.exec(workflow);assert.ok(block);
 const program=block[1].replace(/^          /gmu,'').replace(/^import .*\n/gmu,'');
 const calculate=new Function('readFileSync','process','console',program);
 for(const [declared,previous,expected] of [['2.0.0',null,'2.0.0'],['2.0.0','1.0.99','2.0.0'],['2.0.0','2.0.5','2.0.6'],['2.1.0','2.0.99','2.1.0'],['2.0.0','3.0.5','3.0.6']]){
  const release=(version,extra={})=>({draft:false,prerelease:false,published_at:'2026-11-02',body:JSON.stringify({product_id:'citizensdk',platform:'android',software_version:version}),...extra});
  const rows=[release('9.0.0',{draft:true}),release('8.0.0',{prerelease:true}),...previous?[release(previous)]:[]],lines=[];
  const read=path=>{if(path==='pubspec.yaml')return 'version: '+declared+'\n';assert.equal(path,'/work/releases.json');return JSON.stringify([rows]);};
  calculate(read,{env:{RUNNER_TEMP:'/work',SDK_KEY:'android'}},{log:value=>lines.push(value)});
  assert.deepEqual(lines,['version='+expected]);
 }
 assert.throws(()=>calculate(path=>path==='pubspec.yaml'?'version: 02.0.0\n':'[[]]',
  {env:{RUNNER_TEMP:'/work',SDK_KEY:'android'}},{log:()=>assert.fail('无效版本不得写入输出')}),/SDK版本声明无效/u);
});
// 执行工作流原片段；工具请求用本轮合成代理记录，禁止访问真实网络或安装工具。 / Execute the original fragment of the workflow; the tool requests to use this round of synthetic proxy records, and prohibits access to the real network or installation tools.
function workflowEntry(anchor){
 const entries=workflowText().split(/(?=^      - )/mu).filter(entry=>entry.startsWith('      - '));
 const names={tools:'读取本产品工具声明',cache:'恢复官方增量缓存',save:'保存官方增量缓存',cmake:'准备官方CMake',android:'准备官方Android和Gradle'};
 const match=entries.find(entry=>anchor.startsWith('name: ')?entry.includes(anchor):names[anchor]?entry.includes('name: '+names[anchor]+'\n'):anchor==='node'?entry.includes('uses: actions/setup-node@'):anchor==='nodesave'?entry.includes("if: ${{ steps.nodecache.outputs.cache-hit != 'true' }}"):entry.includes('id: '+anchor+'\n'));
 assert.ok(match,anchor);return match;
}
function workflowRun(anchor){
 const block=workflowEntry(anchor),match=/        run: \|\n((?:          [^\n]*\n?)+)/u.exec(block);assert.ok(match,anchor);
 return match[1].split('\n').map(line=>line.slice(10)).join('\n');
}
function workflowToolFixture(t,{installed=false}={}){
 const work=fixture(t),bin=join(work,'bin'),cargo=join(work,'cargo'),rust=join(work,'rustup'),temporary=join(work,'temp'),calls=join(work,'calls');
 for(const path of [bin,join(cargo,'bin'),rust,temporary,join(work,'scripts'),join(work,'target/cache/rust'),join(work,'target/cache/native/lib'),join(work,'target/cache/native/include')])mkdirSync(path,{recursive:true});
 for(const name of ['config.mjs','build.mjs'])writeFileSync(join(work,'scripts',name),readFileSync(join(root,'scripts',name)));
 for(const value of Object.values(nativeSources))mkdirSync(join(work,'target/cache/sources',value.archive_root),{recursive:true});
 writeFileSync(calls,'');writeFileSync(join(work,'target/cache/rust/keep'),'compiled');writeFileSync(join(work,'target/cache/native/lib/keep'),'native');writeFileSync(join(work,'target/cache/native/include/keep'),'headers');
 // 子进程只看到本轮代理和绝对系统命令（含原生缓存清理所需rm），不能误用宿主Rust、真实curl或启动文件。 / The subprocess only sees this round of proxy and absolute system commands (including the rm required for native cache cleaning), and cannot misuse the host Rust, real curl or startup file.
 for(const name of ['sed','mkdir','cp','basename','tar','sh','tr','chmod','gzip','rm']){
  const command=['/usr/bin/'+name,'/bin/'+name].find(existsSync);assert.ok(command,name);
  writeFileSync(join(bin,name),'#!/bin/sh\nexec "'+command+'" "$@"\n',{mode:0o700});
 }
 writeFileSync(join(bin,'node'),'#!/bin/sh\nexec "$SDK_NODE" "$@"\n',{mode:0o700});
 const manager="#!/bin/sh\nprintf 'rustup %s\\n' \"$*\" >> \"$SDK_TOOL_CALLS\"\nif [ \"${SDK_RUST_EXIT:-0}\" != 0 ]; then exit \"$SDK_RUST_EXIT\"; fi\nchain=\"$RUSTUP_HOME/toolchains/$PRODUCT_RUST-fixture\"\nmkdir -p \"$chain/lib/rustlib/fixture/lib\"\nif [ ! -f \"$chain/keep\" ]; then printf 'fixture\\n' > \"$chain/keep\"; fi\n",installer=join(work,'installer.sh'),template=join(work,'manager.sh');
 writeFileSync(template,manager,{mode:0o700});writeFileSync(installer,"#!/bin/sh\nprintf 'install-manager\\n' >> \"$SDK_TOOL_CALLS\"\nmkdir -p \"$CARGO_HOME/bin\"\nfor name in rustup cargo rustc rustdoc; do\n  cp \"$SDK_MANAGER_TEMPLATE\" \"$CARGO_HOME/bin/$name\"\n  chmod 700 \"$CARGO_HOME/bin/$name\"\ndone\n",{mode:0o700});writeFileSync(join(bin,'curl'),"#!/bin/sh\nout=''\nurl=''\nwhile [ \"$#\" -gt 0 ]; do\n  case \"$1\" in\n    -o) out=\"$2\"; shift 2 ;;\n    https://*) url=\"$1\"; shift ;;\n    *) shift ;;\n  esac\ndone\nprintf 'curl %s\\n' \"$url\" >> \"$SDK_TOOL_CALLS\"\nif [ \"${SDK_DOWNLOAD_EXIT:-0}\" != 0 ]; then exit \"$SDK_DOWNLOAD_EXIT\"; fi\ncase \"$url\" in\n  https://sh.rustup.rs) cp \"$SDK_INSTALLER\" \"$out\" ;;\n  *) cp \"$SDK_SOURCE_ARCHIVE\" \"$out\" ;;\nesac\n",{mode:0o700});
 if(installed){
  for(const name of ['rustup','cargo','rustc','rustdoc'])writeFileSync(join(cargo,'bin',name),manager,{mode:0o700});
  mkdirSync(join(rust,'toolchains',tools.rust+'-fixture','lib'),{recursive:true});writeFileSync(join(rust,'toolchains',tools.rust+'-fixture','keep'),'installed');
 }
 const env={PATH:bin,SDK_NODE:process.execPath,CARGO_HOME:cargo,RUSTUP_HOME:rust,RUNNER_OS:'Linux',RUNNER_ARCH:'ARM64',GITHUB_WORKSPACE:work,RUNNER_TEMP:temporary,GITHUB_ENV:join(work,'environment'),GITHUB_PATH:join(work,'path'),GITHUB_OUTPUT:join(work,'output'),PRODUCT_RUST:tools.rust,SDK_TOOL_CALLS:calls,SDK_MANAGER_TEMPLATE:template,SDK_INSTALLER:installer};
 const execute=anchor=>spawnSync('/bin/bash',['--noprofile','--norc','-euo','pipefail','-c',workflowRun(anchor)],{cwd:work,env,encoding:'utf8'});
 return {work,cargo,rust,env,calls,execute};
}
test('声明读取不启动工具探测，流程正文变更不改变工具版本和缓存匹配输入',t=>{
 const value=workflowToolFixture(t),read=()=>{
  writeFileSync(value.env.GITHUB_OUTPUT,'');const result=value.execute('tools');assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
  return Object.fromEntries(readFileSync(value.env.GITHUB_OUTPUT,'utf8').trim().split('\n').map(line=>line.split('=')));
 };
 const before=read();for(const [name,version]of Object.entries(tools))assert.equal(before[name],version);
 for(const [name,entry]of Object.entries(nativeSources))assert.equal(before[name.replaceAll('-','_')],entry.version);
 writeFileSync(join(value.work,'scripts/config.mjs'),readFileSync(join(value.work,'scripts/config.mjs'),'utf8')+'\n// 合成流程说明变化，不改变声明。\n');
 assert.deepEqual(read(),before);assert.equal(readFileSync(value.calls,'utf8'),'');
 const restore=workflowEntry('cache'),save=workflowEntry('save'),paths=block=>/          path: \|\n((?:            [^\n]+\n)+)/u.exec(block)[1];
 assert.equal(paths(restore),paths(save));assert.match(paths(restore),/target\/cache\/rust/u);assert.match(paths(restore),/target\/cache\/native/u);
 const key=block=>/          key: ([^\n]+)/u.exec(block)[1];assert.equal(key(restore),key(save));assert.doesNotMatch(key(restore),/config\.mjs/u);
 assert.match(restore,/timeout-minutes: 10/u);assert.doesNotMatch(restore,/continue-on-error/u);
 assert.match(workflowEntry('node'),/check-latest: false/u);
});
test('已安装Rust与目标原件进入原缓存范围，复用时不调用下载器或改动编译缓存',t=>{
 const value=workflowToolFixture(t,{installed:true}),result=value.execute('rust');assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
 const cached=join(value.work,'target/cache/native/tools/rustup/toolchains',tools.rust+'-fixture','keep');
 assert.equal(readFileSync(cached,'utf8'),'installed');assert.equal(readFileSync(join(value.rust,'toolchains',tools.rust+'-fixture','keep'),'utf8'),'installed');
 assert.equal(readFileSync(join(value.work,'target/cache/rust/keep'),'utf8'),'compiled');assert.equal(readFileSync(join(value.work,'target/cache/native/lib/keep'),'utf8'),'native');
 assert.deepEqual(readFileSync(value.calls,'utf8').trim().split('\n'),['rustup toolchain install '+tools.rust+' --profile minimal --no-self-update']);
 for(const path of ['target/cache/native/tools/rustup','target/cache/rust','target/cache/gradle-home'])assert.ok(readFileSync(value.env.GITHUB_ENV,'utf8').includes(path));
});
test('管理器缺少才准备，后续仅恢复已缓存工具，不重新调用下载器',t=>{
 const value=workflowToolFixture(t),first=value.execute('rust');assert.ifError(first.error);assert.equal(first.status,0,first.stderr);
 const initial=readFileSync(value.calls,'utf8');assert.equal(initial.split('curl https://sh.rustup.rs').length-1,1);assert.equal(initial.split('install-manager').length-1,1);
 rmSync(join(value.cargo,'bin'),{recursive:true});const second=value.execute('rust');assert.ifError(second.error);assert.equal(second.status,0,second.stderr);
 const repeated=readFileSync(value.calls,'utf8');assert.equal(repeated.split('curl https://sh.rustup.rs').length-1,1);assert.equal(repeated.split('install-manager').length-1,1);
 const third=value.execute('rust');assert.ifError(third.error);assert.equal(third.status,0,third.stderr);
 assert.equal(readFileSync(value.calls,'utf8').split('curl https://sh.rustup.rs').length-1,1);
 assert.equal(readFileSync(value.calls,'utf8').split('rustup toolchain install ').length-1,3);assert.equal(readFileSync(join(value.work,'target/cache/rust/keep'),'utf8'),'compiled');
});
test('官方Rust命令失败原样返回，不尝试其它安装或清理编译缓存',t=>{
 const value=workflowToolFixture(t,{installed:true});value.env.SDK_RUST_EXIT='23';const result=value.execute('rust');assert.ifError(result.error);assert.equal(result.status,23,result.stderr);
 assert.equal(readFileSync(value.calls,'utf8').trim(),'rustup toolchain install '+tools.rust+' --profile minimal --no-self-update');assert.equal(readFileSync(join(value.work,'target/cache/rust/keep'),'utf8'),'compiled');
});

// 执行工作流自身的CMake片段；仅外部工具与下载边界使用有限合成进程。 / Execute the workflow's own CMake fragment; only external tools and download boundaries use limited synthesis processes.
function cmakeFixture(t,{installed,cached=false}={}){
 const value=workflowToolFixture(t),name='cmake-'+tools.cmake+'-linux-aarch64',source=join(value.work,'archive',name),binary=join(value.work,'target/cache/cmake',name,'bin/cmake');
 const program=version=>'#!/bin/sh\nprintf \'cmake version '+version+'\n\nCMake suite\n\'\nexit "${SDK_CMAKE_EXIT:-0}"\n';
 mkdirSync(join(source,'bin'),{recursive:true});writeFileSync(join(source,'bin/cmake'),program(tools.cmake),{mode:0o700});
 const archive=join(value.work,'cmake.tgz'),pack=spawnSync('tar',['-czf',archive,'-C',join(value.work,'archive'),name],{encoding:'utf8'});assert.ifError(pack.error);assert.equal(pack.status,0,pack.stderr);
 if(cached){mkdirSync(join(binary,'..'),{recursive:true});writeFileSync(binary,program(tools.cmake),{mode:0o700});}
 const system=join(value.work,'system tools');mkdirSync(system);if(installed)writeFileSync(join(system,'cmake'),program(installed),{mode:0o700});
 Object.assign(value.env,{PATH:system+':'+value.env.PATH,PRODUCT_CMAKE:tools.cmake,SDK_SOURCE_ARCHIVE:archive});
 return {...value,binary,system,execute:()=>value.execute('cmake')};
}
test('所有Node入口先恢复官方版本目录，准备成功即保存，工具键不随Run或锁文件改变',()=>{
 const restore=workflowEntry('nodecache'),setup=workflowEntry('node'),save=workflowEntry('nodesave');
 const path=entry=>/          path: ([^\n]+)/u.exec(entry)[1];
 assert.equal(path(restore),'${{ runner.tool_cache }}/node/${{ steps.tools.outputs.node }}');assert.equal(path(save),path(restore));
 assert.match(restore,/key: sdk-node-\$\{\{ runner\.os \}\}-\$\{\{ runner\.arch \}\}-\$\{\{ steps\.tools\.outputs\.node \}\}/u);
 assert.doesNotMatch(restore,/run_id|run_attempt|hashFiles|restore-keys/u);assert.match(setup,/check-latest: false/u);
 assert.match(save,/if: \$\{\{ steps\.nodecache\.outputs\.cache-hit != 'true' \}\}/u);assert.match(save,/key: \$\{\{ steps\.nodecache\.outputs\.cache-primary-key \}\}/u);assert.doesNotMatch(save,/always\(\)/u);
 for(const file of workflowFiles){
  const text=readFileSync(join(root,'.github/workflows',file),'utf8');
  for(const name of ['select','native','complete']){
   const start=text.indexOf('\n  '+name+':\n'),job=text.slice(start+1).split(/\n(?=  [a-z_]+:\n)/u)[0];assert.ok(start>=0,name);
   assert.ok(job.indexOf('id: nodecache')<job.indexOf('uses: actions/setup-node@'));
   assert.ok(job.indexOf('uses: actions/setup-node@')<job.indexOf('steps.nodecache.outputs.cache-hit'));
  }
 }
});
test('CMake已有准确版本优先使用含空格路径，不调用下载器',t=>{
 const value=cmakeFixture(t,{installed:tools.cmake,cached:true}),result=value.execute();assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
 assert.equal(readFileSync(value.env.GITHUB_PATH,'utf8').trim(),value.system);assert.equal(readFileSync(value.calls,'utf8'),'');assert.ok(existsSync(value.binary));
});
test('CMake原缓存可直接复用，已有其它版本不覆盖准确缓存',t=>{
 for(const installed of [undefined,'0.0.1']){
  const value=cmakeFixture(t,{installed,cached:true}),result=value.execute();assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
  assert.equal(readFileSync(value.env.GITHUB_PATH,'utf8').trim(),join(value.binary,'..'));assert.equal(readFileSync(value.calls,'utf8'),'');
 }
});
test('CMake确实缺少时只获取一次官方固定包，再次执行直接复用',t=>{
 const value=cmakeFixture(t),url='https://github.com/Kitware/CMake/releases/download/v'+tools.cmake+'/cmake-'+tools.cmake+'-linux-aarch64.tar.gz';
 for(let attempt=0;attempt<2;attempt++){const result=value.execute();assert.ifError(result.error);assert.equal(result.status,0,result.stderr);assert.ok(existsSync(value.binary));}
 assert.deepEqual(readFileSync(value.calls,'utf8').trim().split('\n'),['curl '+url]);
});
test('CMake下载失败返回原退出码，不换版本或来源，已有工具执行失败也不被下载掩盖',t=>{
 for(const installed of [undefined,tools.cmake]){
  const value=cmakeFixture(t,{installed});Object.assign(value.env,{SDK_DOWNLOAD_EXIT:'23',SDK_CMAKE_EXIT:'29'});
  const result=value.execute();assert.ifError(result.error);assert.equal(result.status,installed?29:23,result.stderr);assert.equal(existsSync(value.env.GITHUB_PATH),false);
  const calls=readFileSync(value.calls,'utf8').trim().split('\n').filter(Boolean);assert.equal(calls.length,installed?0:1);
 }
});

// 运行生产CMake原片段，避免跨宿主错误只在远端完整编译时才暴露。 / Run to produce the original CMake fragment to avoid cross-host errors being exposed only when the remote is completely compiled.
function cmakeScript(t,body,variables={}){
 const path=join(fixture(t),'input.cmake');writeFileSync(path,body);
 return spawnSync('cmake',[...Object.entries(variables).map(([name,value])=>'-D'+name+'='+value),'-P',path],{encoding:'utf8'});
}
test('Linux三个公开头逐项检查，齐全时通过，缺少任意一个时返回明确缺件错误',t=>{
 const source=readFileSync(join(root,'linux/CMakeLists.txt'),'utf8'),body=/if\(NOT EXISTS "\$\{CITIZENSDK_CORE_INCLUDE_DIR\}\/citizensdk\.h"[\s\S]*?\nendif\(\)/u.exec(source)?.[0];assert.ok(body);
 const headers=fixture(t),names=['citizensdk.h','citizensdk_types.h','citizensdk_host.h'];
 for(const name of names)writeFileSync(join(headers,name),readFileSync(join(root,'include',name)));
 const execute=()=>cmakeScript(t,body,{CITIZENSDK_CORE_INCLUDE_DIR:headers}),normal=execute();assert.ifError(normal.error);assert.equal(normal.status,0,normal.stderr);
 for(const name of names){rmSync(join(headers,name));const result=execute();assert.ifError(result.error);assert.notEqual(result.status,0);assert.match(result.stderr,/must contain[\s\S]*citizensdk_host\.h/u);writeFileSync(join(headers,name),readFileSync(join(root,'include',name)));}
});
test('Linux测试支持库使用同一生产源清单，不链接SQLite测试程序',t=>{
 const parent=readFileSync(join(root,'linux/CMakeLists.txt'),'utf8'),tests=readFileSync(join(root,'linux/consumer/CMakeLists.txt'),'utf8');
 const production=/add_library\(citizensdk_host SHARED\n[\s\S]*?\n\)/u.exec(parent)?.[0],support=/set\(CITIZENSDK_LINUX_HOST_TEST_SOURCES\n[\s\S]*?\n\)/u.exec(tests)?.[0];assert.ok(production);assert.ok(support);
 const evaluate=(block,at,name)=>{
  const output=join(fixture(t),'sources'),body='set(CMAKE_CURRENT_LIST_DIR "'+at+'")\n'+block+'\nset(paths)\nforeach(source IN LISTS '+name+')\n get_filename_component(source "${source}" ABSOLUTE BASE_DIR "${CMAKE_CURRENT_LIST_DIR}")\n list(APPEND paths "${source}")\nendforeach()\nfile(WRITE "${OUTPUT}" "${paths}")\n';
  const result=cmakeScript(t,body,{OUTPUT:output});assert.ifError(result.error);assert.equal(result.status,0,result.stderr);return readFileSync(output,'utf8').split(';').sort();
 };
 const expected=evaluate(production.replace('add_library(citizensdk_host SHARED','set(production'),join(root,'linux'),'production');
 const verify=block=>{const actual=evaluate(block,join(root,'linux/consumer'),'CITIZENSDK_LINUX_HOST_TEST_SOURCES');assert.deepEqual(actual,expected);for(const path of actual)assert.ok(existsSync(path),path);};
 verify(support);
 assert.throws(()=>verify(support.replace('../database/sqlite.cc','../database/../database/tests.cc')),assert.AssertionError);
});
test('Windows测试源使用生产清单，绝对共享源与相对宿主源均指向实际文件',t=>{
 const parent=readFileSync(join(root,'windows/CMakeLists.txt'),'utf8'),tests=readFileSync(join(root,'windows/consumer/CMakeLists.txt'),'utf8');
 const sources=/set\(CITIZENSDK_HOST_SOURCES\n[\s\S]*?\n\)/u.exec(parent)?.[0],resolve=/foreach\(_source IN LISTS CITIZENSDK_HOST_SOURCES\)[\s\S]*?\nendforeach\(\)/u.exec(tests)?.[0];assert.ok(sources);assert.ok(resolve);
 const output=join(fixture(t),'sources'),body='set(CMAKE_CURRENT_LIST_DIR "'+join(root,'windows')+'")\n'+sources+'\nset(CMAKE_CURRENT_LIST_DIR "'+join(root,'windows/consumer')+'")\n'+resolve+'\nfile(WRITE "${OUTPUT}" "${_host_sources}")\n';
 const result=cmakeScript(t,body,{OUTPUT:output});assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
 const paths=readFileSync(output,'utf8').split(';');for(const path of paths)assert.ok(existsSync(path),path);
 for(const name of ['host.cc','resource.cc'])assert.equal(paths.filter(path=>path===join(root,'core/cpp',name)).length,1,name);
});
// 直接执行记录保留作业正文；只有GitHub外部读写边界被替代，jq沿用已有真实工具。 / The direct execution record retains the job body; only the external read and write boundary of GitHub is replaced, and jq uses the existing real tools.
function recordsFixture(t,success=true){
 const value=workflowToolFixture(t),data=join(value.work,'runs.json'),calls=join(value.work,'record-calls'),jq=['/opt/homebrew/bin/jq','/usr/bin/jq'].find(existsSync);assert.ok(jq,'需要已安装的jq');
 const run=(id,conclusion,status='completed')=>({id,run_number:id,status,conclusion});
 writeFileSync(data,JSON.stringify([{workflow_runs:[run(6,null,'in_progress'),run(7,null,'in_progress'),run(5,'failure')]},{workflow_runs:[run(4,'success'),run(2,'failure'),run(1,'success')]}]));
 writeFileSync(join(value.env.PATH,'jq'),'#!/bin/sh\nexec "'+jq+'" "$@"\n',{mode:0o700});
 writeFileSync(join(value.env.PATH,'grep'),'#!/bin/sh\nexec /usr/bin/grep "$@"\n',{mode:0o700});
 writeFileSync(join(value.env.PATH,'gh'),`#!/bin/sh
if [ "$1 $2 $3" = 'api --paginate --slurp' ]; then
  if [ "\${SDK_READ_EXIT:-0}" != 0 ]; then exit "$SDK_READ_EXIT"; fi
  case "$4" in
    */releases?*) printf '%s\\n' "\${SDK_RELEASE_DATA:-[[]]}"; exit 0 ;;
  esac
  exec /bin/cat "$SDK_RECORD_DATA"
fi
if [ "$1 $2 $3" = 'api --method DELETE' ]; then
  printf '%s\\n' "$4" >> "$SDK_RECORD_CALLS"
  exit "\${SDK_DELETE_EXIT:-0}"
fi
if [ "$1 $2 $3" = 'api --method GET' ]; then
  printf 'HTTP/2 404\\n'
  exit 1
fi
case "$2" in
  */git/ref/tags/*) printf '{"object":{"type":"commit","sha":"%s"}}\\n' "$SDK_RELEASE_SHA"; exit 0 ;;
esac
exit 19
`,{mode:0o700});
 const results=Object.fromEntries(['select','android','apple','linux','windows','complete'].map(name=>[name,success?'success':name==='linux'?'failure':'success']));
 Object.assign(value.env,{GITHUB_REPOSITORY:'owner/sdk',SDK_KEY:'sdk',SDK_PLATFORM:'SDK',SDK_WORKFLOW:'sdk.yml',GITHUB_RUN_ID:'6',SDK_RESULTS:JSON.stringify(results),SDK_RECORD_DATA:data,SDK_RECORD_CALLS:calls});
 return {...value,calls,execute:()=>value.execute('name: 保留最新成功失败记录')};
}
test('记录收尾只保留最新成功和失败记录，不删除进行中Run',t=>{
 const text=readFileSync(join(root,'.github/workflows/android.yml'),'utf8'),records=text.slice(text.indexOf('\n  records:\n'));
 assert.match(records,/always\(\)/u);assert.doesNotMatch(records,/inputs\.publish|gh release|gh cache/u);
 for(const success of [true,false]){
  const value=recordsFixture(t,success),result=value.execute();assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
  const deleted=readFileSync(value.calls,'utf8').trim().split('\n').map(path=>Number(path.split('/').at(-1))).sort((a,b)=>a-b);
  assert.deepEqual(deleted,success?[1,2,4]:[1,2,5]);
 }
});
test('旧Release的生产Run仍独立清理，正式Release和Tag各保留最新一条',t=>{
 const value=recordsFixture(t),sha='a'.repeat(40);
 const release=(id,version,day)=>({id,tag_name:'公民SDK·SDK·v'+version,target_commitish:sha,draft:false,prerelease:false,
  published_at:'2026-11-'+day,body:JSON.stringify({product_id:'citizensdk',platform:'sdk',producer_run_id:id,git_commit_sha:sha,software_version:version})});
 value.env.SDK_RELEASE_SHA=sha;
 value.env.SDK_RELEASE_DATA=JSON.stringify([[release(101,'1.2.3','02'),release(106,'1.2.4','03'),{tag_name:'其它产品·v1.2.3'}]]);
 const result=value.execute();assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
 const deleted=readFileSync(value.calls,'utf8').trim().split('\n');
 assert.deepEqual(deleted.filter(path=>path.includes('/actions/runs/')).map(path=>Number(path.split('/').at(-1))).sort((a,b)=>a-b),[1,2,4]);
 assert.deepEqual(deleted.filter(path=>!path.includes('/actions/runs/')),[
  'repos/owner/sdk/git/refs/tags/'+encodeURIComponent('公民SDK·SDK·v1.2.3'),'repos/owner/sdk/releases/101']);
});
test('记录枚举或删除失败保留真实退出码，不能报告清理成功',t=>{
 for(const [name,expected] of [['SDK_READ_EXIT',23],['SDK_DELETE_EXIT',29]]){
  const value=recordsFixture(t);value.env[name]=String(expected);const result=value.execute();assert.ifError(result.error);assert.equal(result.status,expected,result.stderr);
  if(name==='SDK_READ_EXIT')assert.equal(existsSync(value.calls),false);
 }
});

test('两平台共享C++消费者只收到存储和资产目录，Windows C消费者保留DLL目录校验',t=>{
 const source=readFileSync(join(root,'core/tests/cpp/consumer.cc'),'utf8');assert.match(source,/assert\(argc == 3\)/u);
 for(const platform of ['linux','windows']){
  const text=readFileSync(join(root,platform,'consumer/consumer.cmake'),'utf8'),block=/add_test\(NAME citizensdk_cpp_consumer COMMAND citizensdk_cpp_consumer\n[^\n]+\)/u.exec(text)?.[0];assert.ok(block);
  const program='function(add_test)\n  list(LENGTH ARGN count)\n  if(NOT count EQUAL 6)\n    message(FATAL_ERROR "C++ consumer argument count differs")\n  endif()\nendfunction()\n'+block+'\n';
  const result=cmakeScript(t,program,{CITIZENSDK_TEST_WORK_DIR:'/own/state',CITIZENSDK_ASSET_DIR:'/own/assets',_runtime_dir:'/own/runtime'});assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
 }
 const windows=readFileSync(join(root,'windows/consumer/consumer.cmake'),'utf8');assert.match(windows,/COMMAND citizensdk_c_consumer\n  "\$\{CITIZENSDK_TEST_WORK_DIR\}" "\$\{CITIZENSDK_ASSET_DIR\}" "\$\{_runtime_dir\}"/u);
});

test('Android仅恢复没有安装的缓存组件，官方SDK命令及保存沿用同一组组件',t=>{
 const value=workflowToolFixture(t),sdk=join(value.work,'android'),cache=join(value.work,'target/cache/native/tools/android'),manager=join(sdk,'cmdline-tools/latest/bin');
 mkdirSync(manager,{recursive:true});writeFileSync(join(manager,'sdkmanager'),"#!/bin/sh\nprintf 'sdkmanager %s\\n' \"$*\" >> \"$SDK_TOOL_CALLS\"\nfor package in \"$@\"; do\n  component=\"$(printf '%s' \"$package\" | tr ';' '/')\"\n  mkdir -p \"$ANDROID_HOME/$component\"\n  if [ ! -f \"$ANDROID_HOME/$component/keep\" ]; then printf 'prepared' > \"$ANDROID_HOME/$component/keep\"; fi\ndone\n",{mode:0o700});
 for(const component of ['ndk/'+tools.ndk,'cmake/'+tools.cmake]){mkdirSync(join(cache,component),{recursive:true});writeFileSync(join(cache,component,'keep'),'cached');}
 for(const component of ['cmake/'+tools.cmake,'platforms/android-36']){mkdirSync(join(sdk,component),{recursive:true});writeFileSync(join(sdk,component,'keep'),'installed');}
 mkdirSync(join(value.work,'target/cache/gradle/gradle-'+tools.gradle),{recursive:true});
 Object.assign(value.env,{ANDROID_HOME:sdk,PRODUCT_NDK:tools.ndk,PRODUCT_CMAKE:tools.cmake,PRODUCT_GRADLE:tools.gradle});
 const result=value.execute('name: 准备官方Android和Gradle');assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
 assert.equal(readFileSync(join(sdk,'ndk',tools.ndk,'keep'),'utf8'),'cached');assert.equal(readFileSync(join(sdk,'cmake',tools.cmake,'keep'),'utf8'),'installed');
 const saved=value.execute('name: 保存已安装Android组件');assert.ifError(saved.error);assert.equal(saved.status,0,saved.stderr);
 assert.equal(readFileSync(join(cache,'cmake',tools.cmake,'keep'),'utf8'),'cached');assert.equal(readFileSync(value.calls,'utf8').trim(),'sdkmanager ndk;'+tools.ndk+' platforms;android-36');
});
test('原生源码缺少时只刷新原生依赖，工具与Cargo缓存继续保留',t=>{
 const value=workflowToolFixture(t,{installed:true}),entry=nativeSources.openssl,input=join(value.work,'archive',entry.archive_root),archive=join(value.work,'source.tgz');
 mkdirSync(input,{recursive:true});writeFileSync(join(input,'fixture'),'source');const pack=spawnSync('tar',['-czf',archive,'-C',join(value.work,'archive'),entry.archive_root],{encoding:'utf8'});assert.ifError(pack.error);assert.equal(pack.status,0,pack.stderr);
 rmSync(join(value.work,'target/cache/sources',entry.archive_root),{recursive:true});mkdirSync(join(value.work,'target/cache/sources/openssl-0.0.1'));
 value.env.SDK_SOURCE_ARCHIVE=archive;const result=value.execute('rust');assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
 assert.equal(existsSync(join(value.work,'target/cache/native/lib')),false);assert.equal(existsSync(join(value.work,'target/cache/native/include')),false);assert.equal(existsSync(join(value.work,'target/cache/sources/openssl-0.0.1')),false);
 assert.equal(readFileSync(join(value.work,'target/cache/rust/keep'),'utf8'),'compiled');assert.ok(existsSync(join(value.work,'target/cache/native/tools/bin/rustup')));
 assert.equal(readFileSync(join(value.work,'target/cache/sources',entry.archive_root,'fixture'),'utf8'),'source');
 assert.equal(readFileSync(value.calls,'utf8').split('curl '+entry.url).length-1,1);
});

test('平台装配只接收本轮协议、锁与原生件，缺件、串平台和篡改必须失败',t=>{
 for(const platform of Object.keys(productConfig.platforms)){
  const {project:layout}=completeLayout(t,platform),work=fixture(t),protocol=join(work,'protocol');mkdirSync(protocol);
  for(const name of ['pubspec.yaml','pubspec.lock','protocol'])cpSync(join(layout,name),join(protocol,name),{recursive:true});
  const native=['android','apple'].includes(platform)?layout:join(layout,productConfig.platforms[platform].host);
  const options={source:root,native,output:join(work,'output'),version:'2.0.5',platform,protocol,chains:join(layout,'chains'),fixture:join(layout,'testing/macos/ffi.dylib')};
  assert.equal(assemblePackage(options),options.output);assert.equal(platformConsumer(options.output,root,'2.0.5',undefined,platform),options.output);
  assert.throws(()=>assemblePackage(options),/装配输入/);
  const path=join(protocol,'protocol/lib/review.dart'),bytes=readFileSync(path);rmSync(path);
  assert.throws(()=>assemblePackage({...options,output:join(work,'missing')}));writeFileSync(path,bytes);
  const pub=join(protocol,'pubspec.yaml'),before=readFileSync(pub,'utf8');writeFileSync(pub,before.replace('    path: protocol','    path: invalid'));
  assert.throws(()=>assemblePackage({...options,output:join(work,'changed')}),/SDK包声明/);writeFileSync(pub,before);
  for(const other of Object.keys(productConfig.platforms).filter(key=>key!==platform))assert.throws(()=>platformComplete(options.output,other));
 }
});

// Android版本脚本会给名称附加版本；真实Dart查找仍须得到全部公开包装函数。 / The Android version script will add a version to the name; the real Dart search still needs to get all the public packaging functions.
test('图像与Dart辅助导出准确且拒绝隐藏、缺件和额外入口',()=>{
 const workflow=workflowText();
 const block=/<<'SDK_AUX_SYMBOLS'\n([\s\S]*?)\n          SDK_AUX_SYMBOLS/u.exec(workflow);
 assert.ok(block);
 const start=block[1].indexOf('function auxSymbols('),end=block[1].indexOf('\n          auxSymbols(',start);
 assert.ok(start>=0&&end>start);
 const auxSymbols=Function('return ('+block[1].slice(start,end).trim()+')')();
 const header=readFileSync(join(root,'include/citizensdk_qr.h'),'utf8')+readFileSync(join(root,'include/citizensdk_dart.h'),'utf8');
 const names=['citizensdk_qr_image_decode_luminance','citizensdk_qr_image_decode_luminance_all','citizensdk_qr_image_encode_text','citizensdk_qr_image_zxing_version','citizensdk_dart_api_major','citizensdk_dart_emit'];
 const table=names.map(name=>'00000000 T '+name+'@@CITIZENSDK_JNI_1.0').join('\n');
 auxSymbols(table,header);auxSymbols(names.map(name=>'00000000 T _'+name).join('\n'),header);
 assert.throws(()=>auxSymbols('00000000 T JNI_OnLoad',header));
 assert.throws(()=>auxSymbols(table.split('\n').slice(0,-1).join('\n'),header));
 assert.throws(()=>auxSymbols(table+'\n00000000 T citizensdk_dart_unreviewed',header));
});

// 配置入口是实际生成命令的一部分，不能另读同名开发配置。 / The configuration entrance is part of the actual generation command, and the development configuration of the same name cannot be read separately.
test('图像实现、公开头及测试归位且不向消费方暴露私有头',()=>{
 assert.equal(existsSync(join(root,'image')),false);
 const headers=readdirSync(join(root,'include')).filter(name=>name.endsWith('.h')).sort();
 assert.deepEqual(headers,['citizensdk.h','citizensdk_dart.h','citizensdk_host.h','citizensdk_qr.h','citizensdk_types.h']);
 for(const path of ['core/cpp/qr.cc','core/cpp/dart.cc','core/cpp/CMakeLists.txt','core/tests/cpp/encode.cc','core/tests/cpp/decode.cc'])assert.ok(existsSync(join(root,path)),path);
 const cmake=readFileSync(join(root,'core/cpp/CMakeLists.txt'),'utf8');
 assert.match(cmake,/target_include_directories\(citizensdk_qr PUBLIC "\$\{CMAKE_CURRENT_LIST_DIR\}\/\.\.\/\.\.\/include"\)/u);
 assert.doesNotMatch(cmake,/target_include_directories\(citizensdk_qr PUBLIC "\$\{CMAKE_CURRENT_LIST_DIR\}"\)/u);
 for(const platform of ['linux','windows']){
  const boundary=readFileSync(join(root,platform,'security/boundary.cc'),'utf8');
  for(const header of headers)assert.ok(boundary.includes('"'+header+'"'),header);
 }
});
test('头保护、内部声明和Cargo入口使用同一短词根',()=>{
 const scan=directory=>readdirSync(directory,{withFileTypes:true}).flatMap(entry=>entry.isDirectory()?scan(join(directory,entry.name)):[join(directory,entry.name)]);
 const guards=new Set();
 for(const folder of ['include','core/cpp','android','linux','windows'])for(const file of scan(join(root,folder)).filter(path=>/\.(?:h|hpp)$/u.test(path))){
  const path=relative(root,file).replaceAll('\\','/'),name=basename(file),stem=name.replace(/\.(h|hpp)$/u,''),suffix=name.endsWith('.hpp')?'HPP':'H';
  let expected=stem.toUpperCase()+'_'+suffix;
  if(path.startsWith('linux/')||path.startsWith('windows/'))expected=path.split('/')[0].toUpperCase()+'_'+(stem==='citizen_sdk_plugin'?'PLUGIN':stem.toUpperCase())+'_'+suffix;
  if(path==='android/src/host.hpp')expected='ANDROID_HOST_HPP';
  const source=readFileSync(file,'utf8'),found=[...source.matchAll(/^#ifndef\s+(\w+)\s*\n#define\s+\1\b/gmu)].map(value=>value[1]).filter(value=>/_H(?:PP)?$/u.test(value));
  assert.deepEqual(found,[expected],path);assert.equal(guards.has(expected),false,expected);guards.add(expected);
  assert.doesNotMatch(source,/^#pragma once$/mu);
 }
 for(const folder of ['android','darwin'])for(const file of scan(join(root,folder)).filter(path=>/\.(?:kt|swift)$/u.test(path))){
  const source=readFileSync(file,'utf8');
  assert.doesNotMatch(source,/^\s*(?:internal|private|fileprivate)\s+(?:(?:final|data|fun|enum)\s+)*(?:class|object|struct|enum|interface|actor)\s+Citizen(?:SDK|Sdk)/mu,file);
  assert.doesNotMatch(source,/^\s*(?:internal|private|fileprivate)\s+(?:fun|func)\s+citizen(?:SDK|Sdk|Codec)/mu,file);
  if(relative(root,file).replaceAll('\\','/').includes('/tests/'))assert.doesNotMatch(source,/\bclass\s+Citizen(?:SDK|Sdk)/u,file);
 }
 const cargo=readFileSync(join(root,'Cargo.toml'),'utf8');
 for(const block of cargo.split('[[test]]').slice(1)){
  const name=/name = "([^"]+)"/u.exec(block)?.[1],path=/path = "([^"]+)"/u.exec(block)?.[1];assert.ok(name);assert.ok(path);
  const parts=path.split('/'),stem=parts.at(-1).replace(/\.rs$/u,''),group=parts.length===3?'':parts.at(-2);
  assert.equal(name,group&&group!==stem?group+'_'+stem:stem,path);
 }
});
test('绑定生成只读取Pub内的ffigen节点',()=>{
 const pub=readFileSync(join(root,'pubspec.yaml'),'utf8'),build=workflowText();
 assert.match(pub,/^ffigen:\n  name: Bindings$/mu);
 for(const header of ['include/citizensdk.h','include/citizensdk_qr.h','include/citizensdk_dart.h'])assert.ok(pub.includes('      - '+header));
 assert.match(build,/"\$FLUTTER_ROOT\/bin\/dart" run ffigen\n/u);assert.doesNotMatch(build,/run ffigen [^\n]*--config/u);
});
test('完整SDK消费拒绝错误来源、覆盖输出及已取消任务，拒绝前不生成视图',async t=>{
 const value=packageFiles(t),output=join(fixture(t),'sdk');
 await assert.rejects(consume({directory:value.directory,sourceSha:'b'.repeat(40),output}),/来源不一致/u);assert.equal(existsSync(output),false);
 const existing=fixture(t);await assert.rejects(consume({directory:value.directory,sourceSha:SHA,output:existing}),/输入或输出无效/u);assert.ok(existsSync(existing));
 const canceled=new AbortController();canceled.abort();await assert.rejects(consume({directory:value.directory,sourceSha:SHA,output,signal:canceled.signal}));assert.equal(existsSync(output),false);
 await assert.rejects(consume({sourceSha:SHA,output}),/输入或输出无效/u);assert.equal(existsSync(output),false);
});

// 调度参数和工具报告是测试入口的失败边界，不能用默认平台或退出0掩盖。 / Scheduling parameters and tool reports are the failure boundaries of the test entrance, which cannot be covered by the default platform or exit 0.
test('测试选择要求准确设备，拒绝错平台、未知和重复参数',()=>{
 assert.deepEqual(testOptions([]),{test:true,target:undefined});
 assert.deepEqual(testOptions(['Android','--device','fixture:5555','--performance']),{test:true,target:'Android',testDevice:'fixture:5555',performance:true});
 assert.equal(testOptions(['iOS','--simulator','ABCD-1234']).simulator,'ABCD-1234');
 for(const args of [['Apple'],['Android'],['iOS'],['macOS','--device','id'],['Android','--simulator','id'],['--device','id'],['--performance','--performance'],['iOS','--simulator','--performance'],['Windows','extra'],['Android','--device','a','--device','b']])assert.throws(()=>testOptions(args));
});
test('原生报告区分通过、失败、跳过；缺失、截断、零执行和数量不符均失败',()=>{
 const xml='<testsuite tests="2"><testcase name="a"/><testcase name="b"><skipped/></testcase></testsuite>';
 assert.deepEqual(testReport([xml]),{passed:1,failed:0,skipped:1});
 for(const report of [[],[''],['<testsuite tests="0"></testsuite>'],[xml.replace('tests="2"','tests="3"')],[xml.replace('<skipped/>','<failure message="failed"/>')],[xml.replace('<testcase name="a"/>','<testcase name="a"><skipped/></testcase>')],[xml.slice(0,-12)]])assert.throws(()=>testReport(report));
});

// 真子进程边界验证取消；子孙与主工具同组，取消后不得继续写本轮现场。 / The real sub-process boundary verification is canceled; the descendants are in the same group as the main tool, and the current workspace cannot continue to be written after cancellation.
test('工具失败非零；取消终止完整子进程组并等待退出后才回收现场',async t=>{
 const work=fixture(t),marker=join(work,'late');
 await assert.rejects(run(process.execPath,['-e','process.exit(7)']));
 const controller=new AbortController();
 const childCode="setTimeout(()=>require('node:fs').writeFileSync(process.argv[1],'late'),1500);setInterval(()=>{},1000)";
 const parentCode="require('node:child_process').spawn(process.execPath,['-e',process.argv[1],process.argv[2]],{stdio:'inherit'});setInterval(()=>{},1000)";
 const timer=setTimeout(()=>controller.abort(),200);
 try { await assert.rejects(run(process.execPath,['-e',parentCode,childCode,marker],{signal:controller.signal})); }
 finally { clearTimeout(timer); }
 assert.equal(existsSync(marker),false);
});

test('嵌套JUnit不重复累加外层与内层数量，未运行状态不能记通过',()=>{
 const xml='<testsuites><testsuite tests="1"><testcase name="a"/></testsuite><testsuite tests="1"><testcase name="b" status="notrun"/></testsuite></testsuites>';
 assert.deepEqual(testReport([xml]),{passed:1,failed:0,skipped:1});
});
test('错宿主平台在构建前失败，不创建任务现场或触发工具准备',t=>{
 const workflow=workflowText(),work=fixture(t);
 for(const [target,valid,invalid] of [
  ['Apple',['macOS','ARM64'],[['Linux','ARM64'],['macOS','X64']]],
  ['LinuxARM',['Linux','ARM64'],[['Linux','X64'],['Windows','ARM64']]],
  ['Windows',['Windows','X64'],[['Linux','X64'],['Windows','ARM64']]],
 ]){
  const entry='INTERNAL_TARGET: '+target+'\n        run: |';
  const start=workflow.indexOf(entry)+entry.length+1,end=workflow.indexOf('          mkdir -p',start);
  assert.ok(start>entry.length&&end>start);
  const guard=workflow.slice(start,end)+'echo approved';
  const execute=([os,arch])=>spawnSync('bash',['-c',guard],{cwd:work,encoding:'utf8',
   env:{...process.env,INTERNAL_TARGET:target,RUNNER_OS:os,RUNNER_ARCH:arch,GITHUB_WORKSPACE:work}});
  assert.equal(execute(valid).stdout.trim(),'approved');
  for(const host of invalid){
   const result=execute(host);assert.ifError(result.error);
   assert.notEqual(result.status,0);assert.match(result.stderr,/当前宿主/u);assert.equal(result.stdout,'');
  }
  assert.equal(existsSync(join(work,'target')),false);
 }
});

test('ADB原始报告按用例终态计数，失败、崩溃、截断、缺件与零运行不能成功',()=>{
 const report=codes=>codes.map(code=>'INSTRUMENTATION_STATUS: numtests='+codes.length+'\nINSTRUMENTATION_STATUS_CODE: '+code).join('\n')+'\nINSTRUMENTATION_CODE: -1\n';
 assert.deepEqual(instrumentationReport(report([0,0,-3,-4])),{passed:2,failed:0,skipped:2});
 for(const output of ['',report([]),report([-3]),report([0,-2]),report([0,-1]),report([0,2]),report([0]).replace('numtests=1','numtests=2'),report([0]).replace('INSTRUMENTATION_CODE: -1','INSTRUMENTATION_CODE: 0'),report([0])+'INSTRUMENTATION_RESULT: shortMsg=Process crashed'])assert.throws(()=>instrumentationReport(output));
});

const xctestBlock=/<<'SDK_XCTEST_REPORT'\n([\s\S]*?)\n          SDK_XCTEST_REPORT/u.exec(workflowText());
assert.ok(xctestBlock);
const xctestStart=xctestBlock[1].indexOf('function xctestReport(');
const xctestEnd=xctestBlock[1].indexOf('          console.log(',xctestStart);
assert.ok(xctestStart>=0&&xctestEnd>xctestStart);
const xctestReport=Function('return ('+xctestBlock[1].slice(xctestStart,xctestEnd).trim()+')')();

test('XCTest逐项结果区分跳过，缺总数、重复、失败和零运行均失败',()=>{
 const report="Test Case 'fixture.a' passed (0.001 seconds).\nTest Case 'fixture.b' skipped (0.001 seconds).\nTest Suite 'All tests' passed at fixture\nExecuted 2 tests, with 1 test skipped and 0 failures\n";
 assert.deepEqual(xctestReport(report),{passed:1,failed:0,skipped:1});
 for(const output of ['',report.replace('Executed 2','Executed 3'),report.replace('fixture.b','fixture.a'),report.replace("'fixture.a' passed","'fixture.a' failed"),report.replace("'fixture.a' passed","'fixture.a' skipped"),report.slice(0,report.indexOf('Test Suite'))])assert.throws(()=>xctestReport(output));
});

// 原生构建被工作流作为单个JSON读取，平台报告不能进入stdout。 / The native construction is read by the workflow as a single JSON, and the platform report cannot enter stdout.
test('构建过程保留单个JSON标准输出，真实子工具日志归stderr',async()=>{
 assert.doesNotMatch(run.toString(),/console\.log\s*\(/u);
 const code=`import {run} from ${JSON.stringify(new URL('../../scripts/automation.mjs',import.meta.url).href)};await run(process.execPath,['-e','console.log("tool-log")']);console.log(JSON.stringify({work:'sdk-work',output:'sdk-output'}));`;
 const child=spawnSync(process.execPath,['--input-type=module','-e',code],{cwd:root,encoding:'utf8'});
 assert.equal(child.status,0,child.stderr);assert.deepEqual(JSON.parse(child.stdout),{work:'sdk-work',output:'sdk-output'});assert.match(child.stderr,/tool-log/u);
});
test('JUnit逐层验证结构及套件汇总，拒绝声明失败和错误标签',()=>{
 for(const xml of [
  '<testsuite tests="1" failures="1"><testcase name="a"/></testsuite>',
  '<testsuite tests="1"><failure message="suite failed"/><testcase name="a"/></testsuite>',
  '<testsuite tests="1" errors="1"><testcase name="a"/></testsuite>',
  '<testsuite tests="1"><testcase name="a"/></testsuites>',
  '<testsuites><testsuite tests="2"><testcase name="a"/></testsuite></testsuites>',
  '<testsuite tests="1" skipped="1"><testcase name="a"/></testsuite>',
  '<testsuite tests="1" tests="1"><testcase name="a"/></testsuite>',
  '<!DOCTYPE testsuite><testsuite tests="1"><testcase name="a"/></testsuite>',
  '<testsuite tests="1"><testcase name="a"/></testsuite><testsuite/>',
  '<testsuite tests="1"><testcase name="a"/></testsuite>trailing',
 ])assert.throws(()=>testReport([xml]),xml);
 const xml='<?xml version="1.0"?><testsuites tests="2" failures="0" errors="0"><testsuite tests="2" skipped="1"><testcase name="a"/><testcase name="b"><skipped/></testcase><system-out><![CDATA[<failure>ordinary output</failure>]]></system-out></testsuite></testsuites>';
 assert.deepEqual(testReport([xml]),{passed:1,failed:0,skipped:1});
 assert.throws(()=>testReport([xml,'<testsuite tests="0"/>']));
});
test('XCTest失败的套件总结不能被逐项通过覆盖，缺失败计数也拒绝',()=>{
 const passed="Test Case 'fixture.a' passed (0.001 seconds).\nTest Suite 'All tests' passed at fixture\nExecuted 1 tests, with 0 failures (0 unexpected)\n";
 assert.deepEqual(xctestReport(passed),{passed:1,failed:0,skipped:0});
 for(const report of [passed.replace("'All tests' passed","'All tests' failed"),passed.replace('0 failures','1 failure'),passed.replace(', with 0 failures (0 unexpected)',''),passed.replace('with 0 failures','with 1 test skipped and 0 failures')])assert.throws(()=>xctestReport(report));
});

test('Windows性能测试沿用声明SQLite归档目录，保留MSVC原LIB且不猜全局安装',()=>{
 const env={LIB:'C:\\MSVC\\lib;C:\\SDK\\lib',OTHER:'preserved'},archive='C:\\Build Cache\\sqlite3.lib';
 assert.deepEqual(sqliteLinkEnv(env,archive,'win32'),{...env,LIB:'C:\\Build Cache;'+env.LIB});
 assert.equal(sqliteLinkEnv(env,undefined,'darwin'),env);
 for(const value of [undefined,'relative/sqlite3.lib','C:\\native\\other.lib'])assert.throws(()=>sqliteLinkEnv(env,value,'win32'));
 assert.equal(env.LIB,'C:\\MSVC\\lib;C:\\SDK\\lib');
});

// 调度回归只替换工具执行；编译器在正式入口中真正检查同两份独立金标。 / Scheduling regression testing only replaces tool execution; the compiler really checks the same two independent golden fixtures in the official entrance.
test('每个实际入口执行C11/C++17独立头合同，工具失败原样终止',async()=>{
 for(const platform of ['darwin','linux','win32']){
  const calls=[];
  await headerChecks(root,{platform,runImpl:async(command,args)=>calls.push({command,args})});
  assert.equal(calls.length,2);
  assert.ok(calls[0].args.includes(join(root,'core/tests/abi/c.c')));
  assert.ok(calls[1].args.includes(join(root,'core/tests/abi/cpp.cc')));
  assert.ok(calls.every(call=>call.args.includes(platform==='win32'?'/Zs':'-fsyntax-only')));
 }
 const failure=new Error('compiler rejected ABI');
 await assert.rejects(headerChecks(root,{runImpl:async()=>{throw failure}}),value=>value===failure);
});

test('同一SDK基准版本在工具强制声明中一致，派发只改本轮副本',t=>{
 assert.match(createDesktopFlutter.toString(),/setVersion\(sdk,env\.SDK_VERSION\)/u);
 const version=/^version: (\S+)$/mu.exec(readFileSync(join(root,'pubspec.yaml'),'utf8'))[1];
 const declared=project=>[
  /^version = "([^"\n]+)"$/mu.exec(readFileSync(join(project,'Cargo.toml'),'utf8'))[1],
  /^version = '([^'\n]+)'$/mu.exec(readFileSync(join(project,'android/build.gradle'),'utf8'))[1],
  /spec\.version\s*= '([^']+)'/u.exec(readFileSync(join(project,'darwin/citizen_sdk.podspec'),'utf8'))[1],
  ...['linux','windows'].map(platform=>/project\(CitizenSDKHost VERSION ([0-9.]+)/u.exec(readFileSync(join(project,platform,'CMakeLists.txt'),'utf8'))[1]),
 ];
 assert.ok(declared(root).every(value=>value===version));
 const project=createFlutterSourceView(root,join(fixture(t),'versioned'));
 setVersion(project,'3.4.5');
 assert.match(readFileSync(join(project,'pubspec.yaml'),'utf8'),/^version: 3\.4\.5$/mu);
 assert.ok(declared(root).every(value=>value===version));
 for(const name of ['android/build.gradle','darwin/citizen_sdk.podspec','linux/CMakeLists.txt','windows/CMakeLists.txt'])assert.ok(readFileSync(join(project,name),'utf8').includes('3.4.5'));
});

test('工具缓存复用只读可执行原件，缺失才复制并保留失败',t=>{
 const work=fixture(t),workflow=workflowText();
 const block=/          for name in rustup cargo rustc rustdoc; do\n([\s\S]*?)          done/u.exec(workflow);
 assert.ok(block,'必须消费实际工作流工具缓存循环');
 const loop='for name in rustup cargo rustc rustdoc; do\n'+block[1]+'done';
 for(const suffix of ['', '.exe']){
  const source=join(work,'source'+suffix),cache=join(work,'cache'+suffix);
  mkdirSync(source);mkdirSync(join(cache,'bin'),{recursive:true});
  for(const name of ['rustup','cargo','rustc','rustdoc']){
   writeFileSync(join(source,name+suffix),'official fixture '+name,{mode:0o555});
  }
  const cached=join(cache,'bin','rustup'+suffix);
  writeFileSync(cached,'cached fixture',{mode:0o555});
  const before=statSync(cached);
  const script='set -euo pipefail\ncommand() { printf "%s/%s%s\\n" "$SOURCE" "$2" "$SUFFIX"; }\n'+loop;
  const result=spawnSync('bash',['-c',script],{encoding:'utf8',env:{...process.env,SOURCE:source,SUFFIX:suffix,tool_cache:cache}});
  assert.equal(result.status,0,result.stderr);
  assert.equal(readFileSync(cached,'utf8'),'cached fixture');
  assert.equal(statSync(cached).mtimeMs,before.mtimeMs);
  assert.equal(statSync(cached).mode & 0o777,before.mode & 0o777);
  for(const name of ['cargo','rustc','rustdoc']){
   assert.equal(readFileSync(join(cache,'bin',name+suffix),'utf8'),'official fixture '+name);
   assert.equal(statSync(join(cache,'bin',name+suffix)).mode & 0o777,0o555);
  }
  rmSync(join(source,'cargo'+suffix));rmSync(join(cache,'bin','cargo'+suffix));
  const missing=spawnSync('bash',['-c',script],{encoding:'utf8',env:{...process.env,SOURCE:source,SUFFIX:suffix,tool_cache:cache}});
  assert.notEqual(missing.status,0,'缺失来源不得冒充准备成功');
 }
});

// 第一方C++只有.cc；上游和系统资源不参与改名。 / First-party C++ only has .cc; upstream and system resources do not participate in the name change.
test('Core目录按功能归位，内部类型和C++后缀不恢复旧名',()=>{
 const scan=directory=>readdirSync(directory,{withFileTypes:true}).flatMap(entry=>entry.isDirectory()?scan(join(directory,entry.name)):[join(directory,entry.name)]);
 const direct=readdirSync(join(root,'core/src'),{withFileTypes:true}).filter(value=>value.isFile()).map(value=>value.name).sort();
 assert.deepEqual(direct,['capability.rs','engine.rs','error.rs','lib.rs','runtime.rs','sign.rs']);
 assert.equal(existsSync(join(root,'core/src/types')),false);assert.equal(existsSync(join(root,'core/src/types.rs')),false);assert.equal(existsSync(join(root,'core/src/sign')),false);
 assert.equal(scan(join(root,'core/src')).filter(path=>path.endsWith('.rs')).length,47);
 const expected=[
   "abi/capability.rs",
   "abi/error.rs",
   "abi/events.rs",
   "abi/mod.rs",
   "abi/monitor.rs",
   "abi/ownership.rs",
   "abi/qr.rs",
   "abi/requests.rs",
   "abi/transaction.rs",
   "abi/value.rs",
   "abi/wallet.rs",
   "capability.rs",
   "chain/account.rs",
   "chain/assets.rs",
   "chain/bootstrap.rs",
   "chain/client.rs",
   "chain/codec.rs",
   "chain/context.rs",
   "chain/mod.rs",
   "chain/read.rs",
   "chain/rpc.rs",
   "chain/state.rs",
   "engine.rs",
   "error.rs",
   "lib.rs",
   "qr/mod.rs",
   "qr/review.rs",
   "qr/session.rs",
   "runtime.rs",
   "sign.rs",
   "store/codec.rs",
   "store/contract.rs",
   "store/mod.rs",
   "store/object.rs",
   "store/schema.rs",
   "store/secure.rs",
   "store/sqlite.rs",
   "transaction/execution.rs",
   "transaction/history.rs",
   "transaction/mod.rs",
   "transaction/outcome.rs",
   "transaction/prepare.rs",
   "wallet/host.rs",
   "wallet/input.rs",
   "wallet/mod.rs",
   "wallet/model.rs",
   "wallet/vault.rs"
 ];
 const actual=scan(join(root,'core/src')).map(path=>relative(join(root,'core/src'),path).replaceAll('\\','/')).sort();
 assert.deepEqual(actual,expected);
 assert.equal(existsSync(join(root,'core/tests/types')),false);
 const reexports=source=>{
  const tokens=[];let i=0;
  while(i<source.length){
   if(/\s/u.test(source[i])){i++;continue;}
   if(source.startsWith('//',i)){while(i<source.length&&source[i]!=='\n')i++;continue;}
   if(source.startsWith('/*',i)){i+=2;let depth=1;while(i<source.length&&depth){if(source.startsWith('/*',i)){depth++;i+=2;}else if(source.startsWith('*/',i)){depth--;i+=2;}else i++;}continue;}
   const raw=/^(?:b|c)?r(#+)?"/u.exec(source.slice(i));
   if(raw){const end='"'+(raw[1]||'');i+=raw[0].length;const at=source.indexOf(end,i);i=at<0?source.length:at+end.length;continue;}
   const identifier=/^r#[A-Za-z_]\w*/u.exec(source.slice(i));if(identifier){tokens.push(identifier[0]);i+=identifier[0].length;continue;}
   if(source[i]==='"'){i++;while(i<source.length){if(source[i]==='\\')i+=2;else if(source[i++]==='"')break;}continue;}
   const character=/^'(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|[^\r\n])|[^'\\\r\n])'/u.exec(source.slice(i));if(character){i+=character[0].length;continue;}
   const word=/^[A-Za-z_]\w*/u.exec(source.slice(i));if(word){tokens.push(word[0]);i+=word[0].length;}else tokens.push(source[i++]);
  }
  const result=[];for(let i=0;i<tokens.length;i++){if(tokens[i]!=='pub')continue;let next=i+1;if(tokens[next]==='('){while(next<tokens.length&&tokens[next]!==')')next++;next++;}if(tokens[next]!=='use')continue;const start=++next;while(next<tokens.length&&tokens[next]!==';')next++;result.push(tokens.slice(start,next).join(''));}return result;
 };
 const qrReexports=new Set(["enabled::cancel_unified_signing_session","enabled::consume_default_account_qr_session","enabled::consume_external_qr_session","enabled::create_default_account_qr_session","enabled::create_external_qr_session","enabled::drop_sessions_for_owner","enabled::external_qr_session_pending","enabled::QrReviewResult","enabled::*"]);
 assert.deepEqual(reexports('// pub use forbidden;\n/* outer /* pub use forbidden; */ */'),[]);
 assert.deepEqual(reexports('let text = "pub use forbidden;"; let raw = r#"pub use forbidden;"#; let r#pub = 1;'),[]);
 for(const visibility of ['pub','pub(crate)','pub(super)','pub(in crate::abi)']){
  for(const target of qrReexports)assert.deepEqual(reexports(visibility+'\n/* scope */ use\n'+target+';'),[target]);
  for(const target of ['enabled::old_alias','crate::wallet::WalletService','enabled::QrReviewResult as Old'])assert.ok(reexports(visibility+'\nuse '+target+';').some(value=>!qrReexports.has(value)));
 }
 for(const file of scan(join(root,'core/src'))){
  for(const target of reexports(readFileSync(file,'utf8'))){
   assert.equal(relative(root,file).replaceAll('\\','/'),'core/src/abi/qr.rs',file);
   assert.ok(qrReexports.has(target),target);
  }
 }

 for(const directory of ['wallet','transaction'])assert.ok(readdirSync(join(root,'core/src',directory)).length>=2);
 for(const folder of ['core','android','darwin','linux','windows','lib','scripts'])for(const file of scan(join(root,folder))){
  assert.doesNotMatch(file,/\.(?:cpp|cxx|c\+\+|C)$/u,file);
  if(/\.(?:cc|hpp|h)$/u.test(file))for(const match of readFileSync(file,'utf8').matchAll(/\b(?:class|struct)\s+((?:CitizenSdk|CitizenSDK|Flutter)\w+)/gu))assert.equal(match[1],'CitizenSdkPlugin',file);
  if(file.endsWith('.rs'))assert.doesNotMatch(readFileSync(file,'utf8'),/\b(?:struct|enum)\s+(?:NativeRuntime|HostBridge)\b/u,file);
 }
});
test('Core二进制符号覆盖完整声明并拒绝意外导出',()=>{
 const source=workflowText();
 const shared=/INTERNAL_TARGET: Windows\n        run: \|\n([\s\S]*?)\n      - uses: actions\/upload-artifact/u.exec(source);
 assert.ok(shared);
 const block=/<<'SDK_SYMBOLS'\n([\s\S]*?)\n          SDK_SYMBOLS/u.exec(shared[1]);assert.ok(block);
 const start=block[1].indexOf('function coreSymbols('),end=block[1].indexOf('          const windows',start);
 assert.ok(start>=0&&end>start);const validate=Function('return ('+block[1].slice(start,end).trim()+')')();
 const header=readFileSync(join(root,'include/citizensdk.h'),'utf8'),names=[...header.matchAll(/\b(citizensdk_[a-z0-9_]+)\s*\(/gu)].map(match=>match[1]);const reviewed=readFileSync(join(root,'core/tests/abi/surface.rs'),'utf8').match(/const EXPECTED_EXPORTS: \[&str; (\d+)\] = \[([\s\S]*?)\n\];/u);assert.ok(reviewed);
 const expected=[...reviewed[2].matchAll(/"(citizensdk_\w+)"/gu)].map(match=>match[1]);assert.equal(expected.length,Number(reviewed[1]));assert.equal(names.length,expected.length);assert.deepEqual([...names].sort(),[...expected].sort());
 for(const format of [name=>'000000 T '+name,name=>'000000 T _'+name,name=>'1 0 000000 '+name])assert.doesNotThrow(()=>validate(names.map(format).join('\n'),header));
 assert.throws(()=>validate(names.slice(1).join('\n'),header),/缺失/u);
 assert.throws(()=>validate([...names,'citizensdk_unreviewed'].join('\n'),header),/未声明/u);
 assert.throws(()=>validate(names.join('\n'),header+'\nvoid '+names[0]+'(void);'),/声明闭集/u);
 assert.doesNotThrow(()=>validate([...names,'citizensdk_store_object'].join('\n'),header,['citizensdk_store_object']));
 assert.throws(()=>validate([...names,'citizensdk_unreviewed'].join('\n'),header,['citizensdk_store_object']),/未声明/u);
 assert.match(source,/INTERNAL_TARGET: LinuxARM\n        run: \|/u);
 assert.match(source,/INTERNAL_TARGET: Windows\n        run: \|/u);
 assert.match(block[1],/coreSymbols\(execFileSync\(command, args,[\s\S]*readFileSync\('include\/citizensdk\.h'/u);
 assert.match(shared[1],/cmake --install[^\n]*--prefix "\$output"[\s\S]*node --input-type=module - "\$output"[\s\S]*cp -R "\$output\/\."/u);
});

test('SDK直接派发main，自动版本和本平台候选验收成功后才发布',()=>{
 assert.equal('describeInputs' in productConfig,false);
 for(const [platform,workflow]of Object.entries(productConfig.workflows)){
  assert.deepEqual(describeAction({flow:'release',platform,inputs:{version:'2.0.0',publish:false}}),{repository:'crcfrcn/citizensdk',workflow,ref:'main',inputs:{}});
  const source=readFileSync(join(root,'.github/workflows',workflow),'utf8');
  assert.match(source,/^  workflow_dispatch: \{\}$/mu);assert.doesNotMatch(source,/inputs\.(version|publish)|SDK_REQUESTED_VERSION/u);
  const consume=source.indexOf('node scripts/automation.mjs consume'),publish=source.indexOf('      - name: 生成并核对正式Release与Tag');
  assert.ok(consume>=0&&publish>consume);
 }
});

test('硬件组必须显式选择真实宿主，编译组不安装设备',()=>{
 assert.deepEqual(testOptions(['iOS','--device','physical','--hardware']),{test:true,target:'iOS',testDevice:'physical',hardware:true});
 assert.deepEqual(testOptions(['Android','--compile']),{test:true,target:'Android',compile:true});
 for(const args of [['--hardware'],['macOS','--hardware'],['iOS','--simulator','sim','--hardware'],['iOS','--device','physical'],['Android','--compile','--hardware'],['Android','--device','physical','--compile']])assert.throws(()=>testOptions(args));
 assert.equal(testOptions(['Windows','--hardware']).hardware,true);
 assert.equal(testOptions(['LinuxARM','--hardware']).hardware,true);
});

test('XCTest显式排除硬件组后的Selected tests仍逐项核对总数',()=>{
 const output="Test Case 'suite.case' passed (0.001 seconds).\nTest Suite 'Selected tests' passed at now\n Executed 1 test, with 0 failures (0 unexpected)\n";
 assert.deepEqual(xctestReport(output),{passed:1,failed:0,skipped:0});
 assert.throws(()=>xctestReport(output.replace('Executed 1 test','Executed 2 tests')));
 assert.throws(()=>xctestReport(output+output));
});

test('Apple独立步骤从本轮回执恢复发行链规路径，不借用上一Shell变量',t=>{
 const work=fixture(t),bundle=join(work,'bundle');
 mkdirSync(join(work,'source/chains'),{recursive:true});mkdirSync(join(bundle,'Contents/Resources'),{recursive:true});
 writeFileSync(join(work,'source/chains/citizenchain-cn.json'),'synthetic country');
 const workflow=workflowText();
 const step=workflow.split('      - name: 独立运行Apple原宿主回归\n')[1].split('      - name:')[0];
 const setup=step.slice(step.indexOf('          set -euo'),step.indexOf('          mkdir -p')).replace(/^ {10}/gmu,'');
 const copy=step.match(/^ +cp -R "\$project\/chains" "\$bundle\/Contents\/Resources\/"$/mu)?.[0];
 assert.ok(copy);const env={...process.env,SDK_WORK_DIRECTORY:work,bundle};delete env.project;
 const result=spawnSync('bash',['-c',setup+'\n'+copy.trim()],{env,encoding:'utf8'});
 assert.equal(result.status,0,result.stderr);
 assert.equal(readFileSync(join(bundle,'Contents/Resources/chains/citizenchain-cn.json'),'utf8'),'synthetic country');
});

// 合成布局只验证交付边界，不冒充任何真实原生编译产物。 / The synthetic layout only verifies the delivery boundary and does not pretend to be any real native compilation artifacts.
// 构建回归只读取本轮已装配SDK的链规和已声明协议包，不依赖本机相邻仓库。
function testResources(){
 const source=process.env.CITIZENSDK_SOURCE_DIR;
 assert.ok(source&&isAbsolute(source),'构建回归缺少本轮SDK源码目录');
 const path=/  citizen_protocol:\n    path: ([^\n]+)/u.exec(readFileSync(join(source,'pubspec.yaml'),'utf8'))?.[1];
 assert.ok(path,'本轮SDK缺少公共协议包路径声明');
 return {chains:join(source,'chains'),protocol:resolve(source,path)};
}

function completeLayout(t,platform='android'){
 const {chains,protocol}=testResources();
 const project=fixture(t),heads=['citizensdk.h','citizensdk_types.h','citizensdk_host.h','citizensdk_qr.h','citizensdk_dart.h'];
 const put=(file,text='合成布局')=>{mkdirSync(join(project,file,'..'),{recursive:true});writeFileSync(join(project,file),text);};
 put('android/build.gradle',"implementation 'rustls:rustls-platform-verifier:0.1.0'");
 for(const ext of ['aar','pom'])put('android/maven/rustls/rustls-platform-verifier/0.1.0/rustls-platform-verifier-0.1.0.'+ext);
 for(const name of heads){put('include/'+name,readFileSync(join(root,'include',name)));for(const platform of ['linux','windows'])put(platform+'/include/'+name);}
 for(const slice of ['ios-arm64','ios-arm64-simulator','macos-arm64']){
  const base='darwin/CitizenSDK.xcframework/'+slice+'/CitizenSDK.framework/'+(slice==='macos-arm64'?'Versions/A/':'');
  put(base+'CitizenSDK');for(const name of heads.filter(n=>n!=='citizensdk_host.h'))put(base+'Headers/'+name);
 }
 for(const [platform,target]of [['linux','LinuxARM'],['windows','Windows']])for(const name of ['CitizenSDKConfig.cmake','CitizenSDKConfigVersion.cmake','CitizenSDKTargets.cmake'])put(platform+'/lib/'+target+'/cmake/CitizenSDK/'+name);
 for(const name of ['pubspec.yaml','pubspec.lock','Cargo.lock','lib/platform/bind.dart'])put(name,readFileSync(join(root,name)));
 // 合成发行布局沿用公共协议包的真实声明与包内路径，不绕过交付校验。
 put('pubspec.yaml',readFileSync(join(root,'pubspec.yaml'),'utf8').replace(/(  citizen_protocol:\n    path:) [^\n]+/u,'$1 protocol'));
 put('pubspec.lock',readFileSync(join(root,'pubspec.lock'),'utf8').replace(/(  citizen_protocol:\n    dependency: [^\n]+\n    description:\n      path:) [^\n]+/u,'$1 protocol'));
 for(const name of ['pubspec.yaml','lib/review.dart','lib/model.dart'])put('protocol/'+name,readFileSync(join(protocol,name)));
 for(const file of readdirSync(chains))put('chains/'+file,readFileSync(join(chains,file)));
 for(const name of ['android/citizensdk.aar','android/src/main/jniLibs/arm64-v8a/libcitizensdk.so','android/src/main/jniLibs/arm64-v8a/libcitizensdk_jni.so','darwin/CitizenSDK.xcframework/Info.plist','linux/lib/LinuxARM/libcitizensdk.so','linux/lib/LinuxARM/libcitizensdk_host.so','windows/bin/Windows/citizensdk.dll','windows/bin/Windows/citizensdk_host.dll','windows/lib/Windows/citizensdk.dll.lib'])put(name);
 for(const name of ['CMakeLists.txt','qr.cc','dart.cc'])put('core/cpp/'+name,readFileSync(join(root,'core/cpp',name)));
 put('testing/macos/ffi.dylib');put('core/tests/personal.hex');
 if(platform==='apple'){
  const frame='darwin/CitizenSDK.xcframework/macos-arm64/CitizenSDK.framework/';
  put(frame+'Versions/A/Modules/module.modulemap');mkdirSync(join(project,frame,'Versions/A/Resources'),{recursive:true});
  symlinkSync('A',join(project,frame,'Versions/Current'));
  for(const name of ['Headers','Modules','Resources','CitizenSDK'])symlinkSync('Versions/Current/'+name,join(project,frame,name));
 }

 const native={android:'android',apple:'darwin',windows:'windows','linux-arm':'linux'};
 for(const [key,path]of Object.entries(native))if(key!==platform)rmSync(join(project,path),{recursive:true,force:true});
 return {project,heads,chains};
}
test('各平台逐位置拒绝缺公开头、原生件或链资料，消费拒绝接口不同',t=>{
 for(const platform of Object.keys(productConfig.platforms)){
  const {project,heads}=completeLayout(t,platform),complete=()=>platformComplete(project,platform),consumer=()=>platformConsumer(project,root,undefined,undefined,platform);
  assert.doesNotThrow(complete);assert.equal(consumer(),project);
  const paths=readdirSync(project,{recursive:true}).filter(name=>lstatSync(join(project,name)).isFile());
  // 每一份交付要求的文件分别缺失，至少覆盖公共头、协议、国家资产与真实原生入口。
  for(const path of paths.filter(name=>name.startsWith('include/')||name.startsWith('chains/')||name.startsWith('protocol/')||/\.(?:dll|so|lib|aar|plist)$/u.test(name))){
   const file=join(project,path),bytes=readFileSync(file);rmSync(file);assert.throws(complete,path);writeFileSync(file,bytes);
  }
  for(const name of heads){const file=join(project,'include',name),bytes=readFileSync(file);writeFileSync(file,'changed');assert.throws(consumer,/接口不一致/);writeFileSync(file,bytes);}
 }
});
test('SDK只收尾有匹配已完成回执的本仓输出，拒绝旧现场、越界及活动生产者',t=>{
 const base=join(root,'target/build');mkdirSync(base,{recursive:true});const work=mkdtempSync(join(base,'sdk-'));t.after(()=>rmSync(work,{recursive:true,force:true}));const output=join(work,'output');mkdirSync(output);
 const receipt={work,output,producer:process.pid};assert.throws(()=>clean(receipt));
 writeFileSync(join(work,'.owner.json'),JSON.stringify({output,producer:process.ppid}));assert.throws(()=>clean({...receipt,producer:process.ppid}),/尚未退出/);
 writeFileSync(join(work,'.owner.json'),JSON.stringify({output,producer:process.pid}));assert.throws(()=>clean({...receipt,output:work}));
 assert.deepEqual(clean(receipt),{cleaned:true});assert.equal(existsSync(work),false);assert.deepEqual(clean(receipt),{cleaned:true});
 assert.throws(()=>clean({work:join(root,'core'),output:join(root,'core/output'),producer:process.pid}));
});


test('CC58只选择锁定正式版本，更高版本、草稿和预发布不能替换它',()=>{
 const row=(tag,id=1,extra={})=>({tag_name:tag,id,draft:false,prerelease:false,published_at:'published',...extra});
 assert.deepEqual(selectCc58([row('v1.53.0'),row('v1.51.4'),row('v9.0.0',3,{draft:true}),row('v8.0.0',4,{prerelease:true})],'1.51.4'),
  {tag:'v1.51.4',version:'1.51.4'});
 assert.throws(()=>selectCc58([row('v1.0.0-rc1'),row('v1.2.3',2,{published_at:null})],'1.2.3'),/没有唯一/);
 assert.throws(()=>selectCc58([row('v1.53.0')],'1.51.4'),/没有唯一/);
 assert.throws(()=>selectCc58([row('v1.51.4'),row('v1.51.4',2)],'1.51.4'),/没有唯一/);
 assert.throws(()=>selectCc58([row('v1.51.4')]),/锁定版本无效/);
 for(const file of workflowFiles){
  const workflow=readFileSync(join(root,'.github/workflows',file),'utf8');
  assert.equal((workflow.match(/接收本轮唯一CC58版本和Cargo锁/gu)||[]).length,2);
  assert.match(workflow,/node scripts\/automation.mjs selection/u);
  assert.doesNotMatch(workflow,/cargo update --manifest-path/u);
 }
 const owner=readFileSync(join(root,'scripts/automation.mjs'),'utf8');
 assert.match(owner,/dependencies:\{cc58:/u);

});

test('四平台复制同一公共CC58声明和锁，篡改任意输入必须失败',t=>{
 const input=fixture(t),project=fixture(t),commit='d'.repeat(40),lock=Buffer.from('selected lock #'+commit);
 writeFileSync(join(input,'Cargo.toml'),'cc58 = { git = "https://github.com/crcfrcn/cc58.git", rev = "'+commit+'" }');
 writeFileSync(join(input,'Cargo.lock'),lock);
 const proof={commit,lock_sha256:createHash('sha256').update(lock).digest('hex')};
 writeFileSync(join(input,'cc58.json'),JSON.stringify(proof));
 for(let i=0;i<4;i++){
  applyDependencies(project,input);
  for(const name of ['Cargo.toml','Cargo.lock'])assert.deepEqual(readFileSync(join(project,name)),readFileSync(join(input,name)));
 }
 writeFileSync(join(input,'Cargo.lock'),'changed');assert.throws(()=>applyDependencies(project,input),/锁不符/);
 writeFileSync(join(input,'Cargo.lock'),lock);writeFileSync(join(input,'Cargo.toml'),'invalid');assert.throws(()=>applyDependencies(project,input),/声明不符/);
});


test('桌面国家资源安装实际交付195份原文件，不能先安装后构造列表',t=>{
 const {chains}=testResources();
 for(const platform of ['linux','windows']){
  const work=fixture(t), source=readFileSync(join(root,platform,'CMakeLists.txt'),'utf8');
  const glob=source.match(/file\(GLOB _country_assets[^\n]+\)/u)?.[0];
  const list=source.match(/set\(_country_install\)\n[\s\S]*?endforeach\(\)/u)?.[0];
  const install=source.match(/install\(FILES\s+\$\{_country_install\}[^)]*\)/u)?.[0];
  assert.ok(glob&&list&&install,platform);
  const segments=[list,install].sort((a,b)=>source.indexOf(a)-source.indexOf(b));
  const quote=value=>value.replaceAll('\\','/').replaceAll('"','\\"');
  writeFileSync(join(work,'CMakeLists.txt'),'cmake_minimum_required(VERSION 4.2)\nproject(CountryAssets NONE)\nset(CMAKE_INSTALL_DATADIR share)\nset(CITIZENSDK_ASSET_DIR "'+quote(chains)+'")\n'+glob+'\n'+segments.join('\n')+'\n');
  execFileSync('cmake',['-S',work,'-B',join(work,'compiled')],{stdio:'pipe'});
  execFileSync('cmake',['--install',join(work,'compiled'),'--prefix',join(work,'installed')],{stdio:'pipe'});
  const installed=join(work,'installed/share/citizensdk/chains'), expected=readdirSync(chains).sort();
  assert.equal(expected.length,195);assert.deepEqual(readdirSync(installed).sort(),expected);
  for(const name of expected)assert.deepEqual(readFileSync(join(installed,name)),readFileSync(join(chains,name)));
 }
});


test('四平台同版本回执互不替代，旧总包坐标与未知平台拒绝',async t=>{
 const value=packageFiles(t);
 for(const platform of ['apple','windows','linux-arm','sdk','unknown']){
  await assert.rejects(platformPackage(value.directory,{...value.source,platform}));
 }
 assert.equal(platformName('1.1.1','android'),'公民SDK·Android·v1.1.1');
 assert.equal(platformName('1.1.1','apple'),'公民SDK·Apple·v1.1.1');
});

test('每个平台候选ZIP按公开消费入口实际解包，缺原生件不能借其它平台补齐',async t=>{
 for(const platform of Object.keys(productConfig.platforms)){
  const {project}=completeLayout(t,platform),work=fixture(t),staging=join(work,'staging'),directory=join(work,'package');
  mkdirSync(staging);mkdirSync(directory);cpSync(project,join(staging,'output'),{recursive:true,verbatimSymlinks:true});
  const version='1.2.3',name=platformName(version,platform),archive=join(directory,name+'.zip');
  writeFileSync(join(staging,'output/pubspec.yaml'),readFileSync(join(project,'pubspec.yaml'),'utf8').replace(/^version: .+$/mu,'version: '+version));
  execFileSync('/usr/bin/ditto',['-c','-k','--keepParent',join(staging,'output'),archive]);
  const lock=readFileSync(join(project,'Cargo.lock')),commit=/#([a-f0-9]{40})/u.exec(lock.toString().split('[[package]]').find(block=>/^\s*name = "cc58"/u.test(block)))[1],digest=file=>createHash('sha256').update(readFileSync(join(directory,file))).digest('hex');
  const proof={product_id:'citizensdk',platform,software_version:version,git_commit_sha:SHA,producer_run_id:7,producer_run_attempt:1,dependencies:{cc58:{version:'1.51.4',tag:'v1.51.4',commit,lock_sha256:createHash('sha256').update(lock).digest('hex')}},assets:[{name:name+'.zip',sha256:digest(name+'.zip')}]};
  writeFileSync(join(directory,name+'.json'),JSON.stringify(proof));writeFileSync(join(directory,name+'.sha256'),digest(name+'.zip')+'  '+name+'.zip\n'+digest(name+'.json')+'  '+name+'.json\n');
  const output=join(work,'installed');assert.equal(await platformConsume({directory,platform,sourceSha:SHA,output,source:root,version,sourceRun:7,sourceAttempt:1}),output);
  assert.doesNotThrow(()=>platformComplete(output,platform));
  if(['android','apple'].includes(platform))assert.equal(prepareTestFixture({project:output,platform,host:'darwin'}),join(output,'testing/macos/ffi.dylib'));
 }
});

test('锁定输入跨作业仅接收本轮公开输出，篡改原锁或共享提交必须失败',t=>{
 const source=fixture(t),lock=readFileSync(join(root,'Cargo.lock')),commit=/#([a-f0-9]{40})/u.exec(lock.toString())[1];
 const manifest=readFileSync(join(root,'Cargo.toml'),'utf8'),revision=/cc58 = .*rev = "([a-f0-9]{40})"/u.exec(manifest)[1];
 const environment={GITHUB_WORKSPACE:source,SDK_CHAIN:'a'.repeat(40),SDK_CC58:JSON.stringify({commit:revision,lock_sha256:createHash('sha256').update(lock).digest('hex')})};
 writeFileSync(join(source,'Cargo.toml'),manifest);writeFileSync(join(source,'Cargo.lock'),lock);
 const directory=materializeDependencies(environment);assert.deepEqual(readFileSync(join(directory,'Cargo.lock')),lock);
 assert.equal(readFileSync(join(directory,'chain-commit'),'utf8'),'a'.repeat(40)+'\n');
 assert.throws(()=>materializeDependencies({...environment,SDK_CHAIN:'invalid'}),/共享源码/);
 writeFileSync(join(source,'Cargo.lock'),'changed');assert.throws(()=>materializeDependencies(environment),/锁定输入/);
});


test('完整平台装配从独立检出执行原协议入口，真实Pub离线与归档链路闭合',async t=>{
 const work=fixture(t),source=createFlutterSourceView(root,join(work,'checkout')),temporary=join(work,'runner');mkdirSync(temporary);
 const {project:layout}=completeLayout(t,'linux-arm'),name=platformName('2.0.0','linux-arm'),inputs=join(source,'target/dependencies');mkdirSync(inputs,{recursive:true});
 const manifest=readFileSync(join(root,'Cargo.toml')),lock=readFileSync(join(root,'Cargo.lock')),commit=/cc58 = .*rev = "([a-f0-9]{40})"/u.exec(manifest.toString())[1];
 for(const [file,bytes]of [['Cargo.toml',manifest],['Cargo.lock',lock],['chain-commit','a'.repeat(40)]])writeFileSync(join(inputs,file),bytes);
 writeFileSync(join(inputs,'cc58.json'),JSON.stringify({version:'1.51.4',tag:'v1.51.4',commit,lock_sha256:createHash('sha256').update(lock).digest('hex')}));
 mkdirSync(join(temporary,'previous'));execFileSync('tar',['-czf',join(temporary,'previous',name+'.tgz'),'-C',join(layout,'linux'),'.']);
 const environment={...process.env,GITHUB_WORKSPACE:source,RUNNER_TEMP:temporary,SDK_KEY:'linux-arm',SDK_VERSION:'2.0.0',GITHUB_SHA:SHA,GITHUB_RUN_ID:'19',GITHUB_RUN_ATTEMPT:'1',GITHUB_OUTPUT:join(work,'outputs')};
 // 复用验收调用方明确交付的现有Flutter；不探测相邻仓或下载工具。
 assert.ok(environment.FLUTTER_ROOT,'协议装配验收须交付现有FLUTTER_ROOT');environment.GITHUB_ACTIONS='false';
 const originalProtocol=testResources().protocol;
 const artifact=await packagePlatform(environment,{runImpl:async(command,args,options)=>{
  if(command==='git'){
   if(args[0]==='init'){mkdirSync(join(args[1],'crates'),{recursive:true});cpSync(originalProtocol,join(args[1],'crates/protocol'),{recursive:true});}return '';
  }
  if(command===process.execPath&&args[1]==='chains'){cpSync(join(layout,'chains'),args[2],{recursive:true});return '';}
  return run(command,args,options);
 }});
 const proof=await platformPackage(artifact,{platform:'linux-arm',version:'2.0.0',sourceRun:19,sourceAttempt:1,sourceSha:SHA});assert.equal(proof.platform,'linux-arm');
 assert.ok(readFileSync(environment.GITHUB_OUTPUT,'utf8').includes('zip_sha256='));
});

// 执行工作流真实名称与候选校验Shell，覆盖macOS Bash对紧邻中点的变量边界。
test('四平台候选路径和发布名称在真实Bash展开，摘要错误与缺变量仍失败',t=>{
 for(const [platform,details]of Object.entries(productConfig.platforms)){
  const text=readFileSync(join(root,'.github/workflows',details.workflow),'utf8');
  const entry=text.split('      - name: 核对即将发布的同一候选ZIP\n')[1];assert.ok(entry);
  const body=/        run: \|\n((?:          [^\n]*\n?)+)/u.exec(entry)?.[1].replace(/^ {10}/gmu,'');assert.ok(body);
  const work=fixture(t),candidate=join(work,'candidate');mkdirSync(candidate);
  const version='2.0.0',name=platformName(version,platform),archive=join(candidate,name+'.zip');writeFileSync(archive,'合成候选字节，只验收名称和摘要步骤');
  const environment={PATH:'/usr/bin:/bin',RUNNER_TEMP:work,SDK_PLATFORM:details.name,SDK_VERSION:version,ZIP_SHA256:createHash('sha256').update(readFileSync(archive)).digest('hex'),GITHUB_ENV:join(work,'environment')};
  const execute=env=>spawnSync('/bin/bash',['--noprofile','--norc','-euo','pipefail','-c',body],{cwd:work,env,encoding:'utf8'});
  const accepted=execute(environment);assert.ifError(accepted.error);assert.equal(accepted.status,0,accepted.stderr);assert.equal(readFileSync(environment.GITHUB_ENV,'utf8'),'SDK_NAME='+name+'\n');
  rmSync(environment.GITHUB_ENV);assert.notEqual(execute({...environment,ZIP_SHA256:'0'.repeat(64)}).status,0);assert.equal(existsSync(environment.GITHUB_ENV),false);
  const missing={...environment};delete missing.SDK_PLATFORM;assert.notEqual(execute(missing).status,0);assert.equal(existsSync(environment.GITHUB_ENV),false);
  const assignment=text.match(/^ +archive="\$tmp\/candidate\/[^\n]+$/mu)?.[0];assert.ok(assignment);
  const selected=spawnSync('/bin/bash',['--noprofile','--norc','-euo','pipefail','-c',assignment.trim()+'\nprintf \'%s\\n\' "$archive"'],{env:{...environment,tmp:work},encoding:'utf8'});
  assert.ifError(selected.error);assert.equal(selected.status,0,selected.stderr);assert.equal(selected.stdout.trim(),archive);
 }
});

// 直接编译所属C消费者的等待函数；只替代Win32同步边界，不替代SDK结果比较。
test('Windows消费者诊断实际编译执行，匹配时静默，错误码不符仍终止',t=>{
 const source=readFileSync(join(root,'windows/consumer/consumer.c'),'utf8'),start=source.indexOf('static citizensdk_result_handle_t await_result('),end=source.indexOf('\nstatic void release_result(',start);
 assert.ok(start>=0&&end>start);const body=source.slice(start,end),completion=source.match(/typedef struct completion \{[\s\S]*?\} completion_t;/u)?.[0];assert.ok(completion);
 const work=fixture(t),file=join(work,'consumer.c'),binary=join(work,'consumer');
 const shim=`#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <citizensdk_types.h>\ntypedef uint64_t ULONGLONG;\ntypedef uint32_t DWORD;\ntypedef int SRWLOCK;\ntypedef int CONDITION_VARIABLE;\nstatic ULONGLONG GetTickCount64(void){return 0;}\nstatic void AcquireSRWLockExclusive(SRWLOCK *lock){(void)lock;}\nstatic void ReleaseSRWLockExclusive(SRWLOCK *lock){(void)lock;}\nstatic int SleepConditionVariableSRW(CONDITION_VARIABLE *condition,SRWLOCK *lock,DWORD timeout,unsigned flags){(void)condition;(void)lock;(void)timeout;(void)flags;return 0;}\n#define CHECK(value) do {if(!(value))exit(73);}while(0)\n`;
 writeFileSync(file,shim+completion+'\n'+body+`\nint main(int argc,char **argv){if(argc!=4)return 90;completion_t value={0};value.count=1;value.request=3;value.result=7;value.info.error_code=atoi(argv[2]);value.info.kind=CITIZENSDK_RESULT_EMPTY;return await_result(&value,3,atoi(argv[1]),argv[3])==7?0:91;}\n`);
 const compile=process.platform==='darwin'?['xcrun',['--sdk','macosx','clang']]:['cc',[]];execFileSync(compile[0],[...compile[1],'-std=c11','-Wall','-Wextra','-Werror','-I'+join(root,'include'),file,'-o',binary],{stdio:'pipe'});
 for(const operation of ['get_finalized_head','start','stop']){
  const expected=operation==='get_finalized_head'?6:0;
  const success=spawnSync(binary,[String(expected),String(expected),operation],{encoding:'utf8'});assert.equal(success.status,0,success.stderr);assert.equal(success.stderr,'');
  const failure=spawnSync(binary,[String(expected),'5',operation],{encoding:'utf8'});assert.equal(failure.status,73);assert.match(failure.stderr,new RegExp('operation='+operation+' expected_error='+expected+' actual_error=5 result_kind=\\d+'));assert.equal(failure.stdout,'');
 }
 assert.ok(body.includes('CHECK(completion->info.error_code == expected_error);'));
});


// 使用真正的五个版本化Framework链接验收组包，绝对链接仍必须被拒绝。
test('Apple组包保留五个标准相对链接，ZIP回读拒绝绝对链接',t=>{
 const {project:layout}=completeLayout(t,'apple'),work=fixture(t),version='2.0.0';
 const output=assemblePackage({source:root,native:layout,output:join(work,'output'),version,platform:'apple',protocol:layout,chains:join(layout,'chains'),fixture:join(layout,'testing/macos/ffi.dylib')});
 const frame='darwin/CitizenSDK.xcframework/macos-arm64/CitizenSDK.framework/';
 const links=new Map([['Versions/Current','A'],...['Headers','Modules','Resources','CitizenSDK'].map(name=>[name,'Versions/Current/'+name])]);
 for(const [name,target]of links)assert.equal(readlinkSync(join(output,frame,name)),target,name);
 const archive=join(work,'normal.zip');execFileSync('/usr/bin/ditto',['-c','-k','--sequesterRsrc','--keepParent',output,archive]);
 assert.equal(inspectArchive(archive,join(work,'readback'),root,version,undefined,'apple'),join(work,'readback/output'));
 for(const [index,[name,target]]of [...links].entries()){
  const path=join(output,frame,name);assert.ok(lstatSync(path).isSymbolicLink(),name);unlinkSync(path);symlinkSync(resolve(dirname(path),target),path);
  const invalid=join(work,'invalid-'+index+'.zip');execFileSync('/usr/bin/ditto',['-c','-k','--keepParent',output,invalid]);
  const destination=join(work,'rejected-'+index);assert.throws(()=>inspectArchive(invalid,destination,root,version,undefined,'apple'),/SDK归档链接越界/);assert.equal(existsSync(destination),false);
  unlinkSync(path);symlinkSync(target,path);
 }
});

// 编译目录入口实际使用的路径格式检查；文件、ACL与句柄行为仍由Windows原生回归验证。
test('Windows目录入口接受普通和规范本地盘符路径，继续拒绝非本地与非法输入',t=>{
 const source=readFileSync(join(root,'windows/host/host.cc'),'utf8');
 const block=/  (?:const )?std::wstring input = preferred[.]native\(\);\n[\s\S]*?(?=  PrivateSecurity security)/u.exec(source)?.[0];assert.ok(block);
 const work=fixture(t),file=join(work,'path.cc'),binary=join(work,'path');
 const before=String.raw`#include "core/cpp/input.hpp"
#include <string>
#include <vector>
using citizen_sdk::require;
std::wstring normalize(const std::wstring &value){
 struct Preferred{const std::wstring &value;const std::wstring &native() const{return value;}} preferred{value};
`;
 const after=String.raw` return input;
}
bool rejects(const std::wstring &value){try{(void)normalize(value);return false;}catch(const citizen_sdk::HostError &error){return error.code()==CITIZENSDK_ERROR_INVALID_ARGUMENT;}}
int main(){
 try{
  if(normalize(LR"(C:\state)")!=LR"(C:\state)")return 1;
  if(normalize(LR"(\\?\C:\state)")!=LR"(C:\state)")return 2;
  if(normalize(LR"(\\?\d:\公开\state)")!=LR"(d:\公开\state)")return 3;
  for(const auto *path:{L"",L"relative",L"C:relative",LR"(\\server\share\state)",LR"(\\?\UNC\server\share\state)",LR"(\\.\C:\state)",LR"(\??\C:\state)",LR"(\\?\GLOBALROOT\Device\HarddiskVolume1\state)",LR"(\\?\C:relative)",LR"(\\?\1:\state)",LR"(\\?\)"})if(!rejects(path))return 4;
  if(!rejects(std::wstring(LR"(C:\state)")+L'\0'+L"suffix"))return 5;
  const std::wstring long_path=LR"(C:\)"+std::wstring(32757,L'x');
  if(!rejects(long_path)||!rejects(std::wstring(LR"(\\?\)")+long_path))return 6;
 }catch(const citizen_sdk::HostError &){return 7;}
 return 0;
}
`;
 writeFileSync(file,before+block+after);
 const compiler=process.platform==='darwin'?['xcrun',['--sdk','macosx','clang++']]:['c++',[]];
 execFileSync(compiler[0],[...compiler[1],'-std=c++17','-UNDEBUG','-Wall','-Wextra','-Werror','-I'+root,'-I'+join(root,'include'),file,'-o',binary],{stdio:'pipe'});
 const result=spawnSync(binary,[],{encoding:'utf8'});assert.ifError(result.error);assert.equal(result.status,0,result.stderr);
});
